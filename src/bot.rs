//! Runs the bot: connects to Discord, answers clicks, and does the regular chores.

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::task::JoinSet;
use tokio::time::{MissedTickBehavior, interval};
use tracing::{debug, error, info, warn};
use twilight_gateway::{CloseFrame, ConfigBuilder, Intents, Message as Packet, Shard, ShardId};

use crate::db::now;
use crate::discord::{Error, Press, Result};
use crate::game::App;
use crate::message::Message;
use crate::permissions::sg_mentions;
use crate::{buttons, character_panel, roll_panel, sg_panel};

const HELP: &str = "\
**Storypath Roller** has four commands. Each opens a private panel only you can see. Results post for everyone.\n\n\
**/roll** opens your roll panel: pick an Attribute and a Skill, add bonuses or Momentum, and roll.\n\
**/character** shows your character at a glance, with buttons for Inspiration, Gifts, injuries, Momentum, \
your sheet, initiative, roll history, and going away. With no character yet, it walks you through importing one.\n\
**/sg** is the Storyguide's panel: sessions, roll requests, NPC and secret rolls, initiative, Momentum, \
players, and settings.\n\
**/help** shows this.\n\n\
Buttons on posts work for whoever they're meant for: Roll on a request, Approve or Reject on a Momentum vote, \
and 🔒 SG for the Storyguide.\n\
The SG of a campaign channel is whoever has Manage Threads in that channel's own permissions.\n\
Full guide: <https://github.com/avsamano/storypath-roller/wiki>";

fn commands() -> Value {
    let command = |name: &str, about: &str, contexts: Value| json!({"type": 1, "name": name, "description": about, "contexts": contexts, "integration_types": [0]});
    // 0 is a server, and 1 is a private message with the bot.
    json!([
        command("roll", "Open your roll panel", json!([0])),
        command(
            "character",
            "Your character: Inspiration, injuries, Momentum, sheet, and more",
            json!([0])
        ),
        command(
            "sg",
            "The Storyguide's panel: sessions, requests, Momentum, players, settings",
            json!([0])
        ),
        command("help", "How to use Storypath Roller", json!([0, 1])),
    ])
}

async fn answer(app: &App, press: &Press) -> Result<()> {
    if let Some(id) = press.action.strip_prefix("p:") {
        return app.press_panel(press, id).await;
    }
    if let Some(id) = press.action.strip_prefix("sp:") {
        return buttons::press(app, press, id).await;
    }
    match press.command.as_str() {
        "roll" => roll_panel::open(app, press).await,
        "help" => app.discord.reply(press, Message::text(HELP)).await,
        "character" => character_panel::open(app, press).await,
        "sg" => sg_panel::open(app, press).await,
        _ => app.discord.ignore(press).await,
    }
}

/// Answer one click, command, or form. Problems go to the person who clicked.
pub async fn handle(app: &App, press: &Press) {
    let Err(e) = answer(app, press).await else {
        return;
    };
    let text = match &e {
        Error::User(text) => text,
        _ => {
            error!("A click failed ({}{}): {e}", press.command, press.action);
            "Something went wrong. The error is in the bot's log."
        }
    };
    if let Err(e) = app.discord.say(press, text).await {
        debug!("Couldn't tell the person: {e}");
    }
}

/// Close votes that ran out of time, send halfway reminders, and send away-date reminders.
#[derive(Default)]
pub struct Chores {
    /// The last day away dates were checked.
    checked: String,
    last_problem: String,
}

impl Chores {
    pub async fn run(&mut self, app: &App) {
        match self.all(app).await {
            Ok(()) => self.last_problem.clear(),
            Err(e) => {
                // This runs every five minutes, so a lasting problem is logged once, not each time.
                let problem = e.to_string();
                if problem != self.last_problem {
                    error!(
                        "Housekeeping failed: {problem}. It won't log this again until something changes."
                    );
                    self.last_problem = problem;
                }
            }
        }
    }

