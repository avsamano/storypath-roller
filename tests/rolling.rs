//! Rolls, votes, Consolation, and the buttons on roll posts, played through the way people click them.

use testkit::{ANA, BEA, GAME, LOG, NEW_CHANNEL, SG, STRANGER, THREAD, World};

fn has(text: &str, words: &str) {
    assert!(text.contains(words), "{words:?} isn't in:\n{text}");
}

fn lacks(text: &str, words: &str) {
    assert!(!text.contains(words), "{words:?} is in:\n{text}");
}

fn bonuses(post: &testkit::Post) -> String {
    let fields = post.cards[0]["fields"].as_array().unwrap();
    let found = fields
        .iter()
        .find(|f| f["name"] == "Bonuses")
        .expect("bonuses");
    found["value"].as_str().unwrap().into()
}

#[tokio::test]
async fn failures_and_botches_pay_consolation() {
    let w = World::in_session().await;
    assert_eq!(w.momentum(), 2);
    w.dice(&[3, 5]);
    w.roll(ANA, 2, &[]).await;
    has(&w.post().text(), "+1 Momentum to the pool");
    assert_eq!(w.momentum(), 3);
    w.dice(&[1, 5]);
    w.roll(ANA, 2, &[]).await;
    assert!(w.post().text().contains("## Botch"));
    has(&w.post().text(), "+2 Momentum to the pool");
    assert_eq!(w.momentum(), 5);
}

#[tokio::test]
async fn a_sheet_roll_uses_its_traits() {
    let w = World::in_session().await;
    w.command(ANA, THREAD, "roll").await;
    has(&w.panel(ANA).text(), "Pick an Attribute");
    assert_eq!(w.panel(ANA).button("Save Roll Setup")["disabled"], true);
    w.press(ANA, "Roll").await;
    has(
        &w.private(ANA).text(),
        "Pick an Attribute and a Skill first",
    );

    w.pick(ANA, "Saved roll setups", &["Talk a price down"])
        .await;
    has(
        &w.panel(ANA).text(),
        "**Manipulation + Persuasion**: 6 dice",
    );
    // A Specialty helps other Skills, not its own (p. 45).
    w.press(ANA, "Bonuses").await;
    let own = w.panel(ANA).choices("Bonuses that apply");
    assert!(!own.iter().any(|b| b.contains("Bargaining")));
    w.press(ANA, "◂ Back").await;
    w.pick(ANA, "Skill or Path", &["Culture"]).await;
    w.press(ANA, "Bonuses").await;
    let other = w.panel(ANA).choices("Bonuses that apply");
    assert_eq!(other.len(), own.len() + 1);
    let named =
        |list: &[String], what: &str| list.iter().find(|b| b.contains(what)).unwrap().clone();
    w.pick(
        ANA,
        "Bonuses that apply",
        &[&named(&other, "Bargaining"), &named(&other, "Skilled Liar")],
    )
    .await;
    w.press(ANA, "Enh +").await;
    has(&w.panel(ANA).text(), "Enhancement +4");
    w.press_all(ANA, &["◂ Back", "Adjust", "Diff +", "10-again"])
        .await;
    has(&w.panel(ANA).text(), "Difficulty 2");
    w.press(ANA, "◂ Back").await;
    w.pick(ANA, "Skill or Path", &["Path: The Fixer"]).await;
    has(&w.panel(ANA).text(), "Manipulation + The Fixer**: 4 dice");
    w.dice(&[9, 2, 2, 8, 2]); // 9-again, so the 9 rolls another
    w.press(ANA, "Roll").await;
    has(&w.private(ANA).text(), "Rolled. Run /roll again");
    let post = w.post();
    has(&post.text(), "Manipulation + The Fixer");
    has(&bonuses(&post), "Skilled Liar");
    assert_eq!(post.file.unwrap().0, "roll.gif");
}

#[tokio::test]
async fn a_facet_costs_inspiration() {
    let w = World::in_session().await;
    w.command(ANA, THREAD, "roll").await;
    w.press_all(ANA, &["Adjust", "Dice +", "◂ Back", "Bonuses"])
        .await;
    w.pick(ANA, "Spend Inspiration on a Facet", &["Intuitive"])
        .await;
    has(
        &w.panel(ANA).text(),
        "includes Intuitive Facet, costs 1 Inspiration",
    );
    w.dice(&[9]);
    w.press(ANA, "Roll").await;
    assert_eq!(
        (
            w.resources("Ana One").inspiration,
            w.character("Ana One").inspiration
        ),
        (2, 2)
    );
}

