//! /sg: the Storyguide's panel.

use serde_json::Value;

use crate::character_panel::{
    CharacterPanel, read_upload, send_template, status_name, status_text,
};
use crate::db::{Character, STATUSES, Session};
use crate::discord::{Press, Result, sorry};
use crate::game::{App, Place, mention};
use crate::initiative::InitiativePanel;
use crate::message::{
    Choice, DARK_GOLD, Embed, Field, Message, Style, button, button_unless, channel_menu, cut,
    form, menu, menu_of_many, people_menu, title, upload_form,
};
use crate::momentum;
use crate::panel::{Ids, Next, Screen, show};
use crate::request_panel::RequestPanel;
use crate::roll_panel::{SgPicker, digits};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    /// The channel has no game yet.
    Setup,
    #[default]
    Home,
    Session,
    Start,
    Cast,
    Reset,
    End,
    Rolls,
    Momentum,
    Players,
    Player,
    Import,
    Settings,
    Log,
}

impl Page {
    const ALL: [(Page, &str, &str); 14] = [
        (Page::Setup, "setup", "Set up a game"),
        (Page::Home, "home", "Storyguide"),
        (Page::Session, "session", "Session"),
        (Page::Start, "start", "Start a session"),
        (Page::Cast, "cast", "Session cast"),
        (Page::Reset, "reset", "Reset the session"),
        (Page::End, "end", "End the session"),
        (Page::Rolls, "rolls", "Rolls"),
        (Page::Momentum, "momentum", "Momentum"),
        (Page::Players, "players", "Players"),
        (Page::Player, "player", "Player"),
        (Page::Import, "import", "Import a sheet"),
        (Page::Settings, "settings", "Settings"),
        (Page::Log, "log", "Game history"),
    ];

    fn named(name: &str) -> Self {
        Self::ALL
            .iter()
            .find(|(_, n, _)| *n == name)
            .map_or(Page::Home, |(page, ..)| *page)
    }

    fn title(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(page, ..)| *page == self)
            .map_or("", |(.., title)| title)
    }
}

/// Someone in the game, with the name they roll under.
struct Member {
    character: Character,
    name: String,
}

pub struct SgPanel {
    campaign: i64,
    in_thread: bool,
    place: Option<Place>,
    page: Page,
    note: Option<String>,
    /// What's going on in the game, for the top of most pages.
    summary: Vec<String>,
    roster: Vec<Member>,
    player: Option<i64>,
    /// Text worked out when a page opens: what a reset or an end will do, or the game's history.
    details: Vec<String>,
    /// The character the history is about, or everyone.
    about: Option<i64>,
    /// Who an imported sheet belongs to.
    owner: Option<i64>,
    // How to start a session
    practice: bool,
    momentum: Option<i64>,
    refill: bool,
}

/// The place's session, for pages that need one. It may have ended since the page opened.
fn session(place: &Place) -> Result<&Session> {
    match &place.session {
        Some(session) => Ok(session),
        None => sorry("This thread's session has ended."),
    }
}

fn names<'a>(names: impl Iterator<Item = &'a str>, none: &str) -> String {
    let list: Vec<&str> = names.collect();
    if list.is_empty() {
        none.into()
    } else {
        list.join(", ")
    }
}

fn people(count: usize, what: &str) -> String {
    format!("{count} {what}{}", if count == 1 { "" } else { "s" })
}

async fn log(app: &App, place: &Place, character: Option<i64>, text: &str) -> Result<()> {
    app.record(&place.game, place.channel, character, text, None)
        .await
        .map(drop)
}

/// The owner as part of a sentence.
fn belongs(owner: Option<i64>) -> String {
    owner.map_or("the SG, as an NPC".into(), |o| format!("<@{o}>"))
}

impl SgPanel {
    // What it shows

    pub fn render(&mut self, ids: &Ids<'_>) -> Message {
        let mut lines = Vec::new();
        if let Some(note) = &self.note {
            lines.extend([format!("✓ {note}"), String::new()]);
        }
        lines.extend(self.text());
        let card = Embed {
            title: self.page.title().into(),
            description: cut(&lines.join("\n"), 4000),
            color: DARK_GOLD,
            ..Embed::default()
        };
        show(&card, self.rows(ids))
    }

