//! What the bot does in a game: rolls, votes, Consolation, and the Momentum tracker.
//!
//! The database is only ever locked for a moment, never while waiting on Discord. Changes that depend on each other,
//! like closing a vote and returning its Momentum, happen under one lock, so two clicks at once can't both do them.

use std::sync::{Arc, Mutex, MutexGuard};

use tracing::{error, info, warn};

use crate::animation::{self, Animate, Picture, Scene};
use crate::db::{
    Character, Game, NewRoll, NewVote, Resources, Roll, RollUpdate, Session, Store, Vote,
};
use crate::dice::{self, Faces, RollSpec};
use crate::discord::{Channel, Discord, Press, Result, sorry};
use crate::message::{Embed, Message, Style, button, title, with_emoji};
use crate::momentum;
use crate::panel::Panels;
use crate::permissions::is_sg;
use crate::render::{self, Opposed, Payload, Rerolled};
use crate::sheet::{self, Sheet, display};

pub struct App {
    store: Mutex<Store>,
    pub discord: Discord,
    pub panels: Panels,
    faces: Mutex<Box<dyn Faces + Send>>,
}

/// Where a click came from: its game, session, and whether the person is the SG.
pub struct Place {
    pub game: Game,
    pub channel: i64,
    pub session: Option<Session>,
    pub user: i64,
    pub sg: bool,
}

/// A roll to make.
pub struct Attempt<'a> {
    pub character: Option<&'a Character>,
    pub actor: &'a str,
    pub spec: RollSpec,
    /// Spend 1 Inspiration to add this Facet.
    pub facet: Option<&'a str>,
    /// Only the SG sees the result.
    pub secret: bool,
    pub request: Option<i64>,
    /// Who rolls against it, and their dice.
    pub opposed: Option<(String, i64)>,
}

/// A secret roll, to show the SG privately.
pub struct Shown {
    pub plain: String,
    pub card: Embed,
    pub picture: Option<Picture>,
}

/// Read a saved roll's details.
pub fn payload(roll: &Roll) -> Result<Payload> {
    serde_json::from_value(roll.payload.clone())
        .map_err(|_| crate::db::Error::Missing("a readable result for the roll").into())
}

fn save(store: &Store, id: i64, payload: &Payload, more: RollUpdate) -> Result<()> {
    let json = serde_json::to_value(payload).expect("a roll is plain data");
    Ok(store.update_roll(
        id,
        &RollUpdate {
            payload: Some(&json),
            ..more
        },
    )?)
}

/// The worst injury's Complication, and its name.
pub fn injury_penalty(res: &Resources) -> Option<(i64, String)> {
    // The first of any that tie.
    let worst = res
        .injuries
        .iter()
        .rev()
        .max_by_key(|i| sheet::injury_penalty(i))?;
    Some((sheet::injury_penalty(worst), title(worst)))
}

pub fn trait_label(key: &str, sheet: &Sheet) -> String {
    match key.strip_prefix("path:") {
        Some(path) => sheet.path(path).map_or(path, |p| &p.name).into(),
        None => display(key),
    }
}

/// The players who vote on someone else's Momentum spend.
fn voters_for(store: &Store, session: &Session, requester: i64) -> Result<Vec<i64>> {
    let mut owners = Vec::new();
    for c in store.cast(session)?.iter().filter(|c| c.counted()) {
        owners.extend(
            c.owner_id
                .filter(|o| *o != requester && !owners.contains(o)),
        );
    }
    Ok(owners)
}

/// A change to the Momentum pool.
pub struct Changed {
    pub pool: i64,
    pub by: i64,
    /// Its place in the log, for Undo buttons.
    pub log: Option<i64>,
}

fn change_pool(store: &Store, session: i64, delta: i64, reason: &str) -> Result<Changed> {
    change_pool_by(store, session, delta, reason, None)
}

fn change_pool_by(
    store: &Store,
    session: i64,
    delta: i64,
    reason: &str,
    user: Option<i64>,
) -> Result<Changed> {
    let (pool, by) = store.change_momentum(session, delta, reason, user, true)?;
    let log = if by == 0 {
        None
    } else {
        store.last_momentum(session)?.map(|entry| entry.id)
    };
    Ok(Changed { pool, by, log })
}

pub fn mention(channel: i64) -> String {
    format!("<#{channel}>")
}