#[tokio::test]
async fn practice_changes_stay_in_the_thread() {
    let w = World::new().await;
    w.start("practice", None);
    w.command(ANA, THREAD, "character").await;
    w.press_all(ANA, &["Inspiration", "Spend"]).await;
    w.fill(ANA, &[("reason", "Dramatic Editing")]).await;
    assert_eq!(
        (
            w.resources("Ana One").inspiration,
            w.character("Ana One").inspiration
        ),
        (2, 3)
    );
    w.dice(&[9]);
    w.roll(ANA, 1, &[]).await;
    has(&w.post().text(), "[practice]");
}

#[tokio::test]
async fn rolls_without_a_session_leave_momentum_alone() {
    let w = World::new().await;
    w.command(ANA, THREAD, "roll").await;
    has(&w.panel(ANA).text(), "No session here");
    w.press(ANA, "Adjust").await;
    assert_eq!(w.panel(ANA).button("Mom +")["disabled"], true);
    w.press(ANA, "Dice +").await;
    w.dice(&[1]);
    w.press(ANA, "Roll").await;
    has(&w.post().text(), "## Botch");
    lacks(&w.post().text(), "Momentum to the pool");
}

#[tokio::test]
async fn a_spend_is_at_most_half_the_pool() {
    let w = World::new().await;
    w.start("canon", Some(5));
    w.command(ANA, THREAD, "roll").await;
    w.press_all(ANA, &["Adjust", "Dice +", "Mom +", "Mom +", "Mom +"])
        .await;
    has(&w.panel(ANA).text(), "+ 2 Momentum dice");
}

#[tokio::test]
async fn a_momentum_vote_passes() {
    let w = World::in_session().await;
    w.dice(&[3, 8]); // fails without the Momentum die
    w.roll(ANA, 1, &["Mom +"]).await;
    assert_eq!(w.momentum(), 1); // taken out while the vote is open
    has(&w.post().text(), "pending a vote");
    w.press_on(ANA, &w.post(), "Approve").await;
    has(&w.private(ANA).text(), "you already count as a yes");
    w.press_on(STRANGER, &w.post(), "Approve").await;
    has(&w.private(STRANGER).text(), "Only players in this session");
    let vote = w.post();
    w.press_on(BEA, &vote, "Approve").await;
    let post = w.post();
    lacks(&post.text(), "pending");
    has(&post.text(), "Basic success");
    assert_eq!(w.momentum(), 1); // spent, and it worked, so no Consolation
    // An old copy of the button explains itself.
    w.click(BEA, &vote, vote.button("Approve"), None).await;
    has(&w.private(BEA).text(), "already closed");
}

#[tokio::test]
async fn a_rejected_vote_refunds_and_pays_consolation() {
    let w = World::in_session().await;
    w.dice(&[3, 8]);
    w.roll(ANA, 1, &["Mom +"]).await;
    w.press_on(BEA, &w.post(), "Reject").await;
    // 2 at the start, minus 1, plus 1 back, plus 1 Consolation
    assert_eq!(w.momentum(), 3);
    let post = w.post();
    has(&post.text(), "## Failure");
    assert_eq!(post.file.unwrap().0, "roll.png"); // a still picture with that die dimmed
}

#[tokio::test]
async fn the_sg_settles_a_vote() {
    let w = World::in_session().await;
    w.dice(&[3, 8]);
    w.roll(ANA, 1, &["Mom +"]).await;
    w.press_on(SG, &w.post(), "Approve").await;
    lacks(&w.post().text(), "pending");
    assert_eq!(w.momentum(), 1);
}

#[tokio::test]
async fn a_player_alone_needs_no_vote() {
    let w = World::new().await;
    let bea = w.character("Bea Two").id;
    w.app.store().set_status(bea, "away", None).unwrap();
    w.start("canon", Some(4));
    w.dice(&[8, 8]);
    w.roll(ANA, 1, &["Mom +"]).await;
    lacks(&w.post().text(), "pending");
    assert_eq!(w.momentum(), 3);
}

#[tokio::test]
async fn momentum_can_be_added_after_a_roll() {
    let w = World::in_session().await;
    w.dice(&[3]);
    w.roll(ANA, 1, &[]).await;
    assert_eq!(w.momentum(), 3); // 1 Consolation
    let before = w.post();
    w.press_on(BEA, &before, "Spend Momentum").await;
    has(&w.private(BEA).text(), "Only the player who rolled");
    w.press_on(ANA, &before, "Spend Momentum").await;
    w.dice(&[9]);
    w.pick(ANA, "Amount", &["1 Momentum"]).await;
    has(&w.post().text(), "pending a vote");
    w.press_on(BEA, &w.post(), "Approve").await;
    has(&w.post().text(), "Basic success");
    assert_eq!(w.momentum(), 1); // the spend, and the Consolation came back out
}