    fn text(&self) -> Vec<String> {
        let Some(place) = &self.place else {
            return vec![
                format!("{} has no game yet.", mention(self.campaign)),
                "Setting one up makes this channel a campaign. Threads under it become session threads.".into(),
            ];
        };
        match self.page {
            Page::Session if !self.in_thread => {
                vec![
                    "Sessions run in threads. Open a thread under this channel and run /sg there."
                        .into(),
                ]
            }
            Page::Start => self.start_text(),
            Page::Cast => {
                let cast = place.session.as_ref().map_or(&[][..], |s| &s.cast_ids);
                let cast = self
                    .roster
                    .iter()
                    .filter(|m| cast.contains(&m.character.id))
                    .map(|m| m.name.as_str());
                vec![
                    "Pick everyone in this session. Momentum's cap and votes follow the cast."
                        .into(),
                    format!("**Cast**: {}", names(cast, "nobody")),
                ]
            }
            Page::Reset | Page::End => self.details.clone(),
            Page::Rolls => vec![
                "**Request a Roll** asks players to roll, with a Difficulty you set.".into(),
                "**SG Roll** rolls for an NPC or a one-off, with an option to keep it secret."
                    .into(),
            ],
            Page::Players if self.roster.is_empty() => {
                vec![
                    "No characters yet. Players import theirs with /character, or import one here."
                        .into(),
                ]
            }
            Page::Players => {
                let line = |m: &Member| {
                    let owner = m
                        .character
                        .owner_id
                        .map_or("SG".into(), |o| format!("<@{o}>"));
                    format!("**{}** · {} · {owner}", m.name, status_text(&m.character))
                };
                self.roster.iter().map(line).collect()
            }
            Page::Player => {
                let Some(m) = self.picked() else {
                    return vec!["That character is gone.".into()];
                };
                let c = &m.character;
                let full_name = c.sheet().map_or_else(|_| c.name.clone(), |s| s.name);
                vec![
                    format!("**{full_name}**"),
                    format!("**Status**: {}", status_text(c)),
                    format!("**Belongs to**: {}", belongs(c.owner_id)),
                    String::new(),
                    "Open Character manages their Inspiration, injuries, rolls, and sheet.".into(),
                ]
            }
            Page::Import => {
                let owner = self
                    .owner
                    .map_or("nobody, so it loads as an NPC".into(), |o| {
                        format!("<@{o}>")
                    });
                vec![
                    format!("**Belongs to**: {owner}"),
                    String::new(),
                    "Pick a player to import a sheet for them, or leave it empty for an NPC. Then press Upload \
                     Sheet."
                        .into(),
                ]
            }
            Page::Settings => {
                let game = &place.game;
                let log = game.sg_log_channel_id.map_or("off".into(), mention);
                vec![
                    format!(
                        "**Vote timer**: silent players count as yes after {} hours",
                        game.vote_hours
                    ),
                    format!(
                        "**Dice animation**: {}",
                        if game.animate { "on" } else { "off" }
                    ),
                    format!(
                        "**SG log channel**: {log}. A copy of the history goes there as it happens."
                    ),
                    String::new(),
                    "History shows secret rolls, hidden results, and every change, privately."
                        .into(),
                ]
            }
            Page::Log => {
                let about = self
                    .roster
                    .iter()
                    .find(|m| Some(m.character.id) == self.about);
                let heading = about.map(|m| [format!("Only **{}**", m.name), String::new()]);
                heading
                    .into_iter()
                    .flatten()
                    .chain(self.details.iter().cloned())
                    .collect()
            }
            Page::Setup | Page::Home | Page::Session | Page::Momentum => self.summary.clone(),
        }
    }

    fn active(&self) -> impl Iterator<Item = &Member> {
        self.roster
            .iter()
            .filter(|m| m.character.status == "active")
    }

    fn picked(&self) -> Option<&Member> {
        self.roster
            .iter()
            .find(|m| Some(m.character.id) == self.player)
    }

    /// One Momentum for each player with an active character.
    fn fresh_pool(&self) -> i64 {
        let mut owners: Vec<i64> = self.active().filter_map(|m| m.character.owner_id).collect();
        owners.sort_unstable();
        owners.dedup();
        owners.len() as i64
    }

    fn start_text(&self) -> Vec<String> {
        let kind = if self.practice {
            "Practice. Changes to characters stay in this thread."
        } else {
            "Canon"
        };
        let pool = match self.momentum {
            Some(pool) => pool.to_string(),
            None => format!("{} (fresh pool, one per player)", self.fresh_pool()),
        };
        vec![
            format!("**Type**: {kind}"),
            format!("**Starting Momentum**: {pool}"),
            format!("**Inspiration**: {}", if self.refill { "refilled" } else { "kept where it is" }),
            format!("**Cast**: {}", names(self.active().map(|m| m.name.as_str()), "nobody yet")),
            String::new(),
            "Joining a thread already in play? Set Momentum to the pool it has now, and keep Inspiration.".into(),
        ]
    }

