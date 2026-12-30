//! Animated dice for roll posts.
//!
//! The dice are already rolled. This only draws them: flat d10s that tumble and land on their real faces.
//! Successes glow, 1s turn red, a die that explodes bursts and its bonus die drops in beside it, and Momentum
//! dice are amber.

use std::collections::{BTreeMap, HashMap};
use std::f64::consts::PI;

use crate::canvas::{Align, Canvas, Color, Point};
use crate::dice::Chain;

const SCALE: usize = 2; // draw at double size, then shrink, for smooth edges
const SS: f64 = SCALE as f64;
const DIE: f64 = 76.0; // die height in pixels
const GAP: f64 = 16.0;
const PAD: f64 = 32.0; // room for a burst or glow on a die at the edge
const CAPTION: f64 = 40.0;
const STEP: f64 = DIE + GAP;
/// Most dice on a row, so the picture stays narrow enough to show large on a phone.
pub const PER_ROW: usize = 5;
const GLIDE: i64 = 10; // frames a die takes to move to its new spot, about 0.7 seconds
const LINGER: f64 = 0.35; // how strongly an exploded die's burst stays behind it once the animation is done
pub const FRAME: u16 = 7; // hundredths of a second
// Discord loops GIFs, so the result stays up for ten minutes before the dice roll again. Some viewers cut a
// single long frame short, so the pause is many one-second frames instead.
const HOLD_FRAME: u16 = 100;
const HOLD_FRAMES: usize = 600;
const LABEL_WIDTH: f64 = 190.0; // the name column in an initiative picture
const GROUP_GAP: f64 = 22.0; // extra space between one person's rows and the next, with a faint line in it

const BG: Color = [16, 24, 44];
const GRID: Color = [24, 36, 62];
const TEAL: Color = [22, 128, 140];
const TEAL_DARK: Color = [12, 84, 96];
const TEAL_GLOW: Color = [90, 225, 235];
const AMBER_FACE: Color = [176, 112, 24];
const AMBER_DARK: Color = [118, 72, 14];
const AMBER_GLOW: Color = [255, 200, 90];
const DIM: Color = [52, 66, 92];
const DIM_DARK: Color = [36, 46, 68];
const RED: Color = [226, 72, 72];
const WHITE: Color = [240, 246, 250];
const MUTED: Color = [150, 164, 186];
const HATCH_GRAY: Color = [92, 110, 142]; // crosshatching on a rejected Momentum die that failed
const NUMBER_GOLD: Color = [240, 205, 135]; // the number on a rejected Momentum success
const REJECTED: f64 = 0.25; // how much of its color a rejected Momentum die keeps
const BURST: Color = [255, 170, 40];
const BURST_CORE: Color = [255, 226, 120];

const OUTLINE: [Point; 6] = [
    (0.0, -1.0),
    (0.92, -0.18),
    (0.78, 0.38),
    (0.0, 0.98),
    (-0.78, 0.38),
    (-0.92, -0.18),
];
const FACE: [Point; 4] = [(0.0, -1.0), (0.56, 0.02), (0.0, 0.62), (-0.56, 0.02)];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Animate {
    #[default]
    All,
    /// Only Momentum dice tumble, for Momentum spent after the roll.
    Momentum,
    /// A still picture.
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub data: Vec<u8>,
    pub name: String,
}

/// One person in an initiative picture.
#[derive(Clone, Debug)]
pub struct Entrant {
    pub name: String,
    pub dice: Vec<Chain>,
    pub target: i64,
}

/// What to draw.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    /// Dice as rolled. Every die after the first in a chain is a bonus die from an explosion.
    base: Vec<Chain>,
    momentum: Vec<Chain>,
    target: i64,
    /// The vote on the Momentum dice failed, so they're shown but don't count.
    pub rejected: bool,
    pub animate: Animate,
    people: Vec<Person>,
    /// Whose each base chain is, when there are people.
    groups: Vec<usize>,
}

#[derive(Clone, Debug)]
struct Person {
    name: String,
    target: i64,
    ticks: usize,
    pool: usize,
}

impl Scene {
    pub fn roll(base: &[Chain], momentum: &[Chain], target: i64) -> Self {
        let rolled = |chains: &[Chain]| chains.iter().filter(|c| !c.is_empty()).cloned().collect();
        Self {
            base: rolled(base),
            momentum: rolled(momentum),
            target,
            ..Self::default()
        }
    }

    /// Everyone's initiative in one picture: a row each, then the rows glide into tick order.
    pub fn initiative(entrants: &[Entrant]) -> Self {
        let mut scene = Self {
            target: 8,
            ..Self::default()
        };
        for (group, entrant) in entrants.iter().enumerate() {
            for chain in entrant.dice.iter().filter(|c| !c.is_empty()) {
                scene.base.push(chain.clone());
                scene.groups.push(group);
            }
            scene.people.push(Person {
                name: entrant.name.clone(),
                target: entrant.target,
                ticks: entrant
                    .dice
                    .iter()
                    .flatten()
                    .filter(|&&v| v >= entrant.target)
                    .count(),
                pool: entrant.dice.len(),
            });
        }
        scene
    }

    fn group(&self, chain: usize) -> usize {
        self.groups.get(chain).copied().unwrap_or(0)
    }
}

/// Where the tumbling comes from: how dice spin, and the faces that flash by before they land. The real result
/// never depends on it.
pub trait Tumble: Clone {
    /// Turns while tumbling, from 2.5 to 4 either way.
    fn spin(&mut self) -> f64;
    fn face(&mut self) -> i64;
}

/// Quick numbers that only decide how the tumbling looks.
#[derive(Clone, Copy, Debug)]
pub struct Spinner(pub u64);