#[tokio::test]
async fn a_reroll_happens_once() {
    let w = World::in_session().await;
    w.dice(&[9, 3]);
    w.roll(ANA, 2, &[]).await;
    let first = w.post();
    w.press_on(BEA, &first, "Reroll").await;
    has(&w.private(BEA).text(), "Only the character's player");
    w.press_on(ANA, &first, "Reroll").await;
    w.dice(&[9, 9]);
    w.fill(ANA, &[("edge", "Lucky")]).await;
    let second = w.post();
    assert_eq!(first.id, second.id); // the same post, with new dice
    has(&second.text(), "Lucky");
    w.click(ANA, &first, first.button("Reroll"), None).await;
    has(&w.private(ANA).text(), "already rerolled");
}

#[tokio::test]
async fn the_sg_can_undo_consolation() {
    let w = World::in_session().await;
    w.dice(&[3, 5]);
    w.roll(ANA, 2, &[]).await;
    w.press_on(ANA, &w.post(), "SG").await;
    has(&w.private(ANA).text(), "This button is for the SG");
    w.press_on(SG, &w.post(), "SG").await;
    let details = w.private(SG);
    has(&details.text(), "+1 Momentum to the pool as Consolation");
    w.press(SG, "Undo Consolation").await;
    has(
        &w.private(SG).text(),
        "Consolation undone. Momentum is now 2.",
    );
    assert_eq!(w.momentum(), 2);
    assert!(!w.post().labels().contains(&"SG"));
    w.click(SG, &details, details.button("Undo Consolation"), None)
        .await;
    has(&w.private(SG).text(), "already undone");
    assert_eq!(w.momentum(), 2);
}

/// Send a request with a Difficulty of 2 nobody else sees, and roll it for Ana.
async fn hidden_roll(w: &World, dice: &[i64]) {
    w.command(SG, THREAD, "sg").await;
    w.press_all(SG, &["Rolls", "Request a Roll"]).await;
    w.pick(SG, "Attribute", &["Stamina"]).await;
    w.pick(SG, "Skill or Path", &["Medicine"]).await; // 3 dice
    w.press_all(SG, &["Options", "Diff +", "Hidden", "Send"])
        .await;
    let request = w.post();
    has(&request.text(), "Difficulty hidden");
    w.press_on(ANA, &request, "Roll for Ana").await;
    has(&w.panel(ANA).text(), "Difficulty set by the SG");
    w.dice(dice);
    w.press(ANA, "Roll").await;
}

#[tokio::test]
async fn a_hidden_difficulty_stays_hidden() {
    let w = World::in_session().await;
    hidden_roll(&w, &[9, 3, 3]).await;
    let post = w.post();
    has(&post.text(), "The SG has the result");
    lacks(&post.text(), "Failure");
    assert!(post.rows.iter().all(|row| row.len() <= 3));
    w.press_on(SG, &post, "SG").await;
    has(&w.private(SG).text(), "Difficulty 2");
    has(&w.private(SG).text(), "Failure");
    // A bonus changes the result, and only the SG sees how.
    w.press_on(ANA, &w.post(), "Add Bonus").await;
    assert_eq!(w.panel(ANA).button("Add to Roll")["disabled"], true);
    w.pick(ANA, "Bonuses from the sheet", &["Skilled Liar"])
        .await;
    w.press(ANA, "Add to Roll").await;
    has(&w.private(ANA).text(), "The SG has the new result.");
    lacks(&w.post().text(), "Basic success");
    w.press_on(SG, &w.post(), "SG").await;
    has(&w.private(SG).text(), "success");
}

#[tokio::test]
async fn the_sg_button_works_with_nothing_to_undo() {
    let w = World::in_session().await;
    hidden_roll(&w, &[9, 9, 9]).await;
    let before = w.discord.posts().len();
    w.press_on(SG, &w.post(), "SG").await;
    has(&w.private(SG).text(), "Ana");
    assert!(w.private(SG).rows.is_empty());
    assert_eq!(w.discord.posts().len(), before + 1); // nothing but the answer
}