    fn rows(&self, ids: &Ids<'_>) -> Vec<Vec<Value>> {
        let plain = |action: &str, label: &str| ids.button(action, label);
        let green = |action: &str, label: &str| button(ids.of(action), label, Style::Success);
        let red = |action: &str, label: &str| button(ids.of(action), label, Style::Danger);
        let unless = |off: bool, action: &str, label: &str| {
            button_unless(off, ids.of(action), label, Style::Secondary)
        };
        let back = |page: &str| button(ids.of(&format!("go:{page}")), "◂ Back", Style::Primary);
        let Some(place) = &self.place else {
            return vec![vec![green("setup", "Set Up Game")]];
        };
        let no_session = place.session.is_none();
        match self.page {
            Page::Setup | Page::Home => vec![
                vec![
                    plain("go:session", "Session"),
                    plain("go:rolls", "Rolls"),
                    unless(no_session, "initiative", "Initiative"),
                ],
                vec![
                    unless(no_session, "go:momentum", "Momentum"),
                    plain("go:players", "Players"),
                    plain("go:settings", "Settings"),
                ],
            ],
            Page::Session if !self.in_thread => vec![vec![back("home")]],
            Page::Session if no_session => vec![vec![green("go:start", "Start ▸"), back("home")]],
            Page::Session => vec![
                vec![
                    plain("scene", "New Scene"),
                    plain("go:cast", "Cast"),
                    plain("go:reset", "Reset"),
                ],
                vec![red("go:end", "End"), back("home")],
            ],
            Page::Start => {
                let pick = |on: bool, action: &str, label: &str| {
                    let (mark, style) = if on {
                        ("✓ ", Style::Primary)
                    } else {
                        ("", Style::Secondary)
                    };
                    button(ids.of(action), format!("{mark}{label}"), style)
                };
                let refill = if self.refill {
                    "✓ Refill Insp."
                } else {
                    "Refill Insp."
                };
                vec![
                    vec![
                        pick(!self.practice, "canon", "Canon"),
                        pick(self.practice, "practice", "Practice"),
                        plain("refill", refill),
                    ],
                    vec![
                        plain("start-", "Mom −"),
                        plain("start+", "Mom +"),
                        unless(self.momentum.is_none(), "fresh", "Fresh Pool"),
                    ],
                    vec![green("start", "Start"), back("session")],
                ]
            }
            Page::Cast => {
                let cast = place.session.as_ref().map_or(&[][..], |s| &s.cast_ids);
                let options = self.roster.iter().filter(|m| {
                    matches!(m.character.status.as_str(), "active" | "npc" | "away") && !no_session
                });
                let choice = |m: &Member| {
                    let c = &m.character;
                    Choice::new(&m.name, c.id.to_string(), cast.contains(&c.id))
                        .about(status_text(c))
                };
                let choices: Vec<Choice> = options.take(25).map(choice).collect();
                let menu =
                    (!choices.is_empty()).then(|| menu_of_many(ids.of("cast"), "Cast", &choices));
                vec![menu.into_iter().collect(), vec![back("session")]]
            }
            Page::Reset => vec![vec![red("reset", "Confirm Reset"), back("session")]],
            Page::End => vec![vec![red("end", "End Session"), back("session")]],
            Page::Rolls => vec![vec![
                green("request", "Request a Roll"),
                plain("sg-roll", "SG Roll"),
                back("home"),
            ]],
            Page::Momentum => vec![
                vec![
                    plain("add", "Add"),
                    plain("take", "Remove"),
                    plain("set", "Set"),
                ],
                vec![
                    plain("reset-pool", "Reset"),
                    plain("undo", "Undo Last"),
                    back("home"),
                ],
            ],
            Page::Players => vec![
                self.roster_menu(ids, "player", "Pick a character", None),
                vec![
                    plain("go:import", "Import Sheet"),
                    plain("template", "Get Template"),
                    back("home"),
                ],
            ],
            Page::Player => {
                let Some(m) = self.picked() else {
                    return vec![vec![back("players")]];
                };
                let c = &m.character;
                let status = |s: &&str| Choice::new(status_name(s), *s, c.status == *s);
                let statuses: Vec<Choice> = STATUSES.iter().map(status).collect();
                vec![
                    vec![menu(ids.of("status"), "Status", &statuses)],
                    vec![people_menu(ids.of("give"), "Give to a player", false)],
                    vec![
                        green("character", "Open Character"),
                        unless(c.owner_id.is_none(), "npc", "Make NPC"),
                        back("players"),
                    ],
                ]
            }
            Page::Import => vec![
                vec![people_menu(
                    ids.of("owner"),
                    "Who it belongs to (empty for an NPC)",
                    true,
                )],
                vec![green("upload", "Upload Sheet"), back("players")],
            ],
            Page::Settings => {
                let animate = if place.game.animate {
                    "✓ Dice Animation"
                } else {
                    "Dice Animation"
                };
                let no_log = place.game.sg_log_channel_id.is_none();
                vec![
                    vec![
                        plain("hours", "Vote Timer"),
                        plain("animate", animate),
                        plain("log", "History"),
                    ],
                    vec![channel_menu(
                        ids.of("log-channel"),
                        "SG log channel (optional)",
                    )],
                    vec![unless(no_log, "log-off", "Log Channel Off"), back("home")],
                ]
            }
            Page::Log => vec![
                self.roster_menu(ids, "about", "Filter by character", Some("Everyone")),
                vec![back("settings")],
            ],
        }
    }