    async fn all(&mut self, app: &App) -> Result<()> {
        let now = now();
        let votes = app.store().open_votes(None)?;
        for vote in votes {
            if now >= vote.deadline {
                app.settle_vote(vote.id, true, "time ran out, silence counts as yes")
                    .await?;
            } else if !vote.reminded && now >= f64::midpoint(vote.created_at, vote.deadline) {
                // Marked first, so a post that fails can't repeat every five minutes.
                app.store().mark_reminded(vote.id)?;
                let missing: Vec<String> =
                    vote.missing().iter().map(|m| format!("<@{m}>")).collect();
                if let (false, Some(channel)) = (missing.is_empty(), vote.channel_id) {
                    let hours = (((vote.deadline - now) / 3600.0).round_ties_even() as i64).max(1);
                    let text = format!(
                        "Reminder: a Momentum vote ({} for {}) is waiting on {}. It passes in about {hours} hours if \
                         nobody objects.",
                        vote.amount,
                        vote.reason,
                        missing.join(" ")
                    );
                    let mut message = Message::text(text);
                    if let Some(id) = vote.message_id {
                        message = message.reply_to(id);
                    }
                    app.discord.send(channel, message).await?;
                }
            }
        }
        let today = chrono::Local::now().format("%F").to_string();
        if self.checked != today {
            let due = app.store().away_due(&today)?;
            for c in due {
                app.store().clear_away_reminder(c.id)?;
                let game = app.store().game(c.game_channel_id)?;
                let Some(game) = game else { continue };
                let text = format!(
                    "{} was due back today ({}). Their player can mark them back in /character, or the SG in \
                     /sg Players.",
                    c.name,
                    c.away_until.as_deref().unwrap_or_default()
                );
                app.record(&game, game.channel_id, Some(c.id), &text, None)
                    .await?;
                let Some(campaign) = app.discord.channel(game.channel_id).await else {
                    continue;
                };
                let mentions = sg_mentions(&campaign.grants, campaign.guild);
                let message =
                    Message::text(format!("📋 {mentions} {text}").replace("  ", " ")).loud();
                if let Err(e) = app.discord.send(game.channel_id, message).await {
                    warn!(
                        "Couldn't post the away reminder in {}: {e}",
                        game.channel_id
                    );
                }
            }
            self.checked = today;
        }
        Ok(())
    }
}

/// A steady timer that doesn't rush to catch up after the computer sleeps.
fn every(period: Duration) -> tokio::time::Interval {
    let mut timer = interval(period);
    timer.set_missed_tick_behavior(MissedTickBehavior::Delay);
    timer
}

/// Finishes when the bot is asked to stop, by Ctrl+C or by Docker.
async fn asked_to_stop() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = terminate.recv() => {}
                _ = tokio::signal::ctrl_c() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

/// Connect and keep running until asked to stop. `gateway` replaces Discord's own address, for tests.
pub async fn run(
    app: Arc<App>,
    token: &str,
    test_server: Option<u64>,
    gateway: Option<String>,
) -> Result<()> {
    app.discord.log_in().await?;
    app.discord.set_commands(commands(), test_server).await?;
    match test_server {
        Some(id) => info!("Commands synced to test server {id}"),
        None => info!("Commands synced globally. New servers can take up to an hour to see them."),
    }

    let mut config = ConfigBuilder::new(token.into(), Intents::GUILDS); // no privileged intents needed
    if let Some(gateway) = gateway {
        config = config.proxy_url(gateway);
    }
    let mut shard = Shard::with_config(ShardId::ONE, config.build());

    let chores = tokio::spawn({
        let app = app.clone();
        async move {
            let mut chores = Chores::default();
            let (mut slow, mut quick) = (
                every(Duration::from_secs(300)),
                every(Duration::from_secs(15)),
            );
            loop {
                tokio::select! {
                    _ = slow.tick() => chores.run(&app).await,
                    _ = quick.tick() => app.close_old_panels().await,
                }
            }
        }
    });

    let mut work = JoinSet::new();
    let stop = asked_to_stop();
    tokio::pin!(stop);
    let stopping = loop {
        tokio::select! {
            () = &mut stop => break true,
            Some(done) = work.join_next(), if !work.is_empty() => {
                if let Err(e) = done {
                    error!("A click failed: {e}");
                }
            }
            packet = shard.next() => match packet {
                Some(Ok(Packet::Text(text))) => receive(&app, &text, &mut work),
                Some(Ok(Packet::Close(frame))) => debug!("Disconnected from Discord: {frame:?}"),
                Some(Err(e)) => warn!("Connection problem, trying again: {e}"),
                None => break false,
            }
        }
    };
    if stopping {
        info!("Stopping");
        // Say goodbye, so the bot shows as offline right away. There may be no connection to say it on.
        shard.close(CloseFrame::NORMAL);
        let goodbye =
            async { while !matches!(shard.next().await, Some(Ok(Packet::Close(_))) | None) {} };
        let _ = tokio::time::timeout(Duration::from_secs(2), goodbye).await;
    }
    chores.abort();
    // Let clicks that are partway done finish.
    let finish = async { while work.join_next().await.is_some() {} };
    let _ = tokio::time::timeout(Duration::from_secs(6), finish).await;
    if stopping {
        Ok(())
    } else {
        Err(Error::Discord(
            "the connection was refused. Check the bot token".into(),
        ))
    }
}

fn receive(app: &Arc<App>, text: &str, work: &mut JoinSet<()>) {
    let Ok(packet) = serde_json::from_str::<Value>(text) else {
        return;
    };
    let (kind, data) = (packet["t"].as_str().unwrap_or_default(), &packet["d"]);
    match kind {
        "READY" => {
            let servers = data["guilds"].as_array().map_or(0, Vec::len);
            info!(
                "Logged in as {} in {servers} servers",
                data["user"]["username"].as_str().unwrap_or("the bot")
            );
        }
        "INTERACTION_CREATE" => {
            if let Some(press) = Press::read(data) {
                let app = app.clone();
                work.spawn(async move { handle(&app, &press).await });
            }
        }
        _ => app.discord.observe(kind, data),
    }
}