impl App {
    pub fn new(store: Store, discord: Discord, faces: Box<dyn Faces + Send>) -> Arc<Self> {
        Arc::new(Self {
            store: Mutex::new(store),
            discord,
            panels: Panels::default(),
            faces: Mutex::new(faces),
        })
    }

    pub fn store(&self) -> MutexGuard<'_, Store> {
        // A panic elsewhere can't leave the database half changed, so keep going after one.
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn roll_dice<T>(&self, roll: impl FnOnce(&mut (dyn Faces + Send)) -> T) -> T {
        roll(
            self.faces
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_mut(),
        )
    }

    // Where a click came from

    pub async fn place(&self, press: &Press) -> Result<Place> {
        let campaign = press.parent.unwrap_or(press.channel);
        if press.guild.is_none() {
            return sorry("Use this in a campaign channel or one of its threads.");
        }
        let (game, session) = {
            let store = self.store();
            let session = if press.parent.is_some() {
                store.active_session(press.channel)?
            } else {
                None
            };
            (store.game(campaign)?, session)
        };
        let Some(game) = game else {
            return sorry("This channel has no game yet. Its SG can set one up with /sg.");
        };
        let sg = self.sg_of(press, campaign).await;
        Ok(Place {
            game,
            channel: press.channel,
            session,
            user: press.user,
            sg,
        })
    }

    /// Whether the person who clicked is a campaign channel's SG.
    pub async fn sg_of(&self, press: &Press, campaign: i64) -> bool {
        self.discord
            .channel(campaign)
            .await
            .is_some_and(|c: Arc<Channel>| is_sg(&c.grants, press.user, &press.roles))
    }

    // The game's log

    /// Save something that happened, for the history in /sg Settings, and copy it to the SG log channel if the game
    /// has one.
    pub async fn record(
        &self,
        game: &Game,
        channel: i64,
        character: Option<i64>,
        text: &str,
        card: Option<&Embed>,
    ) -> Result<i64> {
        let event = self
            .store()
            .add_event(game.channel_id, text, Some(channel), character)?;
        if let Some(log) = game.sg_log_channel_id {
            let text = if channel == game.channel_id {
                text.into()
            } else {
                format!("{} {text}", mention(channel))
            };
            let mut message = Message::text(text).quiet();
            if let Some(card) = card {
                message = message.embed(card);
            }
            if let Err(e) = self.discord.send(log, message).await {
                warn!("Couldn't post to the SG log {log}: {e}");
            }
        }
        Ok(event)
    }

    // Momentum

    fn momentum_line(&self, session: Option<i64>) -> Result<Option<String>> {
        let store = self.store();
        let Some(session) = session.map(|id| store.session(id)).transpose()?.flatten() else {
            return Ok(None);
        };
        let cap = momentum::cap(store.counted_players(&session)?);
        Ok(Some(format!("Momentum {}/{cap}", session.momentum)))
    }

    /// Keep the pinned Momentum tracker in the session's thread current.
    pub async fn update_pin(&self, session: i64) -> Result<()> {
        let (session, text) = {
            let store = self.store();
            let Some(s) = store.session(session)? else {
                return Ok(());
            };
            let cap = momentum::cap(store.counted_players(&s)?);
            let mut names = Vec::new();
            for c in store.cast(&s)? {
                names.push(c.sheet()?.roll_name().to_string());
            }
            let cast = if names.is_empty() {
                "nobody yet".into()
            } else {
                names.join(", ")
            };
            let kind = if s.practice() {
                "Practice session"
            } else {
                "Session"
            };
            let mut text = format!(
                "**{kind} tracker**\nMomentum: **{}** of {cap} (started at {}, spend up to {} at once)\nCast: {cast}",
                s.momentum,
                s.start_momentum,
                momentum::max_spend(s.momentum)
            );
            if !s.active {
                text += "\nThis session has ended.";
            }
            (s, text)
        };
        let thread = session.thread_id;
        if let Some(pin) = session.pin_message_id
            && self
                .discord
                .edit(thread, pin, Message::text(&text))
                .await
                .is_ok()
        {
            return Ok(());
        }
        match self.discord.send(thread, Message::text(text).quiet()).await {
            Ok(pin) => {
                self.store().set_pin(session.id, Some(pin))?;
                if self.discord.pin(thread, pin).await.is_err() {
                    info!("Couldn't pin the tracker in {thread}. The bot needs Pin Messages.");
                }
            }
            Err(e) => warn!("Couldn't post the tracker in {thread}: {e}"),
        }
        Ok(())
    }