    /// A menu of everyone in the game. `everyone` adds a first choice for all of them at once.
    fn roster_menu(
        &self,
        ids: &Ids<'_>,
        action: &str,
        label: &str,
        everyone: Option<&str>,
    ) -> Vec<Value> {
        if self.roster.is_empty() {
            return vec![];
        }
        let all = everyone.map(|text| Choice::new(text, "all", self.about.is_none()));
        let picked = |id: i64| everyone.is_some() && self.about == Some(id);
        let member = |m: &Member| {
            let id = m.character.id;
            Choice::new(&m.name, id.to_string(), picked(id))
        };
        let choices: Vec<Choice> = all
            .into_iter()
            .chain(self.roster.iter().map(member))
            .take(25)
            .collect();
        vec![menu(ids.of(action), label, &choices)]
    }

    // Keeping it current

    /// Read everything the summary and the current page show.
    fn load(&mut self, app: &App, place: Place) -> Result<()> {
        let store = app.store();
        self.roster.clear();
        for character in store.characters(place.game.channel_id, None)? {
            let name = character.sheet()?.roll_name().to_string();
            self.roster.push(Member { character, name });
        }
        let order = |m: &Member| {
            (
                STATUSES.iter().position(|s| *s == m.character.status),
                m.name.clone(),
            )
        };
        self.roster.sort_by_key(order);
        let mut lines = Vec::new();
        match &place.session {
            Some(session) => {
                let kind = if session.practice() {
                    "Practice session"
                } else {
                    "Canon session"
                };
                let cap = momentum::cap(store.counted_players(session)?);
                lines.push(format!("**Session**: {kind}"));
                lines.push(format!("**Momentum**: {} of {cap}", session.momentum));
            }
            None if self.in_thread => lines.push("**Session**: none in this thread".into()),
            None => lines.push("**Session**: open /sg in a thread to run one".into()),
        }
        lines.push(format!(
            "**Players**: {}",
            names(self.active().map(|m| m.name.as_str()), "none yet")
        ));
        let away: Vec<&str> = self
            .roster
            .iter()
            .filter(|m| m.character.status == "away")
            .map(|m| m.name.as_str())
            .collect();
        if !away.is_empty() {
            lines.push(format!("**Away**: {}", away.join(", ")));
        }
        let votes = match &place.session {
            Some(session) => store.open_votes(Some(session.id))?.len(),
            None => 0,
        };
        let requests = store.open_requests(place.channel)? as usize;
        let mut waiting = Vec::new();
        if votes > 0 {
            waiting.push(people(votes, "Momentum vote"));
        }
        if requests > 0 {
            waiting.push(format!(
                "{} not rolled yet",
                people(requests, "roll request")
            ));
        }
        lines.push(format!(
            "**Waiting**: {}",
            names(waiting.iter().map(String::as_str), "nothing")
        ));
        self.summary = lines;
        drop(store);
        self.place = Some(place);
        Ok(())
    }

    /// Go to a page and show what's there now.
    async fn go(
        &mut self,
        app: &App,
        press: &Press,
        page: Page,
        note: Option<String>,
    ) -> Result<Next> {
        let place = app.place(press).await?;
        match page {
            Page::Reset => self.details = reset_details(app, session(&place)?)?,
            Page::End => self.details = end_details(app, session(&place)?)?,
            Page::Log => self.details = history(app, &place, self.about)?,
            _ => {}
        }
        (self.page, self.note) = (page, note);
        self.load(app, place)?;
        Ok(Next::Show)
    }

    pub async fn returned(&mut self, app: &App, press: &Press, note: Option<String>) -> Result<()> {
        // The panel for one character goes back to that player. Everything else goes back to the start.
        let page = if self.page == Page::Player {
            Page::Player
        } else {
            Page::Home
        };
        self.go(app, press, page, note).await.map(drop)
    }

    // Clicks

