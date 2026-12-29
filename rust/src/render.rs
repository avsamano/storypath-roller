//! How rolls and trackers look in Discord.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::db::Vote;
use crate::dice::{Chain, Outcome, RollResult, format_chains};
use crate::message::{BLURPLE, Embed, GOLD, GREEN, RED, title};

/// Everything saved about a roll besides who made it. The Python version reads and writes the same fields.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Payload {
    pub result: RollResult,
    /// How the vote on its Momentum dice went: pending, passed, or rejected.
    #[serde(default)]
    pub momentum_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opposed: Option<Opposed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<i64>,
    /// Momentum this roll's failure added to the pool.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub consolation: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consolation_log_id: Option<i64>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub consolation_undone: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reroll_of: Option<Rerolled>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reroll_edge: Option<String>,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}

fn is_false(b: &bool) -> bool {
    !b
}

/// The other side of an opposed roll.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Opposed {
    pub name: String,
    pub pool: i64,
    pub successes: i64,
    pub dice: Vec<Chain>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub enhancement: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub enhancement_notes: Vec<String>,
}

impl Opposed {
    /// The Difficulty it sets: its successes, plus its Enhancement when it rolled one.
    pub fn difficulty(&self) -> i64 {
        (self.successes
            + if self.successes > 0 {
                self.enhancement
            } else {
                0
            })
        .max(1)
    }

    fn enhancement_text(&self) -> String {
        match (self.enhancement, self.enhancement_notes.join(", ")) {
            (0, _) => String::new(),
            (n, notes) if notes.is_empty() => format!(", Enhancement {n}"),
            (n, notes) => format!(", Enhancement {n} ({notes})"),
        }
    }
}

/// The dice from before a reroll.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rerolled {
    pub base: Vec<Chain>,
    #[serde(default)]
    pub momentum_dice: Vec<Chain>,
}

impl Payload {
    pub fn new(result: RollResult) -> Self {
        Self {
            result,
            momentum_status: None,
            opposed: None,
            request_id: None,
            consolation: 0,
            consolation_log_id: None,
            consolation_undone: false,
            reroll_of: None,
            reroll_edge: None,
            other: Map::new(),
        }
    }

    pub fn is(&self, status: &str) -> bool {
        self.momentum_status.as_deref() == Some(status)
    }

    /// The result as it stands. Momentum dice only count once their vote passes.
    pub fn outcome(&self) -> Outcome {
        self.result.outcome(self.is("passed"))
    }

    pub fn consolation_stands(&self) -> bool {
        self.consolation != 0 && !self.consolation_undone
    }

    /// Whether its message needs the SG button: hidden results, or Consolation the SG may undo.
    pub fn sg_view_needed(&self) -> bool {
        self.result.spec.difficulty_hidden || self.opposed.is_some() || self.consolation_stands()
    }

    /// Remove its Consolation. Returns how much Momentum to take back out of the pool.
    pub fn take_back_consolation(&mut self) -> i64 {
        let paid = if self.consolation_undone {
            0
        } else {
            self.consolation
        };
        (
            self.consolation,
            self.consolation_log_id,
            self.consolation_undone,
        ) = (0, None, false);
        paid
    }
}

fn successes(n: i64) -> String {
    format!("{n} success{}", if n == 1 { "" } else { "es" })
}

