//! The /character and /sg panels, played through the way people click them.

use std::time::Duration;

use storypath_roller::bot::{self, Chores};
use testkit::{ANA, BEA, GAME, LOG, NEW_CHANNEL, SG, STRANGER, THREAD, World, sheet_for};

fn has(text: &str, words: &str) {
    assert!(text.contains(words), "{words:?} isn't in:\n{text}");
}

fn lacks(text: &str, words: &str) {
    assert!(!text.contains(words), "{words:?} is in:\n{text}");
}

#[tokio::test]
async fn setting_up_and_importing() {
    let w = World::empty().await;
    w.command(ANA, GAME, "sg").await;
    has(&w.private(ANA).text(), "SG");
    w.command(SG, GAME, "sg").await;
    has(&w.panel(SG).text(), "has no game yet");
    w.press(SG, "Set Up Game").await;
    has(&w.panel(SG).text(), "Game ready");

    w.command(ANA, GAME, "character").await;
    has(&w.panel(ANA).text(), "You don't have a character");
    w.press(ANA, "Get Template").await;
    let (name, file) = w.private(ANA).file.unwrap();
    assert_eq!(name, "character-template.yaml");
    has(&String::from_utf8(file).unwrap(), "character:");
    has(
        &w.private(ANA).text(),
        "https://github.com/avsamano/storypath-roller/wiki",
    );

    w.press(ANA, "Import Sheet").await;
    w.upload(ANA, b"character: 5").await;
    has(&w.private(ANA).text(), "character should have named fields");
    w.press(ANA, "Import Sheet").await;
    w.upload(ANA, &[0xFF; 20]).await;
    lacks(&w.private(ANA).text(), "Something went wrong");
    w.press(ANA, "Import Sheet").await;
    w.upload(ANA, sheet_for("Ana One").as_bytes()).await;
    has(&w.panel(ANA).text(), "Imported Ana One.");
    has(&w.post_in(GAME).text(), "<@11> imported Ana One's sheet.");
    assert!(w.post_in(GAME).notifies.is_empty());
}

#[tokio::test]
async fn replacing_a_sheet_keeps_injuries() {
    let w = World::new().await;
    w.command(ANA, GAME, "character").await;
    w.press(ANA, "Injuries").await;
    w.pick(ANA, "Take a Condition", &["Bruised"]).await;
    w.press_all(ANA, &["◂ Back", "Sheet", "Download"]).await;
    let (_, file) = w.private(ANA).file.unwrap();
    let new = String::from_utf8(file)
        .unwrap()
        .replace("cunning: 3", "cunning: 4");
    w.press(ANA, "Replace Sheet").await;
    w.upload(ANA, new.as_bytes()).await;
    assert_eq!(
        w.character("Ana One")
            .sheet()
            .unwrap()
            .trait_value("cunning"),
        Some(3)
    ); // not yet
    w.press(ANA, "Confirm Replace").await;
    let ana = w.character("Ana One");
    assert_eq!(ana.sheet().unwrap().trait_value("cunning"), Some(4));
    assert_eq!(ana.injuries, ["bruised"]);
}

