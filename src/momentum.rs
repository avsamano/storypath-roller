//! Momentum pool math (Trinity Continuum Core Rulebook p. 73).

pub const FAILURE: i64 = 1;
pub const BOTCH: i64 = 2;
pub const TAKEN_OUT: i64 = 3; // p. 107

/// Players start each game with Momentum equal to the number of players.
pub fn starting_pool(players: i64) -> i64 {
    players.max(0)
}

/// The pool holds at most three times the number of players.
pub fn cap(players: i64) -> i64 {
    players.max(0) * 3
}

/// A player can spend up to half of the available Momentum at once.
pub fn max_spend(pool: i64) -> i64 {
    pool.max(0) / 2
}

/// Add Momentum without passing the cap. A pool already over a lowered cap isn't cut.
pub fn add(pool: i64, amount: i64, players: i64) -> i64 {
    let limit = cap(players);
    if pool >= limit {
        pool
    } else {
        (pool + amount).min(limit)
    }
}

pub fn consolation(failed: bool, botch: bool) -> i64 {
    match (botch, failed) {
        (true, _) => BOTCH,
        (false, true) => FAILURE,
        _ => 0,
    }
}