impl Spinner {
    pub fn random() -> Self {
        let mut seed = [0u8; 8];
        // A fixed tumble is fine if the system has no randomness to give.
        let _ = getrandom::fill(&mut seed);
        Self(u64::from_le_bytes(seed))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

impl Tumble for Spinner {
    fn spin(&mut self) -> f64 {
        let n = self.next();
        let turns = 2.5 + 1.5 * (n >> 11) as f64 / (1u64 << 53) as f64;
        if n & 1 == 0 { turns } else { -turns }
    }

    fn face(&mut self) -> i64 {
        (self.next() % 10) as i64 + 1
    }
}

const NEVER: i64 = -100;

#[derive(Clone, Debug)]
struct Die {
    value: i64,
    momentum: bool,
    /// Came from an explosion.
    bonus: bool,
    /// Set off a bonus die.
    explodes: bool,
    start: i64,
    settle: i64,
    spin: f64,
    /// When this die's explosion bursts.
    burst: i64,
    /// When the dice beside a bonus die move apart to make room for it.
    room: i64,
    /// Which rolled die this belongs to.
    chain: (bool, usize),
    /// The row it sits on, worked out once from the final dice so it never changes.
    row: usize,
    /// Whose roll this is.
    group: usize,
}

/// The row for each die, given each chain's final size, in order.
///
/// Chains stay together on a row. It uses as few rows as it can, then spreads the dice across them as evenly as
/// it can, so 8 dice make rows of 4 and 4, not 5 and 3. Only a chain longer than a row splits.
fn rows_for(sizes: &[usize], cap: usize) -> Vec<usize> {
    if sizes.iter().any(|&size| size > cap) {
        let (mut rows, mut row, mut used) = (Vec::new(), 0, 0);
        for &size in sizes {
            if used > 0 && used + size.min(cap) > cap {
                (row, used) = (row + 1, 0);
            }
            for _ in 0..size {
                if used >= cap {
                    (row, used) = (row + 1, 0);
                }
                rows.push(row);
                used += 1;
            }
        }
        return rows;
    }
    // Fewest rows: fill each row in turn.
    let (mut count, mut used) = (1, 0);
    for &size in sizes {
        if used + size > cap {
            (count, used) = (count + 1, 0);
        }
        used += size;
    }
    // Most even: with the row count fixed, the smallest sum of squared row lengths is the most even split.
    let n = sizes.len();
    let mut total = vec![0; n + 1];
    for (i, size) in sizes.iter().enumerate() {
        total[i + 1] = total[i] + size;
    }
    let mut best = vec![vec![usize::MAX; n + 1]; count + 1];
    let mut cut = vec![vec![0; n + 1]; count + 1];
    best[0][0] = 0;
    for r in 1..=count {
        for i in 1..=n {
            for j in (0..i).rev() {
                let length = total[i] - total[j];
                if length > cap {
                    break;
                }
                let value = best[r - 1][j].saturating_add(length * length);
                if value < best[r][i] {
                    (best[r][i], cut[r][i]) = (value, j);
                }
            }
        }
    }
    let mut chain_row = vec![0; n];
    let mut end = n;
    for r in (1..=count).rev() {
        let start = cut[r][end];
        chain_row[start..end].fill(r - 1);
        end = start;
    }
    chain_row
        .iter()
        .zip(sizes)
        .flat_map(|(&row, &size)| std::iter::repeat_n(row, size))
        .collect()
}

/// Order dice so each one moves into a spot that's already clear.
///
/// A die can go once no die still waiting to move sits where it's headed. Among those, the lowest and then
/// rightmost goes first, since bonus dice push the others right and down. Each die moves only once.
fn clear_path_order(mut waiting: Vec<usize>, start: &[Point], end: &[Point]) -> Vec<usize> {
    let near = DIE * 0.9;
    let mut order = Vec::new();
    while !waiting.is_empty() {
        let clear = |&i: &usize| {
            let (x, y) = end[i];
            waiting.iter().all(|&j| {
                j == i || (x - start[j].0).abs() >= near || (y - start[j].1).abs() >= near
            })
        };
        let mut ready: Vec<usize> = waiting.iter().copied().filter(clear).collect();
        if ready.is_empty() {
            ready.clone_from(&waiting);
        }
        // The first of any that tie.
        let pick = ready
            .into_iter()
            .reduce(|a, b| {
                if (end[b].1, end[b].0) > (end[a].1, end[a].0) {
                    b
                } else {
                    a
                }
            })
            .expect("something is waiting");
        waiting.retain(|&i| i != pick);
        order.push(pick);
    }
    order
}

fn ease(p: f64) -> f64 {
    1.0 - (1.0 - p.clamp(0.0, 1.0)).powi(3)
}

fn mix(a: Color, b: Color, t: f64) -> Color {
    [0, 1, 2].map(|i| (f64::from(a[i]) + (f64::from(b[i]) - f64::from(a[i])) * t) as u8)
}

fn shape(points: &[Point], (cx, cy): Point, r: f64, angle: f64) -> Vec<Point> {
    let (sin, cos) = angle.sin_cos();
    points
        .iter()
        .map(|&(x, y)| (cx + (x * cos - y * sin) * r, cy + (x * sin + y * cos) * r))
        .collect()
}

fn draw_burst(
    img: &mut Canvas,
    (cx, cy): Point,
    r: f64,
    points: usize,
    inner: f64,
    angle: f64,
    fade: f64,
) {
    let tip = |k: usize| {
        let reach = if k.is_multiple_of(2) { r } else { r * inner };
        let a = angle + k as f64 * PI / points as f64;
        (cx + a.cos() * reach, cy + a.sin() * reach)
    };
    let star: Vec<Point> = (0..points * 2).map(tip).collect();
    img.polygon(&star, mix(BG, BURST, fade));
    let core: Vec<Point> = star
        .iter()
        .map(|&(x, y)| (cx + (x - cx) * 0.55, cy + (y - cy) * 0.55))
        .collect();
    img.polygon(&core, mix(BG, BURST_CORE, fade));
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Rolling,
    Success,
    One,
    Fail,
}

struct Face {
    value: i64,
    momentum: bool,
    look: Look,
    angle: f64,
    glow: f64,
    rejected: bool,
}

/// Momentum dice always have an amber edge. A rejected one keeps the colors of its result, but it's crosshatched
/// instead of filled in, and dimmed.
fn draw_die(img: &mut Canvas, at: Point, r: f64, die: &Face) {
    let lit = matches!(die.look, Look::Rolling | Look::Success);
    let (body, front, number) = match (lit, die.momentum) {
        (true, true) => (AMBER_DARK, AMBER_FACE, WHITE),
        (true, false) => (TEAL_DARK, TEAL, WHITE),
        (false, _) => (
            DIM_DARK,
            DIM,
            if die.look == Look::One { RED } else { MUTED },
        ),
    };
    let mut edge = match (die.momentum, die.look) {
        (true, _) if lit => AMBER_GLOW,
        (true, _) => AMBER_FACE,
        (false, Look::Success) => TEAL_GLOW,
        (false, Look::Rolling) => WHITE,
        (false, Look::One) => RED,
        (false, Look::Fail) => MUTED,
    };
    let mut number = number;
    let mut border = None;
    let outline = shape(&OUTLINE, at, r, die.angle);
    let face = shape(&FACE, at, r, die.angle);
    if die.rejected {
        let dim = |color, strength: f64| mix(BG, color, strength * REJECTED);
        border = Some((3 * SCALE as i64, dim(body, 0.5)));
        img.polygon(&outline, dim(body, 0.4));
        img.polygon(&face, dim(front, 0.35));
        img.hatch(
            &outline,
            dim(if lit { AMBER_FACE } else { HATCH_GRAY }, 0.72),
            9 * SCALE,
            3,
        );
        edge = dim(edge, 1.0);
        number = dim(if lit { NUMBER_GOLD } else { number }, 0.85);
    } else {
        if die.glow > 0.0 {
            let halo = shape(&OUTLINE, at, r * (1.0 + 0.16 * die.glow), die.angle);
            img.polygon(
                &halo,
                mix(
                    BG,
                    if die.momentum { AMBER_GLOW } else { TEAL_GLOW },
                    0.45 * die.glow,
                ),
            );
        }
        img.polygon(&outline, body);
        img.polygon(&face, front);
    }
    let width = 2 * SCALE as i64;
    let closed = |points: &[Point]| [points, &points[..1]].concat();
    img.path(&closed(&outline), width, edge);
    for (a, b) in [
        (face[1], outline[1]),
        (face[3], outline[5]),
        (face[2], outline[3]),
    ] {
        img.line(a, b, width, edge);
    }
    img.path(&closed(&face), width, edge);
    let size = (r * 0.68) as u32;
    img.text(
        &die.value.to_string(),
        (at.0, at.1 - r * 0.12),
        size,
        Align::Middle,
        number,
        border,
    );
}

/// Work out when each die starts and lands.
///
/// Every die lands first, then all the first explosions burst together, then all the second ones, and so on.
/// Each wave runs in three steps that never overlap: the dice burst while nothing moves, then the dice slide
/// apart to open gaps, then the bonus dice drop into the gaps one after another.
fn plan(scene: &Scene, rows: &[usize], tumble: &mut impl Tumble) -> Vec<Die> {
    let stagger = if scene.base.len() <= 8 {
        2
    } else {
        (16 / scene.base.len() as i64).max(1)
    };
    let mut dice: Vec<Die> = Vec::new();
    let mut add = |chains: &[Chain], first_settle: i64, momentum: bool, still: bool| -> i64 {
        // Where each chain's dice are in the list.
        let mut at = Vec::new();
        for (c, chain) in chains.iter().enumerate() {
            at.push(dice.len());
            for (k, &value) in chain.iter().enumerate() {
                dice.push(Die {
                    value,
                    momentum,
                    bonus: k > 0,
                    explodes: k + 1 < chain.len(),
                    start: NEVER,
                    settle: NEVER,
                    spin: tumble.spin(),
                    burst: NEVER,
                    room: NEVER,
                    chain: (momentum, c),
                    row: rows[dice.len()],
                    group: if momentum { 0 } else { scene.group(c) },
                });
            }
        }
        if still {
            return 0;
        }
        for (c, &i) in at.iter().enumerate() {
            (dice[i].start, dice[i].settle) = (0, first_settle + c as i64 * stagger);
        }
        let mut last = at
            .iter()
            .map(|&i| dice[i].settle)
            .max()
            .unwrap_or(first_settle);
        for k in 1..chains.iter().map(Vec::len).max().unwrap_or(0) {
            let wave: Vec<usize> = (0..chains.len())
                .filter(|&c| chains[c].len() > k)
                .map(|c| at[c] + k)
                .collect();
            let burst = last + 6;
            // Every die in a row that gains one moves, since the row recenters.
            let here = |c: usize| (at[c]..at[c] + chains[c].len().min(k)).map(|i| dice[i].row);
            let moving = (0..chains.len())
                .flat_map(here)
                .filter(|row| wave.iter().any(|&i| dice[i].row == *row))
                .count();
            let make_room = burst + 9;
            let spread = moving.max(1) as i64 - 1;
            for (n, &i) in wave.iter().enumerate() {
                dice[i - 1].burst = burst;
                let die = &mut dice[i];
                die.room = make_room - 1; // the gap opens on one frame, and the dice glide to it
                die.start = make_room + GLIDE + spread + 3 + n as i64 * 2;
                die.settle = die.start + 9;
                last = last.max(die.settle);
            }
        }
        last
    };
    let end = add(&scene.base, 8, false, scene.animate != Animate::All);
    let first = if scene.animate == Animate::All {
        end + 4
    } else {
        8
    };
    add(
        &scene.momentum,
        first,
        true,
        scene.animate == Animate::Nothing,
    );
    dice
}

struct Glide {
    die: usize,
    from: Point,
    began: i64,
    /// Changing rows, so it's drawn on top, a little bigger.
    lifted: bool,
}

/// Everything that stays the same from frame to frame.
struct Stage<'a> {
    scene: &'a Scene,
    dice: Vec<Die>,
    rows: BTreeMap<usize, Vec<usize>>,
    width: f64,
    height: f64,
    /// The last frame.
    total: i64,
    /// When initiative rows trade places, and where each row goes.
    sort_at: Option<i64>,
    sorted_rows: HashMap<usize, usize>,
    background: Canvas,
}

impl<'a> Stage<'a> {
    fn new(scene: &'a Scene, tumble: &mut impl Tumble) -> Self {
        let initiative = !scene.people.is_empty();
        // Rows are worked out once, from the final dice. Each person's dice start their own rows.
        let mut sizes: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (c, chain) in scene.base.iter().enumerate() {
            sizes.entry(scene.group(c)).or_default().push(chain.len());
        }
        if !scene.momentum.is_empty() {
            sizes
                .entry(0)
                .or_default()
                .extend(scene.momentum.iter().map(Vec::len));
        }
        let mut die_rows = Vec::new();
        let mut offset = 0;
        for group in sizes.values() {
            let here = rows_for(group, PER_ROW);
            die_rows.extend(here.iter().map(|row| row + offset));
            offset = die_rows.iter().max().map_or(offset, |last| last + 1);
        }
        let dice = plan(scene, &die_rows, tumble);
        let mut rows: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (i, die) in dice.iter().enumerate() {
            rows.entry(die.row).or_default().push(i);
        }
        let slots = rows.values().map(Vec::len).max().unwrap_or(1) as f64;
        let count = rows.len().max(1) as f64;
        let mut width = PAD * 2.0 + slots * DIE + (slots - 1.0) * GAP;
        let mut height = PAD * 2.0 + count * DIE + (count - 1.0) * GAP + CAPTION;
        if initiative {
            width += LABEL_WIDTH;
            height += (scene.people.len() as f64 - 1.0) * GROUP_GAP;
        }
        let last = dice.iter().map(|d| d.settle).max().unwrap_or(0).max(0);
        let still = scene.animate == Animate::Nothing;
        let mut total = if still { 0 } else { last + 7 };
        // Initiative rows glide into tick order once every die has landed. Ties go to the bigger pool (p. 101).
        let (mut sort_at, mut sorted_rows) = (None, HashMap::new());
        if initiative {
            let mut order: Vec<usize> = (0..scene.people.len()).collect();
            order.sort_by_key(|&g| {
                let person = &scene.people[g];
                (
                    std::cmp::Reverse(person.ticks),
                    std::cmp::Reverse(person.pool),
                    g,
                )
            });
            for g in order {
                for (&row, members) in &rows {
                    if dice[members[0]].group == g {
                        sorted_rows.insert(row, sorted_rows.len());
                    }
                }
            }
            if still {
                sort_at = Some(0);
            } else if sorted_rows.iter().any(|(from, to)| from != to) {
                sort_at = Some(last + 8);
                total = last + 8 + GLIDE + 8;
            }
        }
        let (w, h) = (width as usize * SCALE, height as usize * SCALE);
        let mut background = Canvas::new(w, h, BG);
        for x in (0..w).step_by(22 * SCALE) {
            background.polygon(&[(x as f64, 0.0), (x as f64, h as f64)], GRID);
            (0..h).for_each(|y| background.pixels[y * w + x] = GRID);
        }
        for y in (0..h).step_by(22 * SCALE) {
            background.pixels[y * w..(y + 1) * w].fill(GRID);
        }
        Self {
            scene,
            dice,
            rows,
            width,
            height,
            total,
            sort_at,
            sorted_rows,
            background,
        }
    }