#[tokio::test]
async fn roll_setups_are_saved_and_removed() {
    let w = World::new().await;
    w.command(ANA, GAME, "roll").await;
    w.pick(ANA, "Attribute", &["Cunning"]).await;
    w.pick(ANA, "Skill or Path", &["Enigmas"]).await;
    w.press(ANA, "Note").await;
    w.fill(ANA, &[("note", "Eyes on it")]).await;
    w.press(ANA, "Save Roll Setup").await;
    let form = w.discord.form(ANA).unwrap().to_string();
    for words in [
        "Cunning + Enigmas",
        "your note",
        "dice are rolled fresh every time",
    ] {
        has(&form, words);
    }
    w.fill(ANA, &[("name", "Search the scene")]).await;
    has(
        &w.panel(ANA).text(),
        "✓ Saved roll setup: Search the scene.",
    );
    w.press(ANA, "Adjust").await;
    lacks(&w.panel(ANA).text(), "✓ Saved"); // shown once
    has(&w.character("Ana One").sheet_yaml, "name: Search the scene");

    w.command(ANA, GAME, "character").await;
    w.press_all(ANA, &["Sheet", "Roll Setups"]).await;
    has(
        &w.panel(ANA).text(),
        "**Search the scene**: Cunning + Enigmas. *Eyes on it*",
    );
    assert_eq!(w.panel(ANA).button("Remove Setup")["disabled"], true);
    w.pick(ANA, "Pick a setup to remove", &["Search"]).await;
    w.press(ANA, "Remove Setup").await;
    has(
        &w.panel(ANA).text(),
        "Removed roll setup: Search the scene.",
    );
    assert_eq!(w.character("Ana One").sheet_yaml, sheet_for("Ana One"));
}

#[tokio::test]
async fn another_skill_starts_at_the_first_page_of_bonuses() {
    let w = World::new().await;
    let gear: String = (0..30)
        .map(|n| format!("  - name: Tool {n}\n    enhancement: 1\n"))
        .collect();
    w.add_sheet(
        &sheet_for("Ana One").replace("gear:\n", &format!("gear:\n{gear}")),
        Some(ANA),
    );
    w.command(ANA, GAME, "roll").await;
    w.pick(ANA, "Skill or Path", &["Aim"]).await;
    w.press_all(ANA, &["Bonuses", "Bonuses 1/2"]).await;
    has(
        w.panel(ANA).button("Bonuses")["label"].as_str().unwrap(),
        "2/2",
    );
    w.press(ANA, "◂ Back").await;
    w.pick(ANA, "Saved roll setups", &["Talk"]).await;
    w.press(ANA, "Bonuses").await;
    has(
        w.panel(ANA).button("Bonuses")["label"].as_str().unwrap(),
        "1/2",
    );
}

#[tokio::test]
async fn inspiration_gifts_and_injuries() {
    let w = World::in_session().await;
    w.command(ANA, THREAD, "character").await;
    w.press_all(ANA, &["Inspiration", "Spend"]).await;
    w.fill(ANA, &[("reason", "Dramatic Editing")]).await;
    has(
        &w.post().text(),
        "Ana spends 1 Inspiration: Dramatic Editing. 2 left.",
    );
    w.pick(ANA, "Use a Gift", &["Read the Room"]).await;
    has(
        &w.post().text(),
        "Ana uses Read the Room (1 Inspiration, 1 left).",
    );
    w.press(ANA, "Spend").await;
    w.fill(ANA, &[("amount", "5"), ("reason", "too much")])
        .await;
    has(&w.private(ANA).text(), "Ana has 1 Inspiration.");

    // Stamina 3 gives these four boxes, and then Taken Out.
    w.press_all(ANA, &["◂ Back", "Injuries"]).await;
    for level in ["Bruised", "Injured", "Injured", "Maimed"] {
        w.pick(ANA, "Take a Condition", &[level]).await;
    }
    has(&w.post().text(), "Ana takes a Maimed Condition");
    assert_eq!(w.panel(ANA).choices("Take a Condition"), ["Taken Out"]);
    let before = w.momentum();
    w.pick(ANA, "Take a Condition", &["Taken Out"]).await;
    assert!(w.resources("Ana One").taken_out);
    assert_eq!(w.momentum(), before + 3);
    let post = w.post();
    has(
        &post.text(),
        "Ana is **Taken Out**. The group gains 3 Momentum",
    );
    w.press_on(ANA, &post, "Undo (SG)").await;
    has(&w.private(ANA).text(), "Only the SG");
    w.press_on(SG, &post, "Undo (SG)").await;
    has(&w.post().text(), "Undone by Storyguide.");
    assert_eq!(w.momentum(), before);
    w.pick(ANA, "Heal a Condition", &["Recover from Taken Out"])
        .await;
    assert!(!w.resources("Ana One").taken_out);

    // The injuries count on rolls, when the player says they apply.
    w.press_all(ANA, &["◂ Back", "🎲 Roll", "Adjust", "Maimed"])
        .await;
    w.press(ANA, "Dice +").await;
    has(&w.panel(ANA).text(), "Complications +");
}

