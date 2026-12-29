//! Storypath dice rules from the Trinity Continuum Core Rulebook.
//!
//! Page references are to the printed core book.

use serde::{Deserialize, Serialize};

/// A die that keeps exploding is capped so a broken random source can't loop forever.
pub const MAX_CHAIN: usize = 50;
pub const MAX_POOL: i64 = 60;

pub const DEGREES: [&str; 5] = ["Basic", "Competent", "Well Done", "Amazing", "Sublime"]; // p. 72

/// The lowest face that counts as a success for each tier (p. 70).
pub fn target_for(tier: &str) -> Option<i64> {
    match tier {
        "mundane" | "talent" | "psion" => Some(8),
        "proxy" | "nova" | "aberrant" => Some(7),
        _ => None,
    }
}

/// One die and any rerolls it set off.
pub type Chain = Vec<i64>;

/// Where die faces come from. Real rolls use [`System`]; tests can supply preset faces.
pub trait Faces {
    /// The next face, from 1 to 10.
    fn d10(&mut self) -> i64;
}

/// Faces from the operating system's secure random source.
pub struct System;

impl Faces for System {
    fn d10(&mut self) -> i64 {
        loop {
            let mut byte = [0u8];
            getrandom::fill(&mut byte).expect("the system's random source isn't available");
            // 250 is the largest multiple of 10 in a byte. Skipping the rest keeps every face equally likely.
            if byte[0] < 250 {
                return i64::from(byte[0] % 10) + 1;
            }
        }
    }
}

/// Roll `size` d10s. Each chain is the first face, then any rerolls from N-again (p. 70).
pub fn roll_pool(size: i64, again: i64, faces: &mut (impl Faces + ?Sized)) -> Vec<Chain> {
    (0..size.clamp(0, MAX_POOL))
        .map(|_| {
            let mut last = faces.d10();
            let mut chain = vec![last];
            while last >= again && chain.len() < MAX_CHAIN {
                last = faces.d10();
                chain.push(last);
            }
            chain
        })
        .collect()
}

pub fn count_successes(chains: &[Chain], target: i64) -> i64 {
    chains
        .iter()
        .flatten()
        .filter(|&&face| face >= target)
        .count() as i64
}

pub fn has_one(chains: &[Chain]) -> bool {
    chains.iter().any(|chain| chain.first() == Some(&1))
}

pub fn degree_label(leftover: i64) -> &'static str {
    DEGREES[leftover.clamp(0, DEGREES.len() as i64 - 1) as usize]
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Outcome {
    pub dice_successes: i64,
    pub enhancement_applied: i64,
    pub total: i64,
    pub difficulty: i64,
    pub complications: Vec<i64>,
    pub succeeded: bool,
    pub botch: bool,
    /// After Difficulty, and after Complications when all are bought off.
    pub leftover: i64,
    pub complications_bought: bool,
    /// None on a failure.
    pub degree: Option<&'static str>,
}

impl Outcome {
    pub fn failed(&self) -> bool {
        !self.succeeded
    }
}

/// Apply Enhancement, Difficulty, and Complications to a dice result (pp. 69-73).
pub fn resolve(
    dice_successes: i64,
    any_one: bool,
    enhancement: i64,
    difficulty: i64,
    complications: &[i64],
) -> Outcome {
    let complications: Vec<i64> = complications.iter().copied().filter(|&c| c > 0).collect();
    // Enhancement only counts when the dice rolled at least one success (p. 71).
    let enhancement_applied = if dice_successes > 0 { enhancement } else { 0 };
    let total = dice_successes + enhancement_applied;
    let difficulty = difficulty.max(0);
    let succeeded = difficulty == 0 || (total >= difficulty && total > 0);
    let need: i64 = complications.iter().sum();
    let over = total - difficulty;
    let bought = succeeded && over >= need;
    let leftover = match (succeeded, bought) {
        (false, _) => 0,
        (true, true) => over - need,
        (true, false) => over,
    };
    Outcome {
        dice_successes,
        enhancement_applied,
        total,
        difficulty,
        succeeded,
        botch: dice_successes == 0 && any_one && !succeeded, // p. 73
        leftover,
        complications_bought: bought || complications.is_empty(),
        degree: succeeded.then(|| degree_label(leftover)),
        complications,
    }
}

/// Everything needed to roll and describe one Storypath roll. Saved in the database as JSON, with the
/// same field names as the Python version, so both can read each other's rolls.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RollSpec {
    /// "Presence + Persuasion"
    pub label: String,
    /// Dice from traits plus extra dice.
    pub pool: i64,
    pub target: i64,
    pub again: i64,
    pub enhancement: i64,
    pub enhancement_notes: Vec<String>,
    pub difficulty: i64,
    pub difficulty_hidden: bool,
    pub complications: Vec<i64>,
    pub complication_notes: Vec<String>,
    pub momentum: i64,
    pub note: String,
    /// The Skill or Path key rolled, so bonuses added later can be checked.
    pub skill: String,
}

impl Default for RollSpec {
    fn default() -> Self {
        Self {
            label: String::new(),
            pool: 0,
            target: 8,
            again: 10,
            enhancement: 0,
            enhancement_notes: Vec::new(),
            difficulty: 1,
            difficulty_hidden: false,
            complications: Vec::new(),
            complication_notes: Vec::new(),
            momentum: 0,
            note: String::new(),
            skill: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RollResult {
    pub spec: RollSpec,
    pub base: Vec<Chain>,
    #[serde(default)]
    pub momentum_dice: Vec<Chain>,
}

impl RollResult {
    pub fn outcome(&self, with_momentum: bool) -> Outcome {
        let mut chains = self.base.clone();
        if with_momentum {
            chains.extend(self.momentum_dice.iter().cloned());
        }
        let spec = &self.spec;
        resolve(
            count_successes(&chains, spec.target),
            has_one(&chains),
            spec.enhancement,
            spec.difficulty,
            &spec.complications,
        )
    }

    /// Spend Momentum after the roll (p. 73).
    pub fn add_momentum_dice(&mut self, amount: i64, faces: &mut (impl Faces + ?Sized)) {
        self.spec.momentum = amount;
        self.momentum_dice = roll_pool(amount, self.spec.again, faces);
    }
}

pub fn perform(spec: RollSpec, faces: &mut (impl Faces + ?Sized)) -> RollResult {
    let base = roll_pool(spec.pool, spec.again, faces);
    let momentum_dice = roll_pool(spec.momentum, spec.again, faces);
    RollResult {
        spec,
        base,
        momentum_dice,
    }
}

pub fn format_chains(chains: &[Chain]) -> String {
    if chains.is_empty() {
        return "(no dice)".into();
    }
    let one = |chain: &Chain| {
        let faces: Vec<String> = chain.iter().map(i64::to_string).collect();
        format!("[{}]", faces.join("→"))
    };
    chains.iter().map(one).collect::<Vec<_>>().join(" ")
}
