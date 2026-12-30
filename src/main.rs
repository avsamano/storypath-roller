use std::process::ExitCode;

use storypath_roller::{bot, db::Store, dice::System, discord::Discord, game::App};
use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::fmt::time::ChronoLocal;
use tracing_subscriber::prelude::*;

/// A setting from the environment. Blank counts as not set.
fn setting(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn stop(problem: impl std::fmt::Display) -> ExitCode {
    eprintln!("{problem}");
    ExitCode::FAILURE
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let level = match setting("LOG_LEVEL")
        .unwrap_or_default()
        .to_uppercase()
        .as_str()
    {
        "DEBUG" => LevelFilter::DEBUG,
        "WARNING" => LevelFilter::WARN,
        "ERROR" | "CRITICAL" => LevelFilter::ERROR,
        _ => LevelFilter::INFO,
    };
    // The Discord library's own notes are only for tracking down connection problems.
    let library = if level == LevelFilter::DEBUG {
        level
    } else {
        level.min(LevelFilter::WARN)
    };
    let filter = Targets::new()
        .with_default(library)
        .with_target("storypath_roller", level);
    // Local time, from TZ.
    let clock = ChronoLocal::new("%F %T".into());
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_timer(clock),
        )
        .with(filter)
        .init();

    let Some(token) = setting("DISCORD_TOKEN") else {
        return stop("DISCORD_TOKEN isn't set. Copy .env.example to .env and add your bot token.");
    };
    let test_server = match setting("DEV_GUILD_ID").map(|id| id.parse()) {
        Some(Err(_)) => return stop("DEV_GUILD_ID should be a server's ID, which is only digits."),
        other => other.and_then(Result::ok),
    };
    let path = setting("STORYPATH_DB").unwrap_or_else(|| {
        if std::path::Path::new("/data").is_dir() {
            "/data/storypath.db"
        } else {
            "storypath.db"
        }
        .into()
    });
    let store = match Store::open(&path) {
        Ok(store) => store,
        Err(e) => return stop(format!("Couldn't open {path}: {e}")),
    };
    let app = App::new(store, Discord::new(&token, None), Box::new(System));
    match bot::run(app, &token, test_server, None).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => stop(e),
    }
}