    fn aim(&self, die: &Die) -> i64 {
        self.scene
            .people
            .get(die.group)
            .map_or(self.scene.target, |p| p.target)
    }

    /// Where each die belongs on a frame, and which row it's on.
    fn places(&self, f: i64, present: &[f64]) -> (Vec<Point>, Vec<usize>) {
        let mut spots = vec![(0.0, 0.0); self.dice.len()];
        let mut row_of = vec![0; self.dice.len()];
        let sorted = self.sort_at.is_some_and(|at| f >= at);
        let shown = |row: usize| {
            if sorted {
                self.sorted_rows.get(&row).copied().unwrap_or(row)
            } else {
                row
            }
        };
        let mut order: Vec<usize> = self.rows.keys().copied().collect();
        order.sort_by_key(|&row| shown(row));
        // Each person's rows sit a little apart from the next person's.
        let (mut gaps, mut previous) = (0.0, None);
        for row in order {
            let members = &self.rows[&row];
            let group = self.dice[members[0]].group;
            if previous.is_some_and(|p| p != group) {
                gaps += GROUP_GAP;
            }
            previous = Some(group);
            let visible: f64 = members.iter().map(|&i| present[i]).sum();
            let left = if self.scene.people.is_empty() {
                // Every row is centered, so dice spread out from the middle as bonus dice arrive.
                (self.width - (visible * DIE + (visible - 1.0).max(0.0) * GAP)) / 2.0
            } else {
                PAD + LABEL_WIDTH // rows line up after the names
            };
            let y = PAD + DIE / 2.0 + shown(row) as f64 * STEP + gaps;
            let mut x = 0.0;
            for &i in members {
                spots[i] = (left + x + DIE / 2.0 * present[i], y);
                row_of[i] = shown(row);
                x += present[i] * STEP;
            }
        }
        (spots, row_of)
    }