    /// After the pool changes, update the tracker and the log.
    async fn announce(
        &self,
        game: &Game,
        session: &Session,
        change: &Changed,
        reason: &str,
    ) -> Result<()> {
        if change.by == 0 {
            return Ok(());
        }
        self.update_pin(session.id).await?;
        let text = format!(
            "Momentum {:+} ({reason}). Pool is now {}.",
            change.by, change.pool
        );
        self.record(game, session.thread_id, None, &text, None)
            .await?;
        Ok(())
    }

    /// Change the pool, then update the tracker and the log. `user` is who asked for it, if anyone did.
    pub async fn add_momentum(
        &self,
        game: &Game,
        session: &Session,
        delta: i64,
        reason: &str,
        user: Option<i64>,
    ) -> Result<Changed> {
        let change = change_pool_by(&self.store(), session.id, delta, reason, user)?;
        self.announce(game, session, &change, reason).await?;
        Ok(change)
    }

    /// Take Momentum out of the pool and ask the other players about it.
    pub async fn ask_to_spend(
        &self,
        press: &Press,
        place: &Place,
        amount: i64,
        reason: &str,
    ) -> Result<()> {
        let Some(session) = &place.session else {
            return sorry("This thread's session has ended.");
        };
        let vote = {
            let store = self.store();
            let pool = store.session(session.id)?.map_or(0, |s| s.momentum);
            let limit = momentum::max_spend(pool);
            if amount > limit {
                return sorry(format!(
                    "The pool has {pool}, so one spend can be at most {limit}."
                ));
            }
            let pending = format!("{reason} (pending vote)");
            store.change_momentum(session.id, -amount, &pending, Some(press.user), true)?;
            let voters = voters_for(&store, session, press.user)?;
            store.create_vote(
                session,
                &NewVote {
                    roll_id: None,
                    requester_id: press.user,
                    character_id: None,
                    amount,
                    reason,
                    voters: &voters,
                    hours: place.game.vote_hours,
                },
            )?
        };
        let post = Message::text(render::vote_text(&vote)).rows(vec![vote_buttons(vote.id)]);
        let posted = self.discord.send(place.channel, post).await?;
        self.store()
            .set_vote_message(vote.id, place.channel, posted)?;
        self.update_pin(session.id).await?;
        let text = format!("{} asked to spend {amount} Momentum: {reason}.", press.name);
        self.record(&place.game, session.thread_id, None, &text, None)
            .await?;
        if vote.voters.is_empty() {
            self.settle_vote(vote.id, true, "no other players to ask")
                .await?;
        }
        Ok(())
    }

    /// Post something for everyone where the panel was opened. The names in it don't notify anyone, and the action
    /// it's about stands even if the bot can't post there.
    pub async fn tell_everyone(&self, place: &Place, message: Message) {
        if let Err(e) = self.discord.send(place.channel, message.quiet()).await {
            warn!("Couldn't post in {}: {e}", place.channel);
        }
    }

    // Rolls

    /// The dice animation for a roll, or None when the game has it turned off.
    async fn picture(&self, game: &Game, payload: &Payload, animate: Animate) -> Option<Picture> {
        let result = &payload.result;
        let mut scene = Scene::roll(&result.base, &result.momentum_dice, result.spec.target);
        scene.rejected = payload.is("rejected");
        scene.animate = animate;
        self.draw(game, scene).await
    }

    /// Draw a scene, or nothing when the game has the animation turned off.
    pub async fn draw(&self, game: &Game, scene: Scene) -> Option<Picture> {
        if !game.animate {
            return None;
        }
        // Drawing takes a moment, so it gets its own thread and other clicks don't wait on it.
        let drawn = tokio::task::spawn_blocking(move || animation::render(&scene)).await;
        drawn
            .inspect_err(|e| error!("Couldn't draw the dice: {e}"))
            .ok()
    }