    pub async fn press(
        &mut self,
        app: &App,
        press: &Press,
        action: &str,
        ids: &Ids<'_>,
    ) -> Result<Next> {
        if let Some(page) = action.strip_prefix("go:") {
            return self.go(app, press, Page::named(page), None).await;
        }
        if action == "setup" {
            if !app.sg_of(press, self.campaign).await {
                return sorry("Only this channel's SG can set up a game here.");
            }
            app.store()
                .setup_game(self.campaign, press.guild.unwrap_or_default(), None)?;
            let note = "Game ready. Players can now run /character to import their sheets.";
            return self.go(app, press, Page::Home, Some(note.into())).await;
        }
        if action == "template" {
            return send_template(app, press).await;
        }
        if let Some(form) = self.form(ids, press, action) {
            app.discord.ask(press, form).await?;
            return Ok(Next::Stay);
        }
        let place = app.place(press).await?;
        let mut page = self.page;
        let mut note = None;
        match action {
            // Other screens
            "initiative" => return Ok(Next::Push(InitiativePanel::screen(app, &place)?)),
            "request" => return Ok(Next::Push(RequestPanel::screen(app, &place)?)),
            "sg-roll" => return Ok(Next::Push(SgPicker::screen(app, &place)?)),
            "character" => {
                let Some(id) = self.player else {
                    return Ok(Next::Show);
                };
                return Ok(Next::Push(CharacterPanel::for_sg(app, &place, id)?));
            }
            // Starting a session
            "canon" => self.practice = false,
            "practice" => self.practice = true,
            "refill" => self.refill = !self.refill,
            "fresh" => self.momentum = None,
            "start-" | "start+" => {
                let by = if action == "start+" { 1 } else { -1 };
                let pool = self.momentum.unwrap_or_else(|| self.fresh_pool());
                self.momentum = Some((pool + by).clamp(0, 99));
            }
            "start" => (note, page) = (Some(self.start(app, &place).await?), Page::Session),
            // Running one
            "scene" => note = Some(new_scene(app, &place, press.field("title")).await?),
            "cast" => note = Some(set_cast(app, &place, &press.values).await?),
            "reset" => (note, page) = (Some(self.reset(app, press, &place).await?), Page::Session),
            "end" => (note, page) = (Some(end(app, &place).await?), Page::Session),
            "add" | "take" | "set" | "reset-pool" | "undo" => {
                note = Some(change_momentum(app, press, &place, action).await?);
            }
            // Players
            "player" => (self.player, page) = (press.value().parse().ok(), Page::Player),
            "status" => note = Some(self.set_status(app, press, &place).await?),
            "give" => {
                note = Some(
                    self.give(app, press, &place, press.value().parse().ok())
                        .await?,
                )
            }
            "npc" => note = Some(self.give(app, press, &place, None).await?),
            "owner" => self.owner = press.value().parse().ok(),
            "upload" => {
                (note, page) = (Some(self.import(app, press, &place).await?), Page::Players)
            }
            // Settings
            "hours" => {
                let Some(hours) = digits(press.field("hours")).filter(|n| (1..=168).contains(n))
                else {
                    return sorry("Use 1 to 168 hours.");
                };
                app.store().set_vote_hours(place.game.channel_id, hours)?;
                note = Some(format!("Momentum votes now wait {hours} hours."));
            }
            "animate" => {
                let on = !place.game.animate;
                app.store().set_animate(place.game.channel_id, on)?;
                note = Some(format!(
                    "Dice animation is {}.",
                    if on { "on" } else { "off" }
                ));
            }
            "log-channel" => note = Some(self.set_log(app, press, &place).await?),
            "log-off" => {
                app.store().set_sg_log(place.game.channel_id, None)?;
                note = Some("The SG log channel is off. History still has everything.".into());
            }
            "log" => (self.about, page) = (None, Page::Log),
            "about" => self.about = press.value().parse().ok(),
            _ => {}
        }
        self.go(app, press, page, note).await
    }

    /// The form a button opens, if it opens one.
    fn form(&self, ids: &Ids<'_>, press: &Press, action: &str) -> Option<Value> {
        if press.form {
            return None;
        }
        let id = ids.of(action);
        let place = self.place.as_ref()?;
        let change = |id, title| {
            form(
                id,
                title,
                "",
                &[
                    Field::new("amount", "Amount", 2).value("1"),
                    Field::new("reason", "Reason", 100).optional(),
                ],
            )
        };
        Some(match action {
            "scene" => form(
                id,
                "New scene",
                "",
                &[Field::new("title", "Scene title (optional)", 80).optional()],
            ),
            "add" => change(id, "Add Momentum"),
            "take" => change(id, "Remove Momentum"),
            "set" => {
                let now = place
                    .session
                    .as_ref()
                    .map_or(String::new(), |s| s.momentum.to_string());
                form(
                    id,
                    "Set Momentum",
                    "",
                    &[Field::new("value", "Momentum", 2).value(now)],
                )
            }
            "hours" => {
                let field = Field::new("hours", "Hours before silent players count as yes", 3);
                form(
                    id,
                    "Vote timer",
                    "",
                    &[field.value(place.game.vote_hours.to_string())],
                )
            }
            "upload" => upload_form(id, "Import a character"),
            _ => return None,
        })
    }