    /// Under each die that exploded and the bonus dice it set off, a bracket joins them as one chain.
    fn draw_brackets(&self, img: &mut Canvas, f: i64, spots: &[Point]) {
        let mut chains: Vec<Vec<usize>> = Vec::new();
        for (i, die) in self.dice.iter().enumerate() {
            match chains.last_mut() {
                Some(chain) if self.dice[chain[0]].chain == die.chain => chain.push(i),
                _ => chains.push(vec![i]),
            }
        }
        for members in chains.iter().filter(|c| c.len() > 1) {
            // The bracket waits until the chain's last bonus die lands, then draws in left to right.
            let done = members
                .iter()
                .map(|&i| self.dice[i].settle)
                .max()
                .unwrap_or(0);
            if f < done && f < self.total {
                continue;
            }
            let grow = if f >= self.total {
                1.0
            } else {
                ease((f - done) as f64 / 5.0)
            };
            // A chain too long for one row gets a piece per row. Where it breaks, the piece ends in an arrow
            // instead of a closed end, and the next row's piece starts with one, like text carrying on.
            let mut pieces: BTreeMap<i64, (f64, f64)> = BTreeMap::new();
            for &i in members {
                let (x, y) = spots[i];
                let piece = pieces.entry(y.round() as i64).or_insert((x, x));
                *piece = (piece.0.min(x), piece.1.max(x));
            }
            let gone = self.scene.rejected && self.dice[members[0]].momentum;
            let color = mix(BG, BURST, 0.75 * if gone { REJECTED } else { 1.0 });
            let count = pieces.len();
            for (n, (y, (low, high))) in pieces.into_iter().enumerate() {
                let (x0, x1) = ((low - DIE * 0.42) * SS, (high + DIE * 0.42) * SS);
                let x1 = x0 + (x1 - x0) * grow.max(0.02);
                let yb = (y as f64 + DIE * 0.56) * SS;
                let (first, last) = (n == 0, n + 1 == count);
                let tick = 6.0 * SS;
                let mut points = vec![(x0, yb), (x1, yb)];
                if first {
                    points.insert(0, (x0, yb - tick));
                }
                if last {
                    points.push((x1, yb - tick));
                }
                img.path(&points, 3 * SCALE as i64, color);
                let head = 7.0 * SS;
                if !last && grow >= 1.0 {
                    img.polygon(
                        &[
                            (x1 + head, yb),
                            (x1 - 2.0, yb - head),
                            (x1 - 2.0, yb + head),
                        ],
                        color,
                    );
                }
                if !first {
                    img.polygon(
                        &[
                            (x0 + head * 1.6, yb),
                            (x0 + 2.0, yb - head),
                            (x0 + 2.0, yb + head),
                        ],
                        color,
                    );
                }
            }
        }
    }

