//! Buttons on posted messages. Everything they need is in the button's ID or the database, so they keep working after
//! the bot restarts. The IDs match the Python version's, so either version can answer the other's posts.

use crate::db::RollUpdate;
use crate::discord::{Press, Result, sorry};
use crate::game::{App, payload};
use crate::message::{Choice, Field, Message, Style, button, form, menu};
use crate::momentum;
use crate::render;
use crate::roll_panel::{BonusPanel, Picks, RollPanel};
use crate::sheet;

/// `id` is what follows `sp:`.
pub async fn press(app: &App, press: &Press, id: &str) -> Result<()> {
    let mut parts = id.split(':');
    let kind = parts.next().unwrap_or_default();
    let Some(id) = parts.next().and_then(|n| n.parse::<i64>().ok()) else {
        return app.discord.ignore(press).await;
    };
    match kind {
        "vote" => vote(app, press, id, parts.next() == Some("y")).await,
        "spend" => ask_spend(app, press, id).await,
        "amount" => {
            app.spend_after(press, id, press.value().parse().unwrap_or_default())
                .await
        }
        "reroll" if press.form => app.reroll(press, id, press.field("edge")).await,
        "reroll" => ask_reroll(app, press, id).await,
        "bonus" => BonusPanel::open(app, press, id).await,
        "req" => open_request(app, press, id).await,
        "sgroll" => sg_view(app, press, id).await,
        "undo-consolation" => undo_consolation(app, press, id).await,
        "sgnote" => sg_note(app, press, id).await,
        "undo" => undo_momentum(app, press, id).await,
        "snap" => undo_reset(app, press, id).await,
        "archive" => archive(app, press, id).await,
        _ => app.discord.ignore(press).await,
    }
}

async fn vote(app: &App, press: &Press, id: i64, approve: bool) -> Result<()> {
    let (vote, session) = {
        let store = app.store();
        let vote = store.vote(id)?.filter(|v| v.status == "open");
        let session = vote
            .as_ref()
            .map(|v| store.session(v.session_id))
            .transpose()?
            .flatten();
        (vote, session)
    };
    let (Some(vote), Some(session)) = (vote, session) else {
        return sorry("That vote is already closed.");
    };
    if app.sg_of(press, session.game_channel_id).await {
        app.discord
            .reply(press, Message::text("Done. Your call as SG settles it."))
            .await?;
        return app
            .settle_vote(
                id,
                approve,
                if approve { "SG approved" } else { "SG vetoed" },
            )
            .await;
    }
    if press.user == vote.requester_id {
        return sorry("You asked for this spend, so you already count as a yes.");
    }
    if !vote.voters.contains(&press.user) {
        return sorry("Only players in this session vote on Momentum.");
    }
    let vote = app.store().cast_ballot(id, press.user, approve)?;
    app.discord
        .reply(press, Message::text("Vote recorded."))
        .await?;
    if !approve {
        return app
            .settle_vote(id, false, &format!("{} rejected", press.name))
            .await;
    }
    if vote.missing().is_empty() {
        return app.settle_vote(id, true, "everyone approved").await;
    }
    // Show who's approved and who's left on the vote's own post.
    if let (None, Some(channel), Some(message)) = (vote.roll_id, vote.channel_id, vote.message_id) {
        let _ = app
            .discord
            .edit(
                channel,
                message,
                Message::text(render::vote_text(&vote)).quiet(),
            )
            .await;
    }
    Ok(())
}

async fn ask_spend(app: &App, press: &Press, id: i64) -> Result<()> {
    let limit = {
        let store = app.store();
        let Some(roll) = store.roll(id)? else {
            return sorry("That roll is gone.");
        };
        if roll.user_id != press.user {
            return sorry("Only the player who rolled can add Momentum to it.");
        }
        if payload(&roll)?.momentum_status.is_some() {
            return sorry("This roll already has Momentum on it.");
        }
        let session = roll
            .session_id
            .map(|s| store.session(s))
            .transpose()?
            .flatten();
        let Some(session) = session.filter(|s| s.active) else {
            return sorry("This roll's session has ended.");
        };
        let limit = momentum::max_spend(session.momentum);
        if limit < 1 {
            return sorry(format!(
                "The pool has {} Momentum, which is too little to spend.",
                session.momentum
            ));
        }
        limit
    };
    let amount = |n: i64| {
        Choice::new(
            format!("{n} Momentum, {n} extra dice"),
            n.to_string(),
            false,
        )
    };
    let amounts: Vec<Choice> = (1..=limit.min(25)).map(amount).collect();
    let text = format!("Add how much Momentum? Up to {limit}.");
    let rows = vec![vec![menu(format!("sp:amount:{id}"), "Amount", &amounts)]];
    app.discord
        .reply(press, Message::text(text).rows(rows))
        .await
}