    async fn start(&self, app: &App, place: &Place) -> Result<String> {
        if place.session.is_some() {
            return sorry("This thread already has a session.");
        }
        let kind = if self.practice { "practice" } else { "canon" };
        let (session, cast) = {
            let store = app.store();
            let active = store.characters(place.game.channel_id, Some(&["active"]))?;
            let ids: Vec<i64> = active.iter().map(|c| c.id).collect();
            let game = place.game.channel_id;
            let session =
                store.start_session(place.channel, game, kind, &ids, self.momentum, self.refill)?;
            (session, roll_names(&active)?)
        };
        let cast = names(cast.iter().map(String::as_str), "nobody yet");
        let word = if self.practice {
            "Practice session"
        } else {
            "Session"
        };
        let mut text = format!(
            "## 🎬 {word} started\n• Momentum: {}\n• Cast: {cast}\n• Inspiration {}",
            session.momentum,
            if self.refill {
                "refilled"
            } else {
                "kept where it was"
            }
        );
        if self.practice {
            text += "\n• Inspiration, injuries, and other changes stay in this thread";
        }
        app.tell_everyone(place, Message::text(text)).await;
        app.update_pin(session.id).await?;
        log(
            app,
            place,
            None,
            &format!(
                "{word} started with Momentum {}. Cast: {cast}.",
                session.momentum
            ),
        )
        .await?;
        Ok(format!("{word} started."))
    }

    async fn reset(&self, app: &App, press: &Press, place: &Place) -> Result<String> {
        let session = session(place)?;
        let snapshot = {
            let store = app.store();
            let snapshot = store.snapshot(session)?;
            let start = momentum::starting_pool(store.counted_players(session)?);
            store.set_momentum(session.id, start, "session reset", Some(press.user))?;
            store.refill_inspiration(session)?;
            snapshot
        };
        app.update_pin(session.id).await?;
        let undo = button(
            format!("sp:snap:{snapshot}"),
            "Undo reset (SG)",
            Style::Secondary,
        );
        let text = "🔄 The SG reset the session: Momentum and Inspiration are back to their starting values.";
        app.tell_everyone(place, Message::text(text).rows(vec![vec![undo]]))
            .await;
        let changes = self.details.get(1..).unwrap_or_default().join("\n");
        log(
            app,
            place,
            None,
            &format!("{} reset the session.\n{changes}", press.name),
        )
        .await?;
        Ok("Session reset. The post in the thread has an Undo button.".into())
    }

    async fn set_status(&self, app: &App, press: &Press, place: &Place) -> Result<String> {
        let Some(m) = self.picked() else {
            return sorry("That character is gone.");
        };
        let (c, status) = (&m.character, press.value());
        if matches!(status, "active" | "away") && c.owner_id.is_none() {
            return sorry(format!("{} has no player. Give them one first.", c.name));
        }
        app.store().set_status(c.id, status, None)?;
        let did = format!("{} is now {status}.", c.name);
        app.tell_everyone(place, Message::text(format!("📋 {did}")))
            .await;
        log(
            app,
            place,
            Some(c.id),
            &format!("<@{}> set {} to {status}.", press.user, c.name),
        )
        .await?;
        Ok(did)
    }

    async fn give(
        &self,
        app: &App,
        press: &Press,
        place: &Place,
        owner: Option<i64>,
    ) -> Result<String> {
        let Some(m) = self.picked() else {
            return sorry("That character is gone.");
        };
        let c = &m.character;
        {
            let store = app.store();
            store.set_owner(c.id, owner)?;
            match owner {
                None => store.set_status(c.id, "npc", None)?,
                Some(_) if c.status == "npc" => store.set_status(c.id, "active", None)?,
                Some(_) => {}
            }
        }
        let who = owner.map_or("the SG as an NPC".into(), |o| format!("<@{o}>"));
        let did = format!("{} now belongs to {who}.", c.name);
        app.tell_everyone(place, Message::text(format!("📋 {did}")))
            .await;
        log(
            app,
            place,
            Some(c.id),
            &format!("<@{}> gave {} to {who}.", press.user, c.name),
        )
        .await?;
        Ok(did)
    }

    async fn import(&self, app: &App, press: &Press, place: &Place) -> Result<String> {
        let (sheet, text) = read_upload(app, press).await?;
        let saved = app
            .store()
            .save_character(place.game.channel_id, self.owner, &sheet, &text)?;
        let (c, replaced) = saved;
        let verb = if replaced { "updated" } else { "imported" };
        let did = format!(
            "<@{}> {verb} {name}'s sheet. {name} belongs to {}.",
            press.user,
            belongs(self.owner),
            name = c.name
        );
        app.tell_everyone(place, Message::text(format!("📄 {did}")))
            .await;
        log(app, place, Some(c.id), &did).await?;
        Ok(format!("{} {}.", title(verb), c.name))
    }