    /// Roll, post the result, and handle Inspiration, Momentum, votes, and Consolation. A secret roll isn't posted.
    /// It comes back for the caller to show the SG.
    pub async fn post_roll(&self, place: &Place, attempt: Attempt<'_>) -> Result<Option<Shown>> {
        let Attempt {
            character,
            actor,
            mut spec,
            facet,
            secret,
            request,
            opposed,
        } = attempt;
        let game = &place.game;
        let session = place.session.as_ref();
        let character_id = character.map(|c| c.id);
        let mut image = String::new();
        if let Some(c) = character {
            image = c.sheet()?.image;
        }
        let spent = {
            let store = self.store();
            if let Some(c) = character {
                // In a practice session, this makes the character's practice copy if they don't have one yet.
                store.resources(c, session)?;
            }
            let spent = facet
                .map(|f| check_facet(&store, character, session, actor, f, &mut spec))
                .transpose()?;
            if spec.momentum != 0 {
                let Some(session) = session else {
                    return sorry("Momentum only exists in a session thread.");
                };
                if secret {
                    return sorry("Secret rolls can't spend Momentum.");
                }
                let pool = store.session(session.id)?.map_or(0, |s| s.momentum);
                let limit = momentum::max_spend(pool);
                if spec.momentum > limit {
                    return sorry(format!(
                        "The pool has {pool} Momentum, so one spend can be at most {limit}."
                    ));
                }
            }
            if let Some((res, _)) = &spent {
                store.save_resources(res)?;
            }
            spent
        };
        if let Some((_, text)) = spent {
            self.record(game, place.channel, character_id, &text, None)
                .await?;
        }

        let (opposed, result) = self.roll_dice(|faces| {
            let opposed = opposed.map(|(name, pool)| {
                let dice = dice::roll_pool(pool, 10, faces);
                Opposed {
                    name,
                    pool,
                    successes: dice::count_successes(&dice, 8),
                    dice,
                    ..Opposed::default()
                }
            });
            if let Some(o) = &opposed {
                spec.difficulty = o.difficulty();
            }
            (opposed, dice::perform(spec, faces))
        });
        let mut payload = Payload::new(result);
        (payload.opposed, payload.request_id) = (opposed, request);
        let amount = payload.result.spec.momentum;
        if amount != 0 {
            payload.momentum_status = Some("pending".into());
        }
        let (roll, vote) = {
            let store = self.store();
            let roll = store.add_roll(&NewRoll {
                game_channel_id: Some(game.channel_id),
                channel_id: place.channel,
                session,
                character_id,
                actor,
                user_id: place.user,
                secret,
                payload: &serde_json::to_value(&payload).expect("a roll is plain data"),
            })?;
            let vote = match session {
                Some(session) if amount != 0 => {
                    let reason = format!("{actor} spends {amount} on a roll (pending vote)");
                    store.change_momentum(session.id, -amount, &reason, Some(place.user), true)?;
                    let label = &payload.result.spec.label;
                    Some(open_vote(
                        &store,
                        game,
                        session,
                        roll,
                        place.user,
                        character_id,
                        amount,
                        label,
                    )?)
                }
                _ => None,
            };
            (roll, vote)
        };

        let practice = session.is_none_or(Session::practice);
        let line = self.momentum_line(session.map(|s| s.id))?;
        let (plain, mut card) = render::roll_message(actor, &payload, practice, line.as_deref());
        card.thumbnail = image;
        let picture = self.picture(game, &payload, Animate::All).await;
        if secret {
            self.record(
                game,
                place.channel,
                character_id,
                &format!("Secret roll: {plain}"),
                Some(&card),
            )
            .await?;
            return Ok(Some(Shown {
                plain,
                card,
                picture,
            }));
        }
        let buttons = roll_buttons(
            roll,
            vote.as_ref().map(|v| v.id),
            session.is_some() && character.is_some() && amount == 0,
            character.is_some(),
            payload.sg_view_needed(),
        );
        let message = Message::text(plain)
            .embed(&card)
            .rows(buttons)
            .quiet()
            .file(picture);
        let posted = self.discord.send(place.channel, message).await?;
        {
            let store = self.store();
            store.update_roll(
                roll,
                &RollUpdate {
                    message_id: Some(posted),
                    ..RollUpdate::default()
                },
            )?;
            if let Some(vote) = &vote {
                store.set_vote_message(vote.id, place.channel, posted)?;
            }
        }
        if let Some(vote) = vote.filter(|v| v.voters.is_empty()) {
            self.settle_vote(vote.id, true, "no other players to ask")
                .await?;
        }
        if payload.result.spec.difficulty_hidden || payload.opposed.is_some() {
            let text = render::sg_outcome_line(actor, &payload);
            self.record(game, place.channel, character_id, &text, None)
                .await?;
        }
        if amount == 0 {
            self.pay_consolation(game, roll).await?;
        }
        if let Some(session) = session {
            self.update_pin(session.id).await?;
        }
        Ok(None)
    }