async fn ask_reroll(app: &App, press: &Press, id: i64) -> Result<()> {
    {
        let store = app.store();
        let Some(roll) = store.roll(id)? else {
            return sorry("That roll is gone.");
        };
        let owner = roll
            .character_id
            .map(|c| store.character(c))
            .transpose()?
            .flatten()
            .map(|c| c.owner_id);
        if owner.is_none_or(|o| o != Some(press.user) && roll.user_id != press.user) {
            return sorry("Only the character's player can reroll this.");
        }
        if roll.rerolled {
            return sorry("This roll was already rerolled.");
        }
        if store.vote_for_roll(id)?.is_some_and(|v| v.status == "open") {
            return sorry("Wait for the Momentum vote to finish before rerolling.");
        }
    }
    let field = Field::new("edge", "Which Edge or ability allows the reroll?", 80);
    app.discord
        .ask(
            press,
            form(format!("sp:reroll:{id}"), "Reroll", "", &[field]),
        )
        .await
}

async fn open_request(app: &App, press: &Press, id: i64) -> Result<()> {
    let place = app.place(press).await?;
    let (request, character) = {
        let store = app.store();
        let Some(request) = store.request(id)?.filter(|r| !r.used) else {
            return sorry("That roll request was already used.");
        };
        let Some(character) = store.character(request.character_id)? else {
            return sorry("That character is gone.");
        };
        (request, character)
    };
    let sheet = character.sheet()?;
    if character.owner_id != Some(press.user) && !(place.sg && character.owner_id.is_none()) {
        return sorry(format!(
            "This request is for {}'s player.",
            sheet.roll_name()
        ));
    }
    let pool = sheet::parse_pool(&request.pool, Some(&sheet))?;
    if pool.attribute.is_none() || pool.skill.is_none() {
        return sorry("This request's pool needs an Attribute and a Skill or Path.");
    }
    let picks = Picks {
        attribute: pool.attribute,
        skill: pool.skill,
        difficulty: Some(request.difficulty),
        complication: request.complication,
        hidden: request.hidden,
        note: request.note,
        request: Some(request.id),
        locked: true,
        opposed: request
            .opposed_pool
            .filter(|n| *n > 0)
            .map(|n| (request.opposed_name.unwrap_or_default(), n)),
        ..Picks::default()
    };
    let screen = RollPanel::screen(app, &place, character, picks)?;
    app.open_panel(press, screen).await
}

/// Show the SG what players don't see on a roll, and let them undo its Consolation.
async fn sg_view(app: &App, press: &Press, id: i64) -> Result<()> {
    let roll = app.store().roll(id)?;
    let Some(roll) = roll else {
        return sorry("This button is for the SG.");
    };
    if !app
        .sg_of(press, roll.game_channel_id.unwrap_or_default())
        .await
    {
        return sorry("This button is for the SG.");
    }
    let payload = payload(&roll)?;
    let mut message = Message::text(format!(
        "**{}**\n{}",
        roll.actor,
        render::sg_details(&payload)
    ))
    .quiet();
    if payload.consolation_stands() {
        let undo = button(
            format!("sp:undo-consolation:{id}"),
            "Undo Consolation",
            Style::Danger,
        );
        message = message.rows(vec![vec![undo]]);
    }
    app.discord.reply(press, message).await
}

async fn undo_consolation(app: &App, press: &Press, id: i64) -> Result<()> {
    let Some(roll) = app.store().roll(id)? else {
        return sorry("That roll is gone.");
    };
    if !app
        .sg_of(press, roll.game_channel_id.unwrap_or_default())
        .await
    {
        return sorry("Only the SG can undo Consolation.");
    }
    let (game, session, pool) = {
        let store = app.store();
        let Some(roll) = store.roll(id)? else {
            return sorry("That roll is gone.");
        };
        let mut payload = payload(&roll)?;
        if !payload.consolation_stands() {
            return sorry("That Consolation was already undone.");
        }
        let session = roll
            .session_id
            .map(|s| store.session(s))
            .transpose()?
            .flatten();
        let Some(session) = session.filter(|s| s.active) else {
            return sorry("This roll's session has ended.");
        };
        let entry = payload
            .consolation_log_id
            .map(|e| store.momentum_entry(e))
            .transpose()?
            .flatten();
        let mut pool = session.momentum;
        if entry.as_ref().is_none_or(|e| !e.undone) {
            // The pool may have been too full to take all of it.
            let delta = entry.as_ref().map_or(payload.consolation, |e| e.delta);
            let reason = format!("undo: {}'s Consolation", roll.actor);
            (pool, _) =
                store.change_momentum(session.id, -delta, &reason, Some(press.user), false)?;
            if let Some(entry) = entry {
                store.mark_undone(entry.id)?;
            }
        }
        payload.consolation_undone = true;
        let json = serde_json::to_value(&payload).expect("a roll is plain data");
        store.update_roll(
            id,
            &RollUpdate {
                payload: Some(&json),
                ..RollUpdate::default()
            },
        )?;
        let game = store.game(session.game_channel_id)?;
        (game, session, pool)
    };
    let text = format!("Consolation undone. Momentum is now {pool}.");
    app.discord
        .update(press, Message::text(text).rows(vec![]))
        .await?;
    app.update_pin(session.id).await?;
    app.refresh_roll(id, None).await?;
    if let Some(game) = game {
        let text = format!(
            "{} undid {}'s Consolation. Pool is now {pool}.",
            press.name, roll.actor
        );
        app.record(&game, roll.channel_id, roll.character_id, &text, None)
            .await?;
    }
    Ok(())
}