    fn draw_landed(&self, img: &mut Canvas, f: i64, die: &Die, at: Point, lift: f64) {
        let r = DIE * 0.5 * SS;
        let rejected = die.momentum && self.scene.rejected;
        let keep = if rejected { REJECTED } else { 1.0 }; // a rejected die's burst dims with it
        let look = match die.value {
            v if v >= self.aim(die) => Look::Success,
            1 => Look::One,
            _ => Look::Fail,
        };
        let since = (f - die.settle) as f64;
        let mut pop = 1.0 + 0.12 * (1.0 - since / 3.0).max(0.0);
        let glow = if look == Look::Success && !rejected {
            (since / 2.0).min(1.0)
        } else {
            0.0
        };
        let boom = f - die.burst;
        if die.explodes && (0..=6).contains(&boom) {
            let t = boom as f64;
            // The burst flares, then settles to a faint mark that stays, so an exploded die stays marked.
            let settle = if boom < 4 { 0.0 } else { (t - 4.0) / 3.0 };
            let size = 1.0 + 0.9 * (t / 3.0).min(1.0) - 0.55 * settle;
            let fade = 1.0 - (1.0 - LINGER) * settle;
            draw_burst(img, at, r * size, 12, 0.55, t * 0.15, fade * keep);
            pop = 1.0 + 0.18 * (t / 6.0 * PI).sin();
        } else if die.explodes && boom > 6 {
            draw_burst(img, at, r * 1.35, 12, 0.55, 6.0 * 0.15, LINGER * keep);
        }
        let face = Face {
            value: die.value,
            momentum: die.momentum,
            look,
            angle: 0.0,
            glow,
            rejected,
        };
        draw_die(img, at, r * pop * (1.0 + 0.12 * lift), &face);
    }

    fn draw_people(&self, img: &mut Canvas, f: i64, spots: &[Point]) -> (String, Color) {
        let over = f >= self.total;
        let mine = |g: usize| {
            self.dice
                .iter()
                .enumerate()
                .filter(move |(_, d)| d.group == g)
                .map(|(i, _)| i)
        };
        // A faint line between people, hidden while the rows trade places.
        let trading = self
            .sort_at
            .is_some_and(|at| (at..at + GLIDE + 2).contains(&f))
            && !over;
        if !trading {
            let mut spans: Vec<(f64, f64)> = (0..self.scene.people.len())
                .map(|g| {
                    mine(g).fold((1e9, -1e9), |(lo, hi): (f64, f64), i| {
                        (lo.min(spots[i].1), hi.max(spots[i].1))
                    })
                })
                .filter(|(lo, hi)| lo <= hi)
                .collect();
            spans.sort_by(|a, b| a.0.total_cmp(&b.0));
            for pair in spans.windows(2) {
                let y = (pair[0].1 + pair[1].0) / 2.0 * SS;
                img.line(
                    (PAD * SS, y),
                    ((self.width - PAD) * SS, y),
                    2 * SCALE as i64,
                    mix(BG, MUTED, 0.3),
                );
            }
        }
        for (g, person) in self.scene.people.iter().enumerate() {
            let top = mine(g).map(|i| spots[i].1).fold(f64::INFINITY, f64::min);
            if top.is_infinite() {
                continue;
            }
            let row: Vec<f64> = mine(g)
                .map(|i| spots[i].1)
                .filter(|y| (y - top).abs() < STEP / 2.0)
                .collect();
            let y = row.iter().sum::<f64>() / row.len() as f64 * SS;
            let name = if person.name.chars().count() <= 13 {
                person.name.clone()
            } else {
                person.name.chars().take(12).chain(['…']).collect()
            };
            img.text(
                &name,
                ((PAD + 4.0) * SS, y),
                19 * SCALE as u32,
                Align::Left,
                WHITE,
                None,
            );
            let done = mine(g).map(|i| self.dice[i].settle).max().unwrap_or(0);
            let (ticks, color) = if f >= done || over {
                (person.ticks.to_string(), TEAL_GLOW)
            } else {
                ("…".into(), MUTED)
            };
            img.text(
                &ticks,
                ((PAD + LABEL_WIDTH - 22.0) * SS, y),
                30 * SCALE as u32,
                Align::Right,
                color,
                None,
            );
        }
        let sorted = self.sort_at.is_none_or(|at| f >= at);
        (
            if sorted {
                "Initiative order"
            } else {
                "Initiative"
            }
            .into(),
            if over { WHITE } else { MUTED },
        )
    }