    /// Add Momentum for a failed or botched roll in a session (p. 73).
    pub async fn pay_consolation(&self, game: &Game, id: i64) -> Result<()> {
        let paid = {
            let store = self.store();
            let Some(roll) = store.roll(id)?.filter(|r| !r.consolation_paid && !r.secret) else {
                return Ok(());
            };
            let session = roll
                .session_id
                .map(|id| store.session(id))
                .transpose()?
                .flatten();
            let Some(session) = session.filter(|s| s.active) else {
                return Ok(());
            };
            let mut payload = payload(&roll)?;
            if payload.is("pending") {
                return Ok(());
            }
            let out = payload.outcome();
            let amount = momentum::consolation(out.failed(), out.botch);
            let done = RollUpdate {
                consolation_paid: Some(true),
                ..RollUpdate::default()
            };
            if amount == 0 {
                store.update_roll(id, &done)?;
                None
            } else {
                let reason = format!(
                    "{}'s {}",
                    roll.actor,
                    if out.botch { "botch" } else { "failure" }
                );
                let change = change_pool(&store, session.id, amount, &reason)?;
                (payload.consolation, payload.consolation_log_id) = (amount, change.log);
                payload.consolation_undone = false;
                save(&store, id, &payload, done)?;
                Some((session, change, reason))
            }
        };
        if let Some((session, change, reason)) = paid {
            self.announce(game, &session, &change, &reason).await?;
            self.refresh_roll(id, None).await?;
        }
        Ok(())
    }

    /// Add Enhancement to a roll after it was rolled. Enhancement never changes the dice, so this gives the same result
    /// as picking the bonus first. `opponent` adds it to the other side of an opposed roll instead.
    pub async fn add_bonus(
        &self,
        id: i64,
        bonuses: &[(String, i64)],
        by: &str,
        opponent: bool,
    ) -> Result<Payload> {
        let labels: Vec<String> = bonuses
            .iter()
            .map(|(name, value)| format!("{name} +{value}"))
            .collect();
        let total: i64 = bonuses.iter().map(|(_, value)| value).sum();
        let (roll, game, session, returned, repay) = {
            let store = self.store();
            let Some(roll) = store.roll(id)? else {
                return sorry("That roll is gone.");
            };
            let mut now = payload(&roll)?;
            let before = now.outcome();
            if opponent {
                let Some(o) = &mut now.opposed else {
                    return sorry("This roll isn't opposed.");
                };
                o.enhancement += total;
                o.enhancement_notes.extend(labels.iter().cloned());
                now.result.spec.difficulty = o.difficulty();
            } else {
                let spec = &mut now.result.spec;
                spec.enhancement += total;
                spec.enhancement_notes.extend(
                    labels
                        .iter()
                        .map(|label| format!("{label} added after the roll")),
                );
            }
            let after = now.outcome();
            let session = roll
                .session_id
                .map(|id| store.session(id))
                .transpose()?
                .flatten();
            let (mut returned, mut repay) = (None, false);
            // A pending vote settles Consolation when it closes.
            if !now.is("pending") {
                if before.failed() && after.succeeded {
                    let paid = now.take_back_consolation();
                    if let (true, Some(s)) = (paid != 0, session.as_ref().filter(|s| s.active)) {
                        let reason = format!(
                            "{}'s Consolation removed: a bonus made the roll a success",
                            roll.actor
                        );
                        returned = Some((change_pool(&store, s.id, -paid, &reason)?, reason));
                    }
                } else if before.succeeded && after.failed() {
                    repay = true;
                }
            }
            let update = RollUpdate {
                consolation_paid: repay.then_some(false),
                ..RollUpdate::default()
            };
            save(&store, id, &now, update)?;
            let game = self.game_of(&store, &roll)?;
            (roll, game, session, returned, repay)
        };
        if let (Some((change, reason)), Some(session)) = (&returned, &session) {
            self.announce(&game, session, change, reason).await?;
        }
        self.refresh_roll(id, None).await?;
        if repay {
            self.pay_consolation(&game, id).await?;
        }
        let now = payload(&read_again(&self.store(), id)?)?;
        let whose = if opponent { "the opposition on " } else { "" };
        let text = format!(
            "{by} added {} to {whose}{}'s roll after it was rolled.",
            labels.join(", "),
            roll.actor
        );
        self.record(&game, roll.channel_id, roll.character_id, &text, None)
            .await?;
        if now.result.spec.difficulty_hidden || now.opposed.is_some() {
            let text = render::sg_outcome_line(&roll.actor, &now);
            self.record(&game, roll.channel_id, roll.character_id, &text, None)
                .await?;
        }
        if let Some(session) = session {
            self.update_pin(session.id).await?;
        }
        Ok(now)
    }

