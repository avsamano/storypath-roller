//! People pressing everything, in no particular order. Whatever they do, every click gets one answer, every message
//! fits Discord's limits, and nothing breaks. The stand-in for Discord checks the first two after every click.

use std::collections::HashMap;

use storypath_roller::sheet;
use testkit::{
    ANA, BEA, GAME, NEW_CHANNEL, OTHER_THREAD, Post, SG, STRANGER, THREAD, World, sheet_for,
};

/// A small repeatable random source, so a failure can be played again.
struct Luck(u64);

impl Luck {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())]
    }
}

const TYPED: [&str; 14] = [
    "",
    "0",
    "1",
    "2",
    "3",
    "5",
    "12",
    "99",
    "-4",
    "+2",
    "2026-12-31",
    "Keen Sense",
    "é\"\\: [x",
    "```**<@11>",
];

/// What to call a button when counting: its words, without the parts that change.
fn name(part: &serde_json::Value) -> String {
    let words = part["label"]
        .as_str()
        .or(part["placeholder"].as_str())
        .unwrap_or("?");
    let kept = words
        .trim_start_matches("✓ ")
        .chars()
        .filter(|c| !c.is_ascii_digit());
    kept.take(24).collect()
}

async fn play(seed: u64, clicks: usize) -> HashMap<String, usize> {
    let mut luck = Luck(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let w = World::new().await;
    w.add("Guard Boss", None);
    w.add_sheet(
        &sheet_for("Nova Lee").replace("tier: Talent", "tier: Nova"),
        Some(ANA),
    );
    w.app.store().set_animate(GAME, false).unwrap(); // drawing is tested on its own, and it's slow
    if seed.is_multiple_of(2) {
        w.start("canon", Some(6));
    }
    let people = [SG, SG, SG, ANA, ANA, BEA, STRANGER];
    let mut pressed: HashMap<String, usize> = HashMap::new();
    let mut path = Vec::new();
    for n in 0..clicks {
        let user = luck.pick(&people);
        if let Some(form) = w.discord.form(user).filter(|_| luck.below(8) > 0) {
            if form["components"][0]["component"]["type"] == 19 {
                let names = ["Ana One", "Zed Four", "Bea Two"];
                let sheet = sheet_for(luck.pick(&names));
                let files = [
                    sheet.as_bytes(),
                    b"nope: [",
                    b"character: {name: Al, tier: Talent}",
                    sheet.as_bytes(),
                ];
                path.push(format!("{user} uploads"));
                w.upload(user, luck.pick(&files)).await;
            } else {
                let mut typed = Vec::new();
                for part in form["components"].as_array().unwrap() {
                    if let (Some(id), true) =
                        (part["component"]["custom_id"].as_str(), luck.below(3) > 0)
                    {
                        typed.push((id, luck.pick(&TYPED)));
                    }
                }
                path.push(format!("{user} types {typed:?}"));
                w.fill(user, &typed).await;
            }
        } else {
            // Mostly what's newest, and now and then something old.
            let posts = w
                .discord
                .in_reach(user, if luck.below(6) == 0 { 40 } else { 4 });
            if posts.is_empty() || luck.below(12) == 0 {
                let channel = luck.pick(&[THREAD, THREAD, THREAD, OTHER_THREAD, GAME, NEW_CHANNEL]);
                let command = if user == SG {
                    "sg"
                } else {
                    luck.pick(&["roll", "character"])
                };
                path.push(format!("{user} runs /{command}"));
                w.command(user, channel, command).await;
                continue;
            }
            let on = |post: &'_ Post| {
                post.rows
                    .iter()
                    .flatten()
                    .filter(|p| p["disabled"] != true)
                    .cloned()
                    .collect::<Vec<_>>()
            };
            let mut parts: Vec<(&Post, _)> = posts
                .iter()
                .flat_map(|p| on(p).into_iter().map(move |part| (p, part)))
                .collect();
            // Favor what's been pressed least, so everything gets a turn.
            if luck.below(4) > 0 {
                parts.sort_by_key(|(_, part)| pressed.get(&name(part)).copied().unwrap_or(0));
                parts.truncate(3);
            }
            let (post, part) = &parts[luck.below(parts.len())];
            let values = match part["type"].as_u64().unwrap() {
                2 => None,
                3 => {
                    let options = part["options"].as_array().unwrap();
                    let most = part["max_values"].as_u64().unwrap_or(1) as usize;
                    let least = part["min_values"].as_u64().unwrap_or(1) as usize;
                    let count = least + luck.below(most.min(options.len()) + 1 - least);
                    let start = luck.below(options.len());
                    let chosen = options.iter().cycle().skip(start).take(count);
                    Some(chosen.map(|o| o["value"].clone()).collect())
                }
                5 => Some(serde_json::json!([luck
                    .pick(&[ANA, BEA, STRANGER])
                    .to_string()])),
                _ => Some(serde_json::json!([luck
                    .pick(&[GAME, NEW_CHANNEL, 300])
                    .to_string()])),
            };
            *pressed.entry(name(part)).or_default() += 1;
            path.push(format!("{user} presses {}", name(part)));
            w.click(user, post, part, values).await;
        }
        let said = w
            .discord
            .private(user, |_| true)
            .map_or(String::new(), |p| p.text());
        assert!(
            !said.contains("Something went wrong"),
            "seed {seed} broke it. The last clicks:\n{}",
            path[path.len().saturating_sub(15)..].join("\n")
        );
        let store = w.app.store();
        for thread in [THREAD, OTHER_THREAD] {
            if let Some(session) = store.active_session(thread).unwrap() {
                assert!(
                    (0..=99).contains(&session.momentum),
                    "Momentum is {}",
                    session.momentum
                );
            }
        }
        if n % 50 > 0 {
            continue;
        }
        for c in store.characters(GAME, None).unwrap() {
            assert!(
                sheet::parse(&c.sheet_yaml).is_ok(),
                "{}'s sheet no longer loads",
                c.name
            );
        }
    }
    pressed
}

#[tokio::test]
async fn any_clicks_in_any_order() {
    let clicks = std::env::var("CLICKS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(800);
    let first = std::env::var("SEED")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(1);
    let mut all: HashMap<String, usize> = HashMap::new();
    for seed in first..first + 6 {
        for (name, n) in play(seed, clicks).await {
            *all.entry(name).or_default() += n;
        }
    }
    let mut counts: Vec<_> = all.iter().map(|(name, n)| (*n, name.as_str())).collect();
    counts.sort_unstable();
    println!("{counts:?}");
    // If clicking stops reaching most of the bot, this test isn't checking much.
    for name in [
        "Roll",
        "Send",
        "Approve Momentum",
        "Reject Momentum",
        "Start vote",
        "Add Bonus",
        "Reroll",
        "SG",
        "Undo (SG)",
        "Undo Consolation",
        "End Session",
        "Confirm Reset",
        "Upload Sheet",
        "Confirm Replace",
        "Save Roll Setup",
        "Use a Gift",
        "Take a Condition",
        "Going Away",
        "Archive thread",
        "Cast",
        "One-off NPC",
        "Add to Roll",
    ] {
        assert!(all.contains_key(name), "nobody pressed {name}");
    }
}