#[tokio::test]
async fn a_request_works_once_and_only_for_its_player() {
    let w = World::in_session().await;
    w.add("Guard Boss", None);
    w.command(SG, THREAD, "sg").await;
    w.press_all(SG, &["Rolls", "Request a Roll"]).await;
    w.pick(SG, "Attribute", &["Manipulation"]).await;
    w.pick(SG, "Skill or Path", &["Role Path"]).await;
    w.press_all(SG, &["Options", "Opposed"]).await;
    w.pick(SG, "NPC from the roster", &["Guard"]).await;
    w.pick(SG, "Their Attribute", &["Cunning"]).await;
    w.pick(SG, "Their Skill or Path", &["Enigmas"]).await;
    w.press(SG, "Use this NPC").await;
    assert_eq!(w.panel(SG).button("Diff +")["disabled"], true); // their successes set it
    w.press_all(SG, &["Comp +", "Note"]).await;
    w.fill(SG, &[("note", "Past the guard")]).await;
    w.press(SG, "Send").await;
    let request = w.post();
    for words in [
        "Manipulation + The Fixer",
        "Opposed by Guard",
        "Complication +1",
        "*Past the guard*",
        "<@11> <@12>",
    ] {
        has(&request.text(), words);
    }
    assert_eq!(request.notifies, ["users"]);
    w.press_on(BEA, &request, "Roll for Ana").await;
    has(&w.private(BEA).text(), "for Ana's player");
    w.press_on(ANA, &request, "Roll for Ana").await;
    w.press(ANA, "Roll").await;
    has(&w.post().text(), "Guard");
    w.press_on(ANA, &request, "Roll for Ana").await;
    has(&w.private(ANA).text(), "already used");
}

#[tokio::test]
async fn secret_rolls_reach_only_the_sg() {
    let w = World::in_session().await;
    w.command(SG, THREAD, "roll").await;
    w.press_all(SG, &["Secret", "One-off NPC"]).await;
    let before = w
        .discord
        .posts()
        .iter()
        .filter(|p| p.owner.is_none() && p.channel != LOG)
        .count();
    w.dice(&[9]);
    w.fill(SG, &[("name", "Guard"), ("pool", "1")]).await;
    has(&w.private(SG).text(), "🔒 Guard");
    assert_eq!(
        w.discord
            .posts()
            .iter()
            .filter(|p| p.owner.is_none() && p.channel != LOG)
            .count(),
        before
    );
    has(&w.post_in(LOG).text(), "Secret roll");
    // Players don't get the choice.
    w.command(ANA, THREAD, "roll").await;
    w.press(ANA, "Adjust").await;
    assert!(!w.panel(ANA).labels().contains(&"Secret"));
}

#[tokio::test]
async fn a_bonus_after_a_roll_can_turn_it_around() {
    let w = World::in_session().await;
    w.dice(&[9, 3]);
    w.roll(ANA, 2, &["Diff +"]).await; // 1 success against 2
    assert_eq!(w.momentum(), 3);
    w.press_on(SG, &w.post(), "Add Bonus").await;
    w.press(SG, "Other Bonus").await;
    w.fill(SG, &[("name", "Keen Sense (Sight)"), ("amount", "2")])
        .await;
    has(
        &w.private(SG).text(),
        "Added Keen Sense (Sight) +2. Now: Ana:",
    );
    assert_eq!(w.momentum(), 2); // the Consolation came back out
    let post = w.post();
    has(
        &bonuses(&post),
        "Keen Sense (Sight) +2 added after the roll",
    );
    has(&post.text(), "1 extra success to spend");
    has(
        &w.post_in(LOG).text(),
        "Storyguide added Keen Sense (Sight) +2 to Ana's roll after it was rolled.",
    );
}

#[tokio::test]
async fn a_bonus_needs_a_success_to_count() {
    let w = World::in_session().await;
    w.dice(&[3, 5]);
    w.roll(ANA, 2, &[]).await;
    w.press_on(ANA, &w.post(), "Add Bonus").await;
    w.press(ANA, "Other Bonus").await;
    w.fill(ANA, &[("name", "Gear"), ("amount", "1")]).await;
    has(&w.post().text(), "## Failure");
    assert_eq!(w.momentum(), 3); // Consolation stays
}