    fn caption(&self, f: i64) -> (String, Color) {
        let over = f >= self.total;
        let landed = |d: &&Die| f >= d.settle || over;
        if !over && !self.dice.iter().any(|d| landed(&d)) {
            return ("rolling…".into(), MUTED);
        }
        let hits = |momentum: bool| {
            let counts = |d: &&Die| d.momentum == momentum && landed(d) && d.value >= self.aim(d);
            self.dice.iter().filter(counts).count()
        };
        let regular = hits(false);
        let mut text = format!("{regular} success{}", if regular == 1 { "" } else { "es" });
        if !self.scene.momentum.is_empty() {
            // This stays the same when a vote passes, so passing never needs a new picture.
            text += &if self.scene.rejected {
                ". Momentum rejected".into()
            } else {
                format!(" + {} from Momentum", hits(true))
            };
        }
        (text, if over { WHITE } else { MUTED })
    }

    /// Play the scene, and hand over each frame that's wanted.
    fn play(
        &self,
        tumble: &mut impl Tumble,
        wanted: impl Fn(i64) -> bool,
        mut show: impl FnMut(Canvas),
    ) {
        let r = DIE * 0.5 * SS;
        let count = self.dice.len();
        let mut glides: Vec<Glide> = Vec::new();
        let mut before: Option<(Vec<Point>, Vec<usize>, Vec<Point>)> = None; // drawn spots, rows, and targets
        for f in 0..=self.total {
            let over = f >= self.total;
            let here = |die: &Die| {
                if over || !die.bonus || f > die.room {
                    1.0
                } else {
                    0.0
                }
            };
            let present: Vec<f64> = self.dice.iter().map(here).collect();
            let (mut spots, row_of) = self.places(f, &present);
            let targets = spots.clone();
            // A die whose spot changes glides there from where it was, instead of jumping.
            if let Some((drawn, old_rows, old_targets)) = &before {
                let busy = |i: usize| glides.iter().any(|g| g.die == i);
                let jumped = |i: usize| {
                    (targets[i].0 - old_targets[i].0).abs() > 0.5
                        || (targets[i].1 - old_targets[i].1).abs() > 0.5
                };
                let starting: Vec<usize> = (0..count)
                    .filter(|&i| !busy(i) && (row_of[i] != old_rows[i] || jumped(i)))
                    .collect();
                // Sorted rows move as whole rows, all at once. Otherwise dice go one after another.
                let together = self.sort_at == Some(f);
                for (n, i) in clear_path_order(starting, drawn, &targets)
                    .into_iter()
                    .enumerate()
                {
                    let began = if together { f } else { f + n as i64 };
                    glides.push(Glide {
                        die: i,
                        from: drawn[i],
                        began,
                        lifted: row_of[i] != old_rows[i],
                    });
                }
            }
            glides.retain(|g| !over && f - g.began < GLIDE);
            let progress = |g: &Glide| ((f - g.began) as f64 / GLIDE as f64).clamp(0.0, 1.0);
            for g in &glides {
                let (e, to) = (ease(progress(g)), targets[g.die]);
                spots[g.die] = (
                    g.from.0 + (to.0 - g.from.0) * e,
                    g.from.1 + (to.1 - g.from.1) * e,
                );
            }

            let draw = wanted(f);
            let mut img = if draw {
                self.background.clone()
            } else {
                Canvas::new(0, 0, BG)
            };
            if draw {
                self.draw_brackets(&mut img, f, &spots);
            }
            // Dice moving to a new row are drawn last, a little bigger, as if picked up and set down on top.
            let lifted: Vec<(usize, f64)> = glides
                .iter()
                .filter(|g| g.lifted)
                .map(|g| (g.die, (progress(g) * PI).sin()))
                .collect();
            let resting = (0..count)
                .filter(|i| !lifted.iter().any(|(j, _)| i == j))
                .map(|i| (i, 0.0));
            for (i, lift) in resting.chain(lifted.iter().copied()) {
                let die = &self.dice[i];
                if f < die.start && !over {
                    continue;
                }
                let mut at = (spots[i].0 * SS, spots[i].1 * SS);
                if die.bonus && !over {
                    at.1 -= (1.0 - ease((f - die.start) as f64 / 6.0)) * DIE * 1.2 * SS;
                }
                if f < die.settle && !over {
                    let value = tumble.face(); // taken even when this frame isn't drawn, so every pass matches
                    if draw {
                        let p = (f - die.start) as f64 / (die.settle - die.start).max(1) as f64;
                        let wobble = 1.0 + 0.06 * (p * PI * 5.0).sin();
                        at.1 -= (p * PI * 3.0).sin().abs() * (1.0 - p) * DIE * 0.4 * SS;
                        let angle = die.spin * (1.0 - ease(p)) * PI;
                        let look = Look::Rolling;
                        let face = Face {
                            value,
                            momentum: die.momentum,
                            look,
                            angle,
                            glow: 0.0,
                            rejected: false,
                        };
                        draw_die(&mut img, at, r * wobble, &face);
                    }
                } else if draw {
                    self.draw_landed(&mut img, f, die, at, lift);
                }
            }
            if draw {
                for (die, spot) in self.dice.iter().zip(&spots) {
                    if die.bonus && (f >= die.settle || over) {
                        let fade = if die.momentum && self.scene.rejected {
                            REJECTED
                        } else {
                            1.0
                        };
                        let corner = (spot.0 * SS - r * 0.78, spot.1 * SS - r * 0.78);
                        draw_burst(&mut img, corner, 13.0 * SS, 8, 0.5, 0.0, fade);
                    }
                }
                let (text, color) = if self.scene.people.is_empty() {
                    self.caption(f)
                } else {
                    self.draw_people(&mut img, f, &spots)
                };
                let at = (
                    self.width * SS / 2.0,
                    (self.height - CAPTION / 2.0 - 4.0) * SS,
                );
                img.text(&text, at, 20 * SCALE as u32, Align::Middle, color, None);
                show(img.half());
            }
            before = Some((spots, row_of, targets));
        }
    }
}

/// Draw some of a scene's frames, for checking them. Returns them with how many there are in all.
pub fn frames(
    scene: &Scene,
    mut tumble: impl Tumble,
    wanted: impl Fn(usize) -> bool,
) -> (Vec<Canvas>, usize) {
    let stage = Stage::new(scene, &mut tumble);
    let mut out = Vec::new();
    stage.play(&mut tumble, |f| wanted(f as usize), |frame| out.push(frame));
    (out, stage.total as usize + 1)
}

/// One die showing a 10, for the bot's icon in the docs.
pub fn icon(size: usize) -> Canvas {
    let mut img = Canvas::new(size * SCALE, size * SCALE, BG);
    let middle = (size * SCALE) as f64 / 2.0;
    let die = Face {
        value: 10,
        momentum: false,
        look: Look::Success,
        angle: 0.0,
        glow: 1.0,
        rejected: false,
    };
    draw_die(&mut img, (middle, middle), middle * 0.72, &die);
    img.half()
}

/// Make a GIF that repeats, from frames and how long each one shows, in hundredths of a second.
pub fn to_gif(frames: &[(Canvas, u16)]) -> Vec<u8> {
    let mut palette = Palette::default();
    for i in [0, frames.len() / 2, frames.len() - 1] {
        palette.count(&frames[i].0);
    }
    palette.choose();
    let (w, h) = (frames[0].0.width as u16, frames[0].0.height as u16);
    let mut data = Vec::new();
    let mut file =
        gif::Encoder::new(&mut data, w, h, &palette.bytes()).expect("writing to memory works");
    file.set_repeat(gif::Repeat::Infinite)
        .expect("writing to memory works");
    let mut last: Vec<u8> = Vec::new();
    for (frame, delay) in frames {
        let now = palette.apply(frame);
        file.write_frame(&changed(&last, &now, w, h, *delay))
            .expect("writing to memory works");
        last = now;
    }
    drop(file);
    data
}

/// Draw a scene as a file: a GIF that plays and then rests on the result, or a PNG when nothing moves.
pub fn render(scene: &Scene) -> Picture {
    render_with(scene, Spinner::random())
}

pub fn render_with(scene: &Scene, mut tumble: impl Tumble) -> Picture {
    let stage = Stage::new(scene, &mut tumble);
    if scene.animate == Animate::Nothing {
        let mut data = Vec::new();
        stage.play(&mut tumble, |_| true, |frame| data = to_png(&frame));
        return Picture {
            data,
            name: "roll.png".into(),
        };
    }
    // One palette for every frame, built from a few spread across the animation, so colors don't flicker. The
    // scene plays twice, once for those and once to write the file, so long ones never sit in memory whole.
    let end = stage.total;
    let picks = [0, end / 4, end / 3, end / 2, 2 * end / 3, 3 * end / 4, end];
    let mut palette = Palette::default();
    stage.play(
        &mut tumble.clone(),
        |f| picks.contains(&f),
        |frame| palette.count(&frame),
    );
    palette.choose();

    let (w, h) = (stage.width as u16, stage.height as u16);
    let mut data = Vec::new();
    let mut file =
        gif::Encoder::new(&mut data, w, h, &palette.bytes()).expect("writing to memory works");
    file.set_repeat(gif::Repeat::Infinite)
        .expect("writing to memory works");
    let mut last: Vec<u8> = Vec::new();
    let mut f = 0;
    stage.play(
        &mut tumble,
        |_| true,
        |frame| {
            let now = palette.apply(&frame);
            let delay = if f == end { HOLD_FRAME } else { FRAME };
            file.write_frame(&changed(&last, &now, w, h, delay))
                .expect("writing to memory works");
            last = now;
            f += 1;
        },
    );
    // Identical frames can get merged into one long frame, so each pause frame flips the corner pixel, which
    // Discord's rounded corners hide.
    let corner = last[0];
    let other = if corner == 0 { 1 } else { 0 };
    for n in 0..HOLD_FRAMES {
        let pixel = if n % 2 == 0 { other } else { corner };
        file.write_frame(&piece(0, 0, 1, vec![pixel], HOLD_FRAME))
            .expect("writing to memory works");
    }
    drop(file);
    Picture {
        data,
        name: "roll.gif".into(),
    }
}

fn piece(
    left: usize,
    top: usize,
    width: usize,
    pixels: Vec<u8>,
    delay: u16,
) -> gif::Frame<'static> {
    gif::Frame {
        left: left as u16,
        top: top as u16,
        width: width as u16,
        height: (pixels.len() / width) as u16,
        delay,
        dispose: gif::DisposalMethod::Keep,
        buffer: pixels.into(),
        ..gif::Frame::default()
    }
}