#[tokio::test]
async fn a_secret_gift_hides_its_name() {
    let w = World::new().await;
    let text = sheet_for("Ana One").replace(
        "    keyword: Fixer, Empathy",
        "    keyword: Fixer, Empathy\n    secret: true",
    );
    w.add_sheet(&text, Some(ANA));
    w.start("canon", None);
    w.command(ANA, THREAD, "character").await;
    w.press(ANA, "Inspiration").await;
    w.pick(ANA, "Use a Gift", &["Read the Room"]).await;
    let post = w.post();
    has(&post.text(), "a secret Gift");
    lacks(&post.text(), "Read the Room");
    w.press_on(BEA, &post, "SG").await;
    has(&w.private(BEA).text(), "for the SG");
    w.press_on(SG, &post, "SG").await;
    has(&w.private(SG).text(), "Read the Room");
}

#[tokio::test]
async fn going_away_and_coming_back() {
    let w = World::in_session().await;
    w.command(BEA, THREAD, "character").await;
    w.press_all(BEA, &["More", "Going Away"]).await;
    w.fill(BEA, &[("until", "soon")]).await;
    has(&w.private(BEA).text(), "Write the date as year-month-day");
    w.press(BEA, "Going Away").await;
    w.fill(BEA, &[("until", "2020-01-02")]).await;
    has(&w.post().text(), "Bea Two is away until 2020-01-02.");
    w.press(BEA, "🎲 Roll").await;
    has(&w.private(BEA).text(), "Bea is away and can't roll.");
    // The day has come, so the SG hears about it, once.
    let mut chores = Chores::default();
    chores.run(&w.app).await;
    let reminder = w.post_in(GAME);
    has(&reminder.text(), "Bea Two was due back today");
    has(&reminder.text(), "<@&50>");
    chores.run(&w.app).await;
    Chores::default().run(&w.app).await;
    assert_eq!(w.post_in(GAME).id, reminder.id);
    w.press_all(BEA, &["More", "I'm Back"]).await;
    assert_eq!(w.character("Bea Two").status, "active");
}