#[tokio::test]
async fn a_bonus_for_the_other_side_can_flip_the_result() {
    let w = World::in_session().await;
    w.command(SG, THREAD, "sg").await;
    w.press_all(SG, &["Rolls", "Request a Roll"]).await;
    w.pick(SG, "Attribute", &["Might"]).await;
    w.pick(SG, "Skill or Path", &["Medicine"]).await; // 2 dice
    w.press_all(SG, &["Options", "Opposed", "One-off NPC"])
        .await;
    w.fill(SG, &[("name", "Bouncer"), ("pool", "2")]).await;
    w.press(SG, "Send").await;
    w.press_on(ANA, &w.post(), "Roll for Ana").await;
    w.dice(&[8, 4, 9, 9]); // the Bouncer gets 1 success, and Ana gets 2
    w.press(ANA, "Roll").await;
    has(&w.post().text(), "success");
    assert_eq!(w.momentum(), 2);
    w.press_on(SG, &w.post(), "Add Bonus").await;
    w.press(SG, "Add to Bouncer").await;
    w.fill(SG, &[("name", "Home turf"), ("amount", "2")]).await;
    has(&w.post().text(), "## Failure");
    has(&bonuses(&w.post()), "Enhancement 2 (Home turf +2)");
    assert_eq!(w.momentum(), 3);
}

#[tokio::test]
async fn a_bonus_during_a_vote_changes_both_results() {
    let w = World::in_session().await;
    w.dice(&[9, 3]); // 1 success against 2, and the Momentum die misses
    w.roll(ANA, 1, &["Diff +", "Mom +"]).await;
    has(&w.post().text(), "Failure");
    w.press_on(ANA, &w.post(), "Add Bonus").await;
    w.press(ANA, "Other Bonus").await;
    w.fill(ANA, &[("name", "Gear"), ("amount", "1")]).await;
    has(&w.post().text(), "pending a vote");
    lacks(&w.post().text(), "Failure");
}

#[tokio::test]
async fn bad_numbers_are_explained() {
    let w = World::in_session().await;
    w.dice(&[9]);
    w.roll(ANA, 1, &[]).await;
    w.press_on(ANA, &w.post(), "Add Bonus").await;
    for (amount, words) in [
        ("lots", "should be a number"),
        ("0", "from 1 to 10"),
        ("11", "from 1 to 10"),
    ] {
        w.press(ANA, "Other Bonus").await;
        w.fill(ANA, &[("name", "Gear"), ("amount", amount)]).await;
        has(&w.private(ANA).text(), words);
    }
    w.command(SG, THREAD, "roll").await;
    for (pool, words) in [("0", "from 1 to 40"), ("x", "from 1 to 40")] {
        w.press(SG, "One-off NPC").await;
        w.fill(SG, &[("name", "Guard"), ("pool", pool)]).await;
        has(&w.private(SG).text(), words);
    }
}

#[tokio::test]
async fn an_updated_roll_keeps_the_picture() {
    let w = World::new().await;
    let sheet =
        testkit::sheet_for("Ana One").replace("image: \"\"", "image: https://example.com/ana.png");
    w.add_sheet(&sheet, Some(ANA));
    w.start("canon", None);
    w.dice(&[3, 5]);
    w.roll(ANA, 2, &[]).await; // a failure changes its own post to show Consolation
    let post = w.post();
    assert!(post.changes > 1);
    assert_eq!(
        post.cards[0]["thumbnail"]["url"],
        "https://example.com/ana.png"
    );
}

#[tokio::test]
async fn animation_and_the_log_can_be_turned_off() {
    let w = World::in_session().await;
    w.command(SG, THREAD, "sg").await;
    w.press_all(SG, &["Settings", "Dice Animation", "Log Channel Off"])
        .await;
    let logged = w
        .discord
        .posts()
        .iter()
        .filter(|p| p.channel == LOG)
        .count();
    w.dice(&[9]);
    w.roll(ANA, 1, &[]).await;
    assert!(w.post().file.is_none());
    assert_eq!(
        w.discord
            .posts()
            .iter()
            .filter(|p| p.channel == LOG)
            .count(),
        logged
    );
    // The history still has it, and can show one character at a time.
    w.command(ANA, THREAD, "character").await;
    w.press(ANA, "Injuries").await;
    w.pick(ANA, "Take a Condition", &["Injured"]).await;
    w.press(SG, "History").await;
    has(&w.panel(SG).text(), "Ana One");
    w.pick(SG, "Filter by character", &["Bea"]).await;
    lacks(&w.panel(SG).text(), "Ana One");
}

#[tokio::test]
async fn commands_need_a_game_and_a_character() {
    let w = World::new().await;
    w.command(STRANGER, GAME, "roll").await;
    has(&w.private(STRANGER).text(), "character");
    w.command(ANA, NEW_CHANNEL, "roll").await;
    has(&w.private(ANA).text(), "/sg");
    w.command(ANA, GAME, "sg").await;
    has(&w.private(ANA).text(), "SG");
    assert!(w.private(ANA).rows.is_empty());
}