/// Only the part of a frame that differs from the last one.
fn changed(last: &[u8], now: &[u8], w: u16, h: u16, delay: u16) -> gif::Frame<'static> {
    let (w, h) = (usize::from(w), usize::from(h));
    if last.is_empty() {
        return piece(0, 0, w, now.to_vec(), delay);
    }
    let differs = |y: &usize| last[y * w..(y + 1) * w] != now[y * w..(y + 1) * w];
    let (Some(top), Some(bottom)) = ((0..h).find(differs), (0..h).rfind(differs)) else {
        return piece(0, 0, 1, vec![now[0]], delay);
    };
    let column = |x: &usize| (top..=bottom).any(|y| last[y * w + x] != now[y * w + x]);
    let left = (0..w).find(column).unwrap_or(0);
    let right = (0..w).rfind(column).unwrap_or(w - 1);
    let pixels = (top..=bottom)
        .flat_map(|y| &now[y * w + left..=y * w + right])
        .copied()
        .collect();
    piece(left, top, right - left + 1, pixels, delay)
}

pub fn to_png(img: &Canvas) -> Vec<u8> {
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, img.width as u32, img.height as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("writing to memory works");
    writer
        .write_image_data(img.pixels.as_flattened())
        .expect("writing to memory works");
    drop(writer);
    data
}