    fn game_of(&self, store: &Store, roll: &Roll) -> Result<Game> {
        let game = roll
            .game_channel_id
            .map(|id| store.game(id))
            .transpose()?
            .flatten();
        Ok(game.ok_or(crate::db::Error::Missing("the roll's game"))?)
    }

    /// Update a posted roll. `redraw` also replaces its picture.
    pub async fn refresh_roll(&self, id: i64, redraw: Option<Animate>) -> Result<()> {
        let (roll, payload, vote, session, game) = {
            let store = self.store();
            let Some(roll) = store.roll(id)? else {
                return Ok(());
            };
            let vote = store.vote_for_roll(id)?.filter(|v| v.status == "open");
            let session = roll
                .session_id
                .map(|id| store.session(id))
                .transpose()?
                .flatten();
            let payload = payload(&roll)?;
            let game = self.game_of(&store, &roll)?;
            (roll, payload, vote, session, game)
        };
        let Some(message_id) = roll.message_id else {
            return Ok(());
        };
        let line = self.momentum_line(roll.session_id)?;
        let (plain, mut card) =
            render::roll_message(&roll.actor, &payload, roll.practice, line.as_deref());
        if let Some(c) = roll.character_id {
            // The character's picture stays on the card.
            let found = self.store().character(c)?;
            card.thumbnail = found
                .and_then(|c| c.sheet().ok())
                .map_or(String::new(), |s| s.image);
        }
        let mine = roll.character_id.is_some();
        let buttons = roll_buttons(
            id,
            vote.map(|v| v.id),
            session.is_some_and(|s| s.active) && mine && payload.momentum_status.is_none(),
            mine && !roll.rerolled,
            payload.sg_view_needed(),
        );
        let mut message = Message::text(plain).embed(&card).rows(buttons);
        if let Some(animate) = redraw {
            message = message.file(self.picture(&game, &payload, animate).await);
        }
        if let Err(e) = self
            .discord
            .edit(roll.channel_id, message_id, message)
            .await
        {
            warn!("Couldn't update roll message {message_id}: {e}");
        }
        Ok(())
    }

    /// Spend Momentum on a roll that's already posted. Returns the vote.
    pub async fn spend_after(&self, press: &Press, id: i64, amount: i64) -> Result<()> {
        let (game, session, vote, returned) = {
            let store = self.store();
            let Some(roll) = store.roll(id)? else {
                return sorry("That roll is gone.");
            };
            let mut payload = payload(&roll)?;
            if payload.momentum_status.is_some() {
                return sorry("This roll already has Momentum on it.");
            }
            let session = roll
                .session_id
                .map(|id| store.session(id))
                .transpose()?
                .flatten();
            let Some(session) = session.filter(|s| s.active) else {
                return sorry("This roll's session has ended.");
            };
            if !(1..=momentum::max_spend(session.momentum)).contains(&amount) {
                return sorry("The pool changed. Try a smaller amount.");
            }
            let game = self.game_of(&store, &roll)?;
            self.roll_dice(|faces| payload.result.add_momentum_dice(amount, faces));
            payload.momentum_status = Some("pending".into());
            // A failure already paid Consolation. That Momentum comes back out while the vote decides.
            let paid = payload.take_back_consolation();
            save(
                &store,
                id,
                &payload,
                RollUpdate {
                    consolation_paid: Some(false),
                    ..RollUpdate::default()
                },
            )?;
            let mut returned = None;
            if paid != 0 {
                let reason = format!("{}'s failure is being revisited with Momentum", roll.actor);
                returned = Some((change_pool(&store, session.id, -paid, &reason)?, reason));
            }
            let reason = format!(
                "{} spends {amount} after rolling (pending vote)",
                roll.actor
            );
            store.change_momentum(session.id, -amount, &reason, Some(press.user), true)?;
            let label = &payload.result.spec.label;
            let vote = open_vote(
                &store,
                &game,
                &session,
                id,
                press.user,
                roll.character_id,
                amount,
                label,
            )?;
            if let Some(message) = roll.message_id {
                store.set_vote_message(vote.id, roll.channel_id, message)?;
            }
            (game, session, vote, returned)
        };
        let done = Message::text("Momentum dice rolled. The vote is on the result.").rows(vec![]);
        self.discord.update(press, done).await?;
        if let Some((change, reason)) = &returned {
            self.announce(&game, &session, change, reason).await?;
        }
        self.refresh_roll(id, Some(Animate::Momentum)).await?;
        self.update_pin(session.id).await?;
        if vote.voters.is_empty() {
            self.settle_vote(vote.id, true, "no other players to ask")
                .await?;
        }
        Ok(())
    }