/// Show the SG one saved event, such as which secret Gift a player used.
async fn sg_note(app: &App, press: &Press, id: i64) -> Result<()> {
    let event = app.store().event(id)?;
    let Some(event) = event else {
        return sorry("This note is too old, so the bot no longer has it.");
    };
    if !app.sg_of(press, event.game_channel_id).await {
        return sorry("This button is for the SG.");
    }
    app.discord
        .reply(press, Message::text(event.text).quiet())
        .await
}

/// Mark the message an Undo button was on.
async fn mark_undone(app: &App, press: &Press) -> Result<()> {
    let text = format!("{}\nUndone by {}.", press.message, press.name);
    app.discord
        .update(press, Message::text(text).rows(vec![]))
        .await
}

async fn undo_momentum(app: &App, press: &Press, id: i64) -> Result<()> {
    const GONE: &str = "That change was already undone, or it's too old to undo.";
    let session = {
        let store = app.store();
        let entry = store.momentum_entry(id)?.filter(|e| !e.undone);
        entry
            .map(|e| store.session(e.session_id))
            .transpose()?
            .flatten()
    };
    let Some(session) = session else {
        return sorry(GONE);
    };
    if !app.sg_of(press, session.game_channel_id).await {
        return sorry("Only the SG can undo Momentum changes.");
    }
    let (entry, game) = {
        let store = app.store();
        let Some(entry) = store.momentum_entry(id)?.filter(|e| !e.undone) else {
            return sorry(GONE);
        };
        let reason = format!("undo: {}", entry.reason);
        store.change_momentum(session.id, -entry.delta, &reason, Some(press.user), false)?;
        store.mark_undone(id)?;
        (entry, store.game(session.game_channel_id)?)
    };
    app.update_pin(session.id).await?;
    mark_undone(app, press).await?;
    if let Some(game) = game {
        let text = format!(
            "{} undid a Momentum change: {} ({:+}).",
            press.name, entry.reason, entry.delta
        );
        app.record(&game, session.thread_id, None, &text, None)
            .await?;
    }
    Ok(())
}

async fn undo_reset(app: &App, press: &Press, id: i64) -> Result<()> {
    let found = app.store().snapshot_session(id)?;
    let Some(session) = found else {
        return sorry("That reset is too old to undo.");
    };
    if !app.sg_of(press, session.game_channel_id).await {
        return sorry("Only the SG can undo a reset.");
    }
    let (restored, game) = {
        let store = app.store();
        (
            store.restore_snapshot(id)?,
            store.game(session.game_channel_id)?,
        )
    };
    if restored.is_none() {
        return sorry("That reset was already undone.");
    }
    app.update_pin(session.id).await?;
    mark_undone(app, press).await?;
    if let Some(game) = game {
        let text = format!("{} undid the session reset.", press.name);
        app.record(&game, session.thread_id, None, &text, None)
            .await?;
    }
    Ok(())
}

async fn archive(app: &App, press: &Press, thread: i64) -> Result<()> {
    // The button is posted in the thread it archives.
    let campaign = press.parent.filter(|_| press.channel == thread);
    let sg = match campaign {
        Some(campaign) => app.sg_of(press, campaign).await,
        None => false,
    };
    if !sg {
        return sorry("Only the SG can archive this thread.");
    }
    app.discord
        .update(press, Message::new().rows(vec![]))
        .await?;
    if app.discord.archive(thread).await.is_err() {
        return sorry("Discord didn't let the bot archive this thread. It needs Manage Threads.");
    }
    Ok(())
}