    async fn set_log(&self, app: &App, press: &Press, place: &Place) -> Result<String> {
        let channel = press.value().parse().unwrap_or_default();
        let text = format!(
            "This channel gets a copy of {}'s history.",
            mention(self.campaign)
        );
        if app
            .discord
            .send(channel, Message::text(text).quiet())
            .await
            .is_err()
        {
            return sorry(
                "The bot can't post in that channel. Add it to the channel's permissions first.",
            );
        }
        app.store()
            .set_sg_log(place.game.channel_id, Some(channel))?;
        Ok(format!(
            "{} now gets a copy of the history.",
            mention(channel)
        ))
    }
}

fn roll_names(characters: &[Character]) -> Result<Vec<String>> {
    characters
        .iter()
        .map(|c| Ok(c.sheet()?.roll_name().to_string()))
        .collect()
}

/// What Confirm Reset would change.
fn reset_details(app: &App, session: &Session) -> Result<Vec<String>> {
    let store = app.store();
    let start = momentum::starting_pool(store.counted_players(session)?);
    let mut lines = vec![
        "This puts things back to the start of a session:".into(),
        format!("Momentum {} → {start}", session.momentum),
    ];
    for c in store.cast(session)? {
        let (sheet, now) = (c.sheet()?, store.resources(&c, Some(session))?.inspiration);
        if now != sheet.inspiration {
            lines.push(format!(
                "{}'s Inspiration {now} → {}",
                sheet.roll_name(),
                sheet.inspiration
            ));
        }
    }
    lines.push("Injuries stay as they are. The post gets an Undo button.".into());
    Ok(lines)
}

/// What End Session would do.
fn end_details(app: &App, session: &Session) -> Result<Vec<String>> {
    let votes = app.store().open_votes(Some(session.id))?;
    let mut lines = vec![
        "End this session? Rolls in this thread will no longer change Momentum or characters."
            .into(),
    ];
    if !votes.is_empty() {
        lines.push(
            "These open votes will pass, since unanswered voters count as yes. Veto any first if you need to:".into(),
        );
        lines.extend(
            votes
                .iter()
                .map(|v| format!("• {} Momentum for {}", v.amount, v.reason)),
        );
    }
    Ok(lines)
}

/// The newest events that fit on a card, oldest first.
fn history(app: &App, place: &Place, about: Option<i64>) -> Result<Vec<String>> {
    let (mut lines, mut length) = (Vec::new(), 0);
    for event in app.store().events(place.game.channel_id, about, 25)? {
        let elsewhere = event
            .channel_id
            .filter(|c| *c != 0 && *c != place.game.channel_id);
        let place_name = elsewhere.map_or(String::new(), |c| format!(" {}", mention(c)));
        let line = format!(
            "<t:{}:R>{place_name} {}",
            event.created_at as i64, event.text
        );
        length += line.chars().count() + 1;
        if length > 3600 {
            break;
        }
        lines.push(line);
    }
    lines.reverse();
    if lines.is_empty() {
        lines.push("Nothing in the history yet.".into());
    }
    Ok(lines)
}

/// Everyone in the cast below their full Inspiration gets 1 back.
async fn new_scene(app: &App, place: &Place, scene: &str) -> Result<String> {
    let session = session(place)?;
    let mut gained = Vec::new();
    {
        let store = app.store();
        for c in store.cast(session)? {
            let (sheet, mut res) = (c.sheet()?, store.resources(&c, Some(session))?);
            if res.inspiration < sheet.inspiration {
                res.inspiration += 1;
                store.save_resources(&res)?;
                gained.push(sheet.roll_name().to_string());
            }
        }
    }
    let heading = if scene.is_empty() {
        "New scene".into()
    } else {
        format!("New scene: {scene}")
    };
    let regain = if gained.is_empty() {
        String::new()
    } else {
        let verb = if gained.len() == 1 {
            "regains"
        } else {
            "regain"
        };
        format!(" {} {verb} 1 Inspiration.", gained.join(", "))
    };
    app.tell_everyone(place, Message::text(format!("🎞️ {heading}.{regain}")))
        .await;
    log(app, place, None, &format!("{heading}.")).await?;
    Ok("New scene started.".into())
}