#[tokio::test]
async fn a_session_from_start_to_end() {
    let w = World::new().await;
    let guard = w.add("Guard Boss", None);
    w.command(SG, GAME, "sg").await;
    w.press(SG, "Session").await;
    has(&w.panel(SG).text(), "Open a thread under this channel");
    w.command(SG, THREAD, "sg").await;
    w.press_all(
        SG,
        &[
            "Session",
            "Start ▸",
            "Practice",
            "Canon",
            "Mom +",
            "Mom +",
            "Refill Insp.",
            "Start",
        ],
    )
    .await;
    has(
        &w.post_with("🎬 Session started").text(),
        "• Momentum: 4\n• Cast: Ana, Bea\n• Inspiration kept where it was",
    );
    let tracker = w.discord.last(|p| p.pinned).unwrap();
    has(&tracker.text(), "Momentum: **4** of 6");

    w.press(SG, "Cast").await;
    w.pick(SG, "Cast", &["Ana", "Guard"]).await;
    has(
        &w.post().text(),
        "Cast: Ana, Guard. The Momentum cap is now 3.",
    ); // one player
    let session = w.app.store().active_session(THREAD).unwrap().unwrap();
    assert!(session.cast_ids.contains(&guard));

    w.command(ANA, THREAD, "character").await;
    w.press_all(ANA, &["Inspiration", "Spend"]).await;
    w.fill(ANA, &[("amount", "2"), ("reason", "Editing")]).await;
    w.press_all(SG, &["◂ Back", "New Scene"]).await;
    w.fill(SG, &[("title", "The Docks")]).await;
    has(
        &w.post().text(),
        "New scene: The Docks. Ana regains 1 Inspiration.",
    );
    assert_eq!(w.resources("Ana One").inspiration, 2);

    w.press(SG, "Reset").await;
    has(&w.panel(SG).text(), "Ana's Inspiration 2 → 3");
    w.press(SG, "Confirm Reset").await;
    assert_eq!((w.momentum(), w.resources("Ana One").inspiration), (1, 3));
    let post = w.post();
    w.press_on(SG, &post, "Undo reset (SG)").await;
    assert_eq!((w.momentum(), w.resources("Ana One").inspiration), (4, 2));
    w.click(SG, &post, post.button("Undo reset (SG)"), None)
        .await;
    has(&w.private(SG).text(), "already undone");

    w.press_all(SG, &["End", "End Session"]).await;
    let post = w.post();
    has(&post.text(), "🏁 Session ended.");
    has(
        &w.discord.post(tracker.id).text(),
        "This session has ended.",
    );
    w.press_on(ANA, &post, "Archive thread").await;
    has(
        &w.private(ANA).text(),
        "Only the SG can archive this thread.",
    );
    assert!(w.discord.archived().is_empty());
    w.press_on(SG, &post, "Archive thread").await;
    assert_eq!(w.discord.archived(), [THREAD]);
}

#[tokio::test]
async fn the_sg_changes_momentum() {
    let w = World::in_session().await;
    w.command(SG, THREAD, "sg").await;
    w.press_all(SG, &["Momentum", "Add"]).await;
    w.fill(SG, &[("amount", "9")]).await;
    assert_eq!(w.momentum(), 6); // the cap is three for each player
    w.press(SG, "Undo Last").await;
    assert_eq!(w.momentum(), 2);
    w.press(SG, "Remove").await;
    w.fill(SG, &[("amount", "1"), ("reason", "trouble")]).await;
    assert_eq!(w.momentum(), 1);
    has(&w.post_in(LOG).text(), "trouble");
    w.press(SG, "Set").await;
    w.fill(SG, &[("value", "5")]).await;
    assert_eq!(w.momentum(), 5);
    w.press(SG, "Reset").await;
    assert_eq!(w.momentum(), 2);
    w.press(SG, "Add").await;
    w.fill(SG, &[("amount", "none")]).await;
    has(&w.private(SG).text(), "Use an amount from 1 to 30.");
}

#[tokio::test]
async fn spending_momentum_without_a_roll() {
    let w = World::new().await;
    w.add("Cy Three", Some(STRANGER));
    w.start("canon", Some(6));
    w.command(ANA, THREAD, "character").await;
    w.press(ANA, "Momentum").await;
    assert_eq!(w.panel(ANA).button("Start vote")["disabled"], true);
    w.pick(ANA, "Skill Trick", &["Already Inside"]).await;
    w.press(ANA, "+").await;
    w.press(ANA, "Start vote").await;
    assert_eq!(w.momentum(), 4);
    let vote = w.post();
    has(&vote.text(), "## Spend 2 Momentum?");
    has(&vote.text(), "Waiting on: <@12>, <@13>");
    w.press_on(BEA, &vote, "Approve").await;
    has(&w.post().text(), "Waiting on: <@13>");
    w.press_on(STRANGER, &vote, "Reject").await;
    has(&w.post().text(), "## Momentum spend rejected");
    assert_eq!(w.momentum(), 6);
    has(&w.panel(ANA).text(), "Vote started.");

    // Once time runs out, silence counts as yes.
    w.press(ANA, "Momentum").await;
    w.press(ANA, "Reason").await;
    w.fill(ANA, &[("reason", "Luck")]).await;
    w.app.store().set_vote_hours(GAME, 0).unwrap();
    w.press(ANA, "Start vote").await;
    Chores::default().run(&w.app).await;
    has(&w.post().text(), "## Spent 1 Momentum");
    assert_eq!(w.momentum(), 5);
}