fn plus_each(complications: &[i64]) -> String {
    complications
        .iter()
        .map(|c| format!("+{c}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The result in a word or two: the degree of success, Failure, or Botch. With a hidden Difficulty, the count.
pub fn heading(out: &Outcome, hidden: bool) -> String {
    match out.degree {
        _ if hidden => successes(out.total),
        Some(degree) => format!("{degree} success"),
        None if out.botch => "Botch".into(),
        None => "Failure".into(),
    }
}

fn math_line(out: &Outcome, hidden: bool) -> String {
    let mut text = successes(out.dice_successes);
    if out.enhancement_applied != 0 {
        text += &format!(" + {} Enhancement = {}", out.enhancement_applied, out.total);
    }
    if !hidden {
        text += &format!(" vs Difficulty {}", out.difficulty);
        if out.botch {
            text += ", with a 1";
        }
    }
    text
}

/// What else the result means, one item each. `hint` adds what extra successes can buy.
fn extras(out: &Outcome, hidden: bool, hint: bool) -> Vec<String> {
    if hidden {
        return vec!["The Difficulty is hidden. The SG has the result.".into()];
    }
    let mut items = Vec::new();
    if !out.succeeded {
        return items;
    }
    if out.leftover != 0 {
        let word = if out.leftover == 1 {
            "success"
        } else {
            "successes"
        };
        // The three basic Stunts (p. 72).
        let ideas = if hint {
            ", like on a Stunt to complicate, enhance, or defend"
        } else {
            ""
        };
        items.push(format!("{} extra {word} to spend{ideas}", out.leftover));
    }
    if !out.complications.is_empty() {
        let word = if out.complications.len() == 1 {
            "Complication"
        } else {
            "Complications"
        };
        let each = plus_each(&out.complications);
        items.push(if out.complications_bought {
            format!("{word} {each} bought off")
        } else {
            format!("Not enough left to buy off {word} {each}")
        });
    }
    items
}

/// A big heading, the math under it, then a short list.
fn result_block(out: &Outcome, hidden: bool, more: Vec<String>) -> String {
    let mut lines = vec![format!("## {}", heading(out, hidden))];
    // A hidden count with nothing added says it all.
    if !hidden || out.enhancement_applied != 0 {
        lines.push(math_line(out, hidden));
    }
    lines.extend(
        extras(out, hidden, true)
            .into_iter()
            .chain(more)
            .map(|item| format!("• {item}")),
    );
    lines.join("\n")
}

/// The result on one line, result first, for history lists and the game's log.
pub fn outcome_line(out: &Outcome, hidden: bool) -> String {
    let mut parts = vec![format!(
        "{}: {}",
        heading(out, hidden),
        math_line(out, hidden)
    )];
    parts.extend(extras(out, hidden, false));
    parts.join(". ")
}

/// A roll's post: one plain line, and the card.
pub fn roll_message(
    actor: &str,
    payload: &Payload,
    practice: bool,
    momentum: Option<&str>,
) -> (String, Embed) {
    let spec = &payload.result.spec;
    let hidden = spec.difficulty_hidden;
    let tag = if practice { "[practice] " } else { "" };
    let (label, pool) = (&spec.label, spec.pool);
    let mut card = Embed {
        title: format!("🎲 {actor} · {label} · {pool} dice"),
        ..Embed::default()
    };
    let (plain, block);
    if payload.is("pending") {
        let (without, with) = (payload.result.outcome(false), payload.result.outcome(true));
        plain = format!(
            "{tag}{actor}: {} without Momentum, {} with {} Momentum, pending a vote. {label}, {pool} dice",
            heading(&without, hidden),
            heading(&with, hidden),
            spec.momentum
        );
        let line = |out: &Outcome| {
            let more: String = extras(out, hidden, false)
                .iter()
                .map(|x| format!(" · {x}"))
                .collect();
            math_line(out, hidden) + &more
        };
        block = [
            "## Waiting on a Momentum vote".into(),
            format!("Without Momentum: **{}**", heading(&without, hidden)),
            line(&without),
            format!(
                "With {} Momentum: **{}**",
                spec.momentum,
                heading(&with, hidden)
            ),
            line(&with),
        ]
        .join("\n");
        card.color = GOLD;
    } else {
        let out = payload.outcome();
        let mut more = Vec::new();
        if payload.is("passed") {
            more.push(format!("Includes {} Momentum dice", spec.momentum));
        } else if payload.is("rejected") {
            more.push("Momentum rejected, so its dice don't count".into());
        }
        if payload.consolation_stands() {
            more.push(format!("+{} Momentum to the pool", payload.consolation));
        }
        let mut summary = heading(&out, hidden);
        if !hidden {
            summary += &format!(" ({} vs Difficulty {})", out.total, out.difficulty);
        }
        let mut line = format!("{tag}{actor}: {summary}, {label}, {pool} dice");
        if payload.is("passed") {
            line += &format!(" + {} Momentum", spec.momentum);
        }
        if hidden {
            line += ". The SG has the result.";
        }
        plain = line;
        block = result_block(&out, hidden, more);
        card.color = match (hidden, out.succeeded) {
            (true, _) => BLURPLE,
            (_, true) => GREEN,
            (_, false) => RED,
        };
    }
    if !spec.note.is_empty() {
        card.description = format!("*{}*\n", spec.note);
    }
    card.description += &block;
    if let Some(old) = &payload.reroll_of {
        let edge = payload
            .reroll_edge
            .as_deref()
            .filter(|e| !e.is_empty())
            .unwrap_or("an Edge");
        card.fields.push((
            format!("Rerolled with {edge}"),
            format!("~~{}~~", format_chains(&old.base)),
        ));
    }
    card.fields
        .push(("Dice".into(), format_chains(&payload.result.base)));
    if let (true, Some(status)) = (spec.momentum != 0, payload.momentum_status.as_deref()) {
        let mut dice = format_chains(&payload.result.momentum_dice);
        let word = match status {
            "pending" => "pending vote",
            "passed" => "approved",
            _ => {
                dice = format!("~~{dice}~~");
                "rejected"
            }
        };
        card.fields
            .push((format!("Momentum dice ({}, {word})", spec.momentum), dice));
    }
    let details = details(payload);
    if !details.is_empty() {
        card.fields.push(("Bonuses".into(), details.join("\n")));
    }
    let footer: Vec<&str> = momentum
        .into_iter()
        .chain(practice.then_some("practice"))
        .collect();
    card.footer = footer.join(" · ");
    (plain, card)
}

fn details(payload: &Payload) -> Vec<String> {
    let spec = &payload.result.spec;
    let with_notes = |text: String, notes: &[String]| {
        if notes.is_empty() {
            text
        } else {
            format!("{text} ({})", notes.join(", "))
        }
    };
    let mut details = Vec::new();
    if spec.enhancement != 0 {
        details.push(with_notes(
            format!("Enhancement {}", spec.enhancement),
            &spec.enhancement_notes,
        ));
    }
    if !spec.complications.is_empty() {
        let text = format!("Complications {}", plus_each(&spec.complications));
        details.push(with_notes(text, &spec.complication_notes));
    }
    if spec.again != 10 {
        details.push(format!("{}-again", spec.again));
    }
    if spec.target != 8 {
        details.push(format!("target number {}", spec.target));
    }
    if let Some(o) = &payload.opposed {
        let extra = o.enhancement_text();
        details.push(format!(
            "opposed by {}: {} successes from {} dice{extra}",
            o.name, o.successes, o.pool
        ));
    }
    details
}

/// The full outcome on one line, for the game's log when the Difficulty is hidden.
pub fn sg_outcome_line(actor: &str, payload: &Payload) -> String {
    if payload.is("pending") {
        let line = |with| outcome_line(&payload.result.outcome(with), false);
        return format!(
            "{actor}: {} without Momentum. {} with Momentum.",
            line(false),
            line(true)
        );
    }
    format!("{actor}: {}", outcome_line(&payload.outcome(), false))
}

/// The SG's private view of a roll, laid out like the roll card, with nothing hidden.
pub fn sg_details(payload: &Payload) -> String {
    let mut more = Vec::new();
    if let Some(o) = &payload.opposed {
        more.push(format!(
            "Opposed by {}: {} dice, {} {}{}",
            o.name,
            o.pool,
            successes(o.successes),
            format_chains(&o.dice),
            o.enhancement_text()
        ));
    }
    if payload.consolation_undone && payload.consolation != 0 {
        more.push("Consolation undone".into());
    } else if payload.consolation != 0 {
        more.push(format!(
            "+{} Momentum to the pool as Consolation",
            payload.consolation
        ));
    }
    if !payload.is("pending") {
        return result_block(&payload.outcome(), false, more);
    }
    let (without, with) = (payload.result.outcome(false), payload.result.outcome(true));
    let mut lines = vec![
        "## Waiting on a Momentum vote".into(),
        format!("Without Momentum: **{}**", heading(&without, false)),
        math_line(&without, false),
        format!("With Momentum: **{}**", heading(&with, false)),
        math_line(&with, false),
    ];
    lines.extend(more.iter().map(|m| format!("• {m}")));
    lines.join("\n")
}

fn people(ids: impl Iterator<Item = i64>) -> String {
    ids.map(|id| format!("<@{id}>"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// An open Momentum vote's post: what it's for, who's approved, who's left, and when silence counts as yes.
pub fn vote_text(vote: &Vote) -> String {
    let mut lines = vec![
        format!("## Spend {} Momentum?", vote.amount),
        format!("{}, asked by <@{}>", vote.reason, vote.requester_id),
    ];
    // In the order the players were asked. Every ballot is from one of them.
    let approved = vote
        .voters
        .iter()
        .copied()
        .filter(|v| vote.ballots.get(&v.to_string()) == Some(&true));
    let approved = people(approved);
    if !approved.is_empty() {
        lines.push(format!("• Approved: {approved}"));
    }
    let waiting = people(vote.missing().into_iter());
    if !waiting.is_empty() {
        lines.push(format!("• Waiting on: {waiting}"));
        lines.push(format!(
            "• Silence counts as yes <t:{}:R>",
            vote.deadline as i64
        ));
    }
    lines.join("\n")
}

/// The same post once the vote is over.
pub fn settled_vote_text(vote: &Vote, passed: bool, note: &str) -> String {
    let head = if passed {
        format!("## Spent {} Momentum", vote.amount)
    } else {
        "## Momentum spend rejected".into()
    };
    let mut lines = vec![
        head,
        format!("{}, asked by <@{}>", vote.reason, vote.requester_id),
    ];
    if !passed {
        lines.push(format!("• {} Momentum went back in the pool", vote.amount));
    }
    if let Some(first) = note.chars().next() {
        lines.push(format!(
            "• {}{}",
            title(&first.to_string()),
            &note[first.len_utf8()..]
        ));
    }
    lines.join("\n")
}