async fn set_cast(app: &App, place: &Place, picked: &[String]) -> Result<String> {
    let session = session(place)?;
    let ids: Vec<i64> = picked.iter().filter_map(|v| v.parse().ok()).collect();
    app.store().set_cast(session.id, &ids)?;
    app.update_pin(session.id).await?;
    let (cast, cap) = {
        let store = app.store();
        let now = store
            .session(session.id)?
            .unwrap_or_else(|| session.clone());
        (
            roll_names(&store.cast(&now)?)?,
            momentum::cap(store.counted_players(&now)?),
        )
    };
    let cast = names(cast.iter().map(String::as_str), "nobody");
    app.tell_everyone(
        place,
        Message::text(format!("🎭 Cast: {cast}. The Momentum cap is now {cap}.")),
    )
    .await;
    log(app, place, None, &format!("Cast changed to {cast}.")).await?;
    Ok("Cast updated.".into())
}

async fn end(app: &App, place: &Place) -> Result<String> {
    let session = session(place)?;
    let votes = app.store().open_votes(Some(session.id))?;
    for vote in votes {
        app.settle_vote(vote.id, true, "session ended, silence counts as yes")
            .await?;
    }
    app.store().end_session(session.id)?;
    app.update_pin(session.id).await?;
    let kind = if session.practice() {
        "Practice session"
    } else {
        "Session"
    };
    let archive = button(
        format!("sp:archive:{}", session.thread_id),
        "Archive thread",
        Style::Secondary,
    );
    let text = format!("🏁 {kind} ended. Rolls here no longer change Momentum or characters.");
    app.tell_everyone(place, Message::text(text).rows(vec![vec![archive]]))
        .await;
    log(app, place, None, &format!("{kind} ended.")).await?;
    Ok(format!("{kind} ended."))
}

/// The SG's changes to the Momentum pool: add, take, set, reset-pool, or undo.
async fn change_momentum(app: &App, press: &Press, place: &Place, action: &str) -> Result<String> {
    let (user, name) = (Some(press.user), &press.name);
    let (did, note) = match action {
        "add" | "take" => {
            let Some(amount) = digits(press.field("amount")).filter(|n| (1..=30).contains(n))
            else {
                return sorry("Use an amount from 1 to 30.");
            };
            let reason = Some(press.field("reason"))
                .filter(|r| !r.is_empty())
                .unwrap_or("SG");
            let by = if action == "add" { amount } else { -amount };
            let session = session(place)?;
            let change = app
                .add_momentum(&place.game, session, by, reason, user)
                .await?;
            return Ok(format!("Momentum is now {}.", change.pool));
        }
        "set" => {
            let Some(value) = digits(press.field("value")).filter(|n| *n <= 99) else {
                return sorry("Use a number from 0 to 99.");
            };
            let session = session(place)?;
            app.store()
                .set_momentum(session.id, value, "set by SG", user)?;
            (
                format!("{name} set Momentum to {value}."),
                format!("Momentum set to {value}."),
            )
        }
        "reset-pool" => {
            let session = session(place)?;
            let store = app.store();
            let start = momentum::starting_pool(store.counted_players(session)?);
            store.set_momentum(session.id, start, "reset by SG", user)?;
            (
                format!("{name} reset Momentum to {start}."),
                format!("Momentum reset to {start}."),
            )
        }
        _ => {
            let session = session(place)?;
            let store = app.store();
            let Some(entry) = store.last_momentum(session.id)? else {
                return sorry("Nothing to undo.");
            };
            let what = format!("{} ({:+})", entry.reason, entry.delta);
            store.change_momentum(
                session.id,
                -entry.delta,
                &format!("undo: {}", entry.reason),
                user,
                false,
            )?;
            store.mark_undone(entry.id)?;
            (
                format!("{name} undid a Momentum change: {what}."),
                format!("Undid: {what}."),
            )
        }
    };
    app.update_pin(session(place)?.id).await?;
    log(app, place, None, &did).await?;
    Ok(note)
}

/// /sg
pub async fn open(app: &App, press: &Press) -> Result<()> {
    if press.guild.is_none() {
        return sorry("Use /sg in a campaign channel or one of its threads.");
    }
    let campaign = press.parent.unwrap_or(press.channel);
    if !app.sg_of(press, campaign).await {
        return sorry(
            "Only this channel's SG can use /sg. An admin makes someone SG by allowing them Manage Threads in this \
             channel's own permissions.",
        );
    }
    let mut panel = SgPanel {
        campaign,
        in_thread: press.parent.is_some(),
        place: None,
        page: Page::Setup,
        note: None,
        summary: Vec::new(),
        roster: Vec::new(),
        player: None,
        details: Vec::new(),
        about: None,
        owner: None,
        practice: false,
        momentum: None,
        refill: true,
    };
    let set_up = app.store().game(campaign)?.is_some();
    if set_up {
        panel.go(app, press, Page::Home, None).await?;
    }
    app.open_panel(press, Screen::Sg(Box::new(panel))).await
}