#[tokio::test]
async fn managing_players() {
    let w = World::in_session().await;
    w.command(SG, THREAD, "sg").await;
    w.press_all(SG, &["Players", "Import Sheet", "Upload Sheet"])
        .await;
    w.upload(SG, sheet_for("Guard Boss").as_bytes()).await;
    assert_eq!(w.character("Guard Boss").status, "npc");
    w.pick(SG, "Pick a character", &["Guard"]).await;
    w.pick_id(SG, "Give to a player", STRANGER).await;
    let guard = w.character("Guard Boss");
    assert_eq!(
        (guard.owner_id, guard.status.as_str()),
        (Some(STRANGER), "active")
    );
    w.press(SG, "Make NPC").await;
    w.pick(SG, "Status", &["Away"]).await;
    has(&w.private(SG).text(), "Guard Boss has no player.");

    // The SG's view of a character can set Inspiration without posting it.
    w.press_all(SG, &["◂ Back"]).await;
    w.pick(SG, "Pick a character", &["Ana"]).await;
    w.press_all(SG, &["Open Character", "Inspiration", "Set"])
        .await;
    // Ana gets hurt while that form is open.
    w.command(ANA, THREAD, "character").await;
    w.press(ANA, "Injuries").await;
    w.pick(ANA, "Take a Condition", &["Injured"]).await;
    w.fill(SG, &[("value", "1")]).await;
    let ana = w.resources("Ana One");
    assert_eq!(
        (ana.inspiration, ana.injuries),
        (1, vec!["injured".to_string()])
    );
    has(
        &w.post_in(LOG).text(),
        "Storyguide set Ana One's Inspiration to 1 (was 3).",
    );
    w.press_all(SG, &["◂ Back", "◂ Back"]).await;
    has(&w.panel(SG).text(), "Belongs to");
}

#[tokio::test]
async fn initiative_goes_in_order() {
    let w = World::in_session().await;
    w.add("Guard Boss", None);
    w.command(SG, THREAD, "sg").await;
    w.press(SG, "Initiative").await;
    w.pick(SG, "NPCs from the roster", &["Guard"]).await;
    w.press(SG, "Add NPC").await;
    w.fill(SG, &[("name", "Drone"), ("pool", "5")]).await;
    // Everyone from a sheet rolls 4 dice. The Drone is last to roll and does best.
    w.dice(&[8, 2, 2, 2, 2, 2, 2, 2, 8, 8, 2, 2, 9, 9, 9, 2, 2]);
    w.press(SG, "Roll").await;
    let post = w.post();
    has(
        &post.text(),
        "**3** · Drone\n**2** · Guard\n**1** · Ana\n**0** · Bea",
    );
    assert!(post.file.is_some());
    has(&w.panel(SG).text(), "Initiative rolled.");
}

/// Panels opened before something changed use what's true now.
#[tokio::test]
async fn open_panels_notice_changes() {
    let w = World::in_session().await;
    w.command(ANA, THREAD, "character").await;
    w.press(ANA, "Injuries").await;
    w.command(SG, THREAD, "sg").await;
    w.press(SG, "Initiative").await;
    let session = w.app.store().active_session(THREAD).unwrap().unwrap().id;
    {
        let store = w.app.store();
        store.set_animate(GAME, false).unwrap();
        store.set_sg_log(GAME, None).unwrap();
        store.end_session(session).unwrap();
    }
    let logged = w.discord.last(|p| p.channel == LOG).map(|p| p.id);
    w.press(SG, "Roll").await;
    assert!(w.post().file.is_none());
    // Taken Out only adds Momentum while the session is still going.
    w.pick(ANA, "Take a Condition", &["Taken Out"]).await;
    assert_eq!(w.app.store().session(session).unwrap().unwrap().momentum, 2);
    assert_eq!(w.discord.last(|p| p.channel == LOG).map(|p| p.id), logged);
}