    pub async fn reroll(&self, press: &Press, id: i64, edge: &str) -> Result<()> {
        let (roll, game, session, returned, label) = {
            let store = self.store();
            let Some(roll) = store.roll(id)? else {
                return sorry("That roll is gone.");
            };
            if roll.rerolled {
                return sorry("This roll was already rerolled.");
            }
            let mut payload = payload(&roll)?;
            let new = self.roll_dice(|faces| dice::perform(payload.result.spec.clone(), faces));
            let old = std::mem::replace(&mut payload.result, new);
            payload.reroll_of = Some(Rerolled {
                base: old.base,
                momentum_dice: old.momentum_dice,
            });
            payload.reroll_edge = Some(edge.into());
            let paid = payload.take_back_consolation();
            let update = RollUpdate {
                rerolled: Some(true),
                consolation_paid: Some(false),
                ..RollUpdate::default()
            };
            save(&store, id, &payload, update)?;
            let session = roll
                .session_id
                .map(|id| store.session(id))
                .transpose()?
                .flatten()
                .filter(|s| s.active);
            let mut returned = None;
            if let (true, Some(s)) = (paid != 0, &session) {
                let reason = format!("{}'s Consolation removed by a reroll", roll.actor);
                returned = Some((change_pool(&store, s.id, -paid, &reason)?, reason));
            }
            let game = self.game_of(&store, &roll)?;
            (roll, game, session, returned, payload.result.spec.label)
        };
        self.discord
            .reply(press, Message::text("Rerolled."))
            .await?;
        if let (Some((change, reason)), Some(session)) = (&returned, &session) {
            self.announce(&game, session, change, reason).await?;
        }
        self.refresh_roll(id, Some(Animate::All)).await?;
        self.pay_consolation(&game, id).await?;
        let text = format!("{} rerolled {label} using {edge}.", roll.actor);
        self.record(&game, roll.channel_id, roll.character_id, &text, None)
            .await?;
        Ok(())
    }

    /// Close a vote. Rejected spends go back in the pool. Rolls get their final result.
    pub async fn settle_vote(&self, id: i64, passed: bool, note: &str) -> Result<()> {
        let status = if passed { "passed" } else { "rejected" };
        let (vote, session, game, roll) = {
            let store = self.store();
            let Some(vote) = store.vote(id)?.filter(|v| v.status == "open") else {
                return Ok(());
            };
            store.close_vote(id, status)?;
            let session = store
                .session(vote.session_id)?
                .ok_or(crate::db::Error::Missing("the vote's session"))?;
            let game = store
                .game(session.game_channel_id)?
                .ok_or(crate::db::Error::Missing("the vote's game"))?;
            if !passed {
                store.change_momentum(
                    session.id,
                    vote.amount,
                    "rejected spend returned",
                    None,
                    false,
                )?;
            }
            let mut found = None;
            if let Some(roll) = vote.roll_id.map(|id| store.roll(id)).transpose()?.flatten() {
                let mut payload = payload(&roll)?;
                payload.momentum_status = Some(status.into());
                save(&store, roll.id, &payload, RollUpdate::default())?;
                found = Some((roll, payload));
            }
            (vote, session, game, found)
        };
        if let Some((roll, payload)) = roll {
            // A passed vote keeps the same picture. A rejected one crosshatches and dims the Momentum dice.
            self.refresh_roll(roll.id, (!passed).then_some(Animate::Nothing))
                .await?;
            self.pay_consolation(&game, roll.id).await?;
            if payload.result.spec.difficulty_hidden {
                let text = format!(
                    "With the vote settled: {}",
                    render::sg_outcome_line(&roll.actor, &payload)
                );
                self.record(&game, roll.channel_id, roll.character_id, &text, None)
                    .await?;
            }
        } else if let (Some(channel), Some(message)) = (vote.channel_id, vote.message_id) {
            let text = render::settled_vote_text(&vote, passed, note);
            // The vote stands even when its post is gone.
            let _ = self
                .discord
                .edit(channel, message, Message::text(text).rows(vec![]).quiet())
                .await;
        }
        self.update_pin(session.id).await?;
        let word = if passed { "passed" } else { "was rejected" };
        let note = if note.is_empty() {
            String::new()
        } else {
            format!(" ({note})")
        };
        let text = format!(
            "Momentum vote {word}: {} for {}.{note}",
            vote.amount, vote.reason
        );
        self.record(&game, session.thread_id, vote.character_id, &text, None)
            .await?;
        Ok(())
    }
}