/// Up to 255 colors that stand in for all the ones in a picture.
#[derive(Default)]
struct Palette {
    counts: HashMap<Color, u32>,
    colors: Vec<Color>,
    nearest: HashMap<Color, u8>,
}

impl Palette {
    fn count(&mut self, img: &Canvas) {
        for &pixel in &img.pixels {
            *self.counts.entry(pixel).or_default() += 1;
        }
    }

    /// Split the colors into groups, always halving the one that's furthest off, then average each.
    fn choose(&mut self) {
        type Group = Vec<(Color, u32)>;
        /// How far off a group's colors are along its widest channel, weighted by how common they are.
        fn spread(group: &Group) -> (f64, usize) {
            let all: f64 = group.iter().map(|(_, n)| f64::from(*n)).sum();
            (0..3)
                .map(|c| {
                    let mean = group
                        .iter()
                        .map(|(p, n)| f64::from(p[c]) * f64::from(*n))
                        .sum::<f64>()
                        / all;
                    let off = |(p, n): &(Color, u32)| {
                        (f64::from(p[c]) - mean).powi(2) * f64::from(*n).sqrt()
                    };
                    (group.iter().map(off).sum::<f64>(), c)
                })
                .fold((0.0, 0), |a, b| if b.0 > a.0 { b } else { a })
        }
        let mut colors: Group = self.counts.drain().collect();
        colors.sort_unstable();
        let mut groups = vec![(spread(&colors), colors)];
        while groups.len() < 255 {
            let Some(widest) =
                (0..groups.len()).max_by(|&a, &b| groups[a].0.0.total_cmp(&groups[b].0.0))
            else {
                break;
            };
            let ((off, channel), mut group) = groups.swap_remove(widest);
            if off <= 0.0 {
                groups.push(((off, channel), group));
                break;
            }
            group.sort_unstable_by_key(|(p, _)| p[channel]);
            let weight = |(_, n): &(Color, u32)| f64::from(*n).sqrt();
            let all: f64 = group.iter().map(weight).sum();
            let mut so_far = 0.0;
            let half = group.iter().position(|c| {
                so_far += weight(c);
                so_far >= all / 2.0
            });
            let rest = group.split_off((half.unwrap_or(0) + 1).min(group.len() - 1));
            groups.push((spread(&group), group));
            groups.push((spread(&rest), rest));
        }
        let average = |group: &Group| {
            let all: f64 = group.iter().map(|(_, n)| f64::from(*n)).sum();
            [0, 1, 2].map(|c| {
                (group
                    .iter()
                    .map(|(p, n)| f64::from(p[c]) * f64::from(*n))
                    .sum::<f64>()
                    / all)
                    .round() as u8
            })
        };
        self.colors = groups.iter().map(|(_, group)| average(group)).collect();
    }

    fn bytes(&self) -> Vec<u8> {
        self.colors.as_flattened().to_vec()
    }

    fn apply(&mut self, img: &Canvas) -> Vec<u8> {
        let Self {
            colors, nearest, ..
        } = self;
        let mut last = (img.pixels[0], None);
        let mut find = |pixel: Color| {
            *nearest.entry(pixel).or_insert_with(|| {
                let far = |c: &Color| {
                    (0..3)
                        .map(|i| (i32::from(c[i]) - i32::from(pixel[i])).pow(2))
                        .sum::<i32>()
                };
                (0..colors.len())
                    .min_by_key(|&i| far(&colors[i]))
                    .unwrap_or(0) as u8
            })
        };
        let one = |&pixel: &Color| match last {
            (color, Some(index)) if color == pixel => index,
            _ => {
                let index = find(pixel);
                last = (pixel, Some(index));
                index
            }
        };
        img.pixels.iter().map(one).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lengths(rows: &[usize]) -> Vec<usize> {
        (0..=*rows.iter().max().unwrap())
            .map(|r| rows.iter().filter(|&&x| x == r).count())
            .collect()
    }

    #[test]
    fn rows_are_even_and_keep_chains_together() {
        assert_eq!(lengths(&rows_for(&[1; 5], 5)), [5]);
        assert_eq!(lengths(&rows_for(&[1; 8], 5)), [4, 4]);
        assert_eq!(lengths(&rows_for(&[1; 7], 5)), [4, 3]);
        assert_eq!(
            lengths(&rows_for(&[2, 1, 1, 3, 1, 1, 1, 1, 1], 5)),
            [4, 4, 4]
        );
        assert_eq!(rows_for(&[1, 1, 1, 1, 3], 5), [0, 0, 0, 0, 1, 1, 1]);
        assert_eq!(lengths(&rows_for(&[12], 5)), [5, 5, 2]); // only a chain longer than a row splits
        assert!(rows_for(&[], 5).is_empty());
    }
}