#[tokio::test]
async fn sg_buttons_explain_an_ended_session() {
    for (page, button, form) in [
        ("Momentum", "Add", Some(("amount", "1"))),
        ("Momentum", "Set", Some(("value", "3"))),
        ("Momentum", "Reset", None),
        ("Momentum", "Undo Last", None),
        ("Session", "New Scene", Some(("title", ""))),
        ("Session", "Reset", None),
        ("Session", "End", None),
    ] {
        let w = World::in_session().await;
        w.command(SG, THREAD, "sg").await;
        w.press(SG, page).await;
        let session = w.app.store().active_session(THREAD).unwrap().unwrap().id;
        w.app.store().end_session(session).unwrap();
        w.press(SG, button).await;
        if let Some(typed) = form {
            w.fill(SG, &[typed]).await;
        }
        has(&w.private(SG).text(), "session has ended");
    }
}

#[tokio::test]
async fn closed_and_deleted_messages() {
    let w = World::in_session().await;
    w.command(ANA, THREAD, "roll").await;
    let panel = w.panel(ANA);
    w.press(ANA, "Cancel").await;
    has(&w.private(ANA).text(), "Roll cancelled.");
    w.click(ANA, &panel, panel.button("Adjust"), None).await;
    has(&w.private(ANA).text(), "This panel has closed.");
    // Someone deleted the tracker, so the next change posts another.
    let old = w.discord.last(|p| p.pinned).map(|p| p.id);
    w.dice(&[3]);
    w.roll(ANA, 1, &[]).await;
    let tracker = w.discord.last(|p| p.pinned).unwrap();
    if let Some(old) = old {
        w.discord.delete(old);
    }
    w.discord.delete(tracker.id);
    w.dice(&[3]);
    w.roll(ANA, 1, &[]).await;
    assert!(w.discord.last(|p| p.pinned).unwrap().id > tracker.id);
}

#[tokio::test]
async fn settings_and_a_second_campaign() {
    let w = World::new().await;
    w.command(SG, GAME, "sg").await;
    w.press_all(SG, &["Settings", "Vote Timer"]).await;
    w.fill(SG, &[("hours", "200")]).await;
    has(&w.private(SG).text(), "Use 1 to 168 hours.");
    w.press(SG, "Vote Timer").await;
    w.fill(SG, &[("hours", "12")]).await;
    has(&w.panel(SG).text(), "after 12 hours");
    w.discord.close_channel(NEW_CHANNEL);
    w.pick_id(SG, "SG log channel (optional)", NEW_CHANNEL)
        .await;
    has(&w.private(SG).text(), "can't post in that channel");
    assert_eq!(
        w.app.store().game(GAME).unwrap().unwrap().sg_log_channel_id,
        Some(LOG)
    );

    w.command(SG, NEW_CHANNEL, "sg").await;
    w.press_all(SG, &["Set Up Game", "Players"]).await;
    has(&w.panel(SG).text(), "No characters yet."); // the other campaign's stay there
}

/// The whole bot, from logging in to answering a command.
#[tokio::test]
async fn it_connects_and_answers() {
    let w = World::new().await;
    let address = testkit::gateway(&w.discord).await;
    let app = w.app.clone();
    let bot = tokio::spawn(async move { bot::run(app, "test", None, Some(address)).await });
    let answered = async {
        while w.discord.last(|p| p.owner == Some(ANA)).is_none() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), answered)
        .await
        .expect("an answer");
    has(
        &w.private(ANA).text(),
        "**Storypath Roller** has four commands",
    );
    assert_eq!(w.discord.commands(), ["roll", "character", "sg", "help"]);
    bot.abort();
}