/// Read a roll again after it changed.
fn read_again(store: &Store, id: i64) -> Result<Roll> {
    Ok(store
        .roll(id)?
        .ok_or(crate::db::Error::Missing("the roll"))?)
}

/// Take 1 Inspiration for a Facet and add it to the roll. Returns what to save and what to log.
fn check_facet(
    store: &Store,
    character: Option<&Character>,
    session: Option<&Session>,
    actor: &str,
    facet: &str,
    spec: &mut RollSpec,
) -> Result<(Resources, String)> {
    let Some(character) = character else {
        return sorry("Facets need a character with a sheet.");
    };
    let mut res = store.resources(character, session)?;
    if res.inspiration < 1 {
        return sorry(format!(
            "{actor} has no Inspiration left to spend on a Facet."
        ));
    }
    let name = title(facet);
    let rating = facet_rating(&character.sheet()?, facet);
    if rating < 1 {
        return sorry(format!("{actor}'s {name} Facet is 0, so it adds nothing."));
    }
    res.inspiration -= 1;
    spec.enhancement += rating;
    spec.enhancement_notes.push(format!("{name} Facet"));
    let text = format!(
        "{actor} spent 1 Inspiration on the {name} Facet ({} left).",
        res.inspiration
    );
    Ok((res, text))
}

pub fn facet_rating(sheet: &Sheet, facet: &str) -> i64 {
    sheet
        .facets
        .iter()
        .find(|(name, _)| *name == facet)
        .map_or(0, |(_, rating)| *rating)
}

#[allow(clippy::too_many_arguments)]
fn open_vote(
    store: &Store,
    game: &Game,
    session: &Session,
    roll: i64,
    requester: i64,
    character: Option<i64>,
    amount: i64,
    label: &str,
) -> Result<Vote> {
    let voters = voters_for(store, session, requester)?;
    Ok(store.create_vote(
        session,
        &NewVote {
            roll_id: Some(roll),
            requester_id: requester,
            character_id: character,
            amount,
            reason: &format!("+{amount} dice on {label}"),
            voters: &voters,
            hours: game.vote_hours,
        },
    )?)
}

fn vote_buttons(vote: i64) -> Vec<serde_json::Value> {
    let (yes, no) = (format!("sp:vote:{vote}:y"), format!("sp:vote:{vote}:n"));
    vec![
        button(yes, "Approve Momentum", Style::Success),
        button(no, "Reject Momentum", Style::Danger),
    ]
}

/// The buttons on a posted roll: votes on the first row, the roller's next, the SG's last. At most three a row, so
/// they're easy to tap on a phone. They keep working after the bot restarts.
fn roll_buttons(
    roll: i64,
    vote: Option<i64>,
    spend: bool,
    reroll: bool,
    sg: bool,
) -> Vec<Vec<serde_json::Value>> {
    let votes = vote.map_or(vec![], vote_buttons);
    let mut actions = Vec::new();
    if spend {
        actions.push(button(
            format!("sp:spend:{roll}"),
            "Spend Momentum",
            Style::Primary,
        ));
    }
    if reroll {
        actions.push(button(
            format!("sp:reroll:{roll}"),
            "Reroll",
            Style::Secondary,
        ));
    }
    actions.push(button(
        format!("sp:bonus:{roll}"),
        "Add Bonus",
        Style::Secondary,
    ));
    let lock = with_emoji(
        button(format!("sp:sgroll:{roll}"), "SG", Style::Secondary),
        "🔒",
    );
    vec![votes, actions, if sg { vec![lock] } else { vec![] }]
}
