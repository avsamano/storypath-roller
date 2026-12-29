//! SQLite storage. One file holds every game, sheet, session, roll, and vote.
//!
//! The tables match the Python version, so either one can open the other's database.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, Params, Row, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value as Json;

use crate::momentum;
use crate::sheet::{self, Sheet, SheetError};

const SCHEMA: &str = include_str!("schema.sql");

/// Columns added since the first version, which an older database won't have: table, column, and type.
const ADDED_COLUMNS: &[(&str, &str, &str)] = &[("games", "animate", "INTEGER NOT NULL DEFAULT 1")];

// The most the bot keeps of the records it makes on its own, so they never grow without end.
/// Per game: the log in /sg Settings.
pub const KEEP_EVENTS: i64 = 1_000;
/// Per session: Momentum changes, for the Undo buttons.
pub const KEEP_MOMENTUM: i64 = 500;
/// Per session: for undoing a reset.
pub const KEEP_SNAPSHOTS: i64 = 20;

pub const STATUSES: [&str; 5] = ["active", "away", "retired", "npc", "dead"];

#[derive(Debug)]
pub enum Error {
    Database(rusqlite::Error),
    /// A stored sheet no longer loads.
    Sheet(SheetError),
    /// Something expected to be there isn't.
    Missing(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Database(e) => write!(f, "database error: {e}"),
            Error::Sheet(e) => write!(f, "a stored sheet has problems: {e}"),
            Error::Missing(what) => write!(f, "{what} isn't in the database"),
        }
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Error::Database(error)
    }
}

impl From<SheetError> for Error {
    fn from(error: SheetError) -> Self {
        Error::Sheet(error)
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

fn to_json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("plain data always turns into JSON")
}

/// Read a column that holds JSON.
fn json<T: DeserializeOwned>(row: &Row, column: &str) -> rusqlite::Result<T> {
    let text: String = row.get(column)?;
    serde_json::from_str(&text).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Game {
    pub channel_id: i64,
    pub guild_id: i64,
    pub sg_log_channel_id: Option<i64>,
    pub vote_hours: i64,
    pub animate: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Character {
    pub id: i64,
    pub game_channel_id: i64,
    pub owner_id: Option<i64>,
    pub name: String,
    pub status: String,
    pub sheet_yaml: String,
    pub inspiration: i64,
    pub injuries: Vec<String>,
    pub taken_out: bool,
    pub away_until: Option<String>,
}

impl Character {
    pub fn sheet(&self) -> Result<Sheet, SheetError> {
        sheet::parse(&self.sheet_yaml)
    }

    /// Counts as a player for the size of the Momentum pool.
    pub fn counted(&self) -> bool {
        self.status == "active" && self.owner_id.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Session {
    pub id: i64,
    pub thread_id: i64,
    pub game_channel_id: i64,
    pub kind: String,
    pub active: bool,
    pub momentum: i64,
    pub start_momentum: i64,
    pub cast_ids: Vec<i64>,
    pub pin_message_id: Option<i64>,
}

impl Session {
    pub fn practice(&self) -> bool {
        self.kind == "practice"
    }
}

/// A character's current Inspiration and injuries, from the real record or a practice copy.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Resources {
    pub character_id: i64,
    pub inspiration: i64,
    pub injuries: Vec<String>,
    pub taken_out: bool,
    pub practice_session_id: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Vote {
    pub id: i64,
    pub session_id: i64,
    pub roll_id: Option<i64>,
    pub requester_id: i64,
    pub character_id: Option<i64>,
    pub amount: i64,
    pub reason: String,
    pub status: String,
    pub voters: Vec<i64>,
    /// Each voter's ID, and whether they approved.
    pub ballots: BTreeMap<String, bool>,
    pub channel_id: Option<i64>,
    pub message_id: Option<i64>,
    pub created_at: f64,
    pub deadline: f64,
    pub reminded: bool,
}

impl Vote {
    pub fn missing(&self) -> Vec<i64> {
        self.voters
            .iter()
            .copied()
            .filter(|v| !self.ballots.contains_key(&v.to_string()))
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Roll {
    pub id: i64,
    pub game_channel_id: Option<i64>,
    pub channel_id: i64,
    pub session_id: Option<i64>,
    pub character_id: Option<i64>,
    pub actor: String,
    pub user_id: i64,
    pub practice: bool,
    pub secret: bool,
    pub payload: Json,
    pub message_id: Option<i64>,
    pub rerolled: bool,
    pub consolation_paid: bool,
    pub created_at: f64,
}

/// What to save about a new roll.
#[derive(Clone, Debug)]
pub struct NewRoll<'a> {
    pub game_channel_id: Option<i64>,
    pub channel_id: i64,
    pub session: Option<&'a Session>,
    pub character_id: Option<i64>,
    pub actor: &'a str,
    pub user_id: i64,
    pub secret: bool,
    pub payload: &'a Json,
}

/// Changes to a saved roll. Anything left as None stays as it was.
#[derive(Clone, Debug, Default)]
pub struct RollUpdate<'a> {
    pub payload: Option<&'a Json>,
    pub message_id: Option<i64>,
    pub rerolled: Option<bool>,
    pub consolation_paid: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct NewVote<'a> {
    pub roll_id: Option<i64>,
    pub requester_id: i64,
    pub character_id: Option<i64>,
    pub amount: i64,
    pub reason: &'a str,
    pub voters: &'a [i64],
    pub hours: i64,
}

/// A line in the history shown under /sg Settings.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Event {
    pub id: i64,
    pub game_channel_id: i64,
    pub channel_id: Option<i64>,
    pub character_id: Option<i64>,
    pub text: String,
    pub created_at: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MomentumEntry {
    pub id: i64,
    pub session_id: i64,
    pub delta: i64,
    pub reason: String,
    pub user_id: Option<i64>,
    pub undone: bool,
}

/// A roll the SG asked a character to make.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Request {
    pub id: i64,
    pub game_channel_id: i64,
    pub channel_id: i64,
    pub character_id: i64,
    pub pool: String,
    pub difficulty: i64,
    pub complication: i64,
    pub hidden: bool,
    pub note: String,
    pub opposed_name: Option<String>,
    pub opposed_pool: Option<i64>,
    pub used: bool,
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    momentum: i64,
    inspiration: BTreeMap<i64, i64>,
}

fn game(row: &Row) -> rusqlite::Result<Game> {
    Ok(Game {
        channel_id: row.get("channel_id")?,
        guild_id: row.get("guild_id")?,
        sg_log_channel_id: row.get("sg_log_channel_id")?,
        vote_hours: row.get("vote_hours")?,
        animate: row.get("animate")?,
    })
}

fn character(row: &Row) -> rusqlite::Result<Character> {
    Ok(Character {
        id: row.get("id")?,
        game_channel_id: row.get("game_channel_id")?,
        owner_id: row.get("owner_id")?,
        name: row.get("name")?,
        status: row.get("status")?,
        sheet_yaml: row.get("sheet_yaml")?,
        inspiration: row.get("inspiration")?,
        injuries: json(row, "injuries")?,
        taken_out: row.get("taken_out")?,
        away_until: row.get("away_until")?,
    })
}

fn session(row: &Row) -> rusqlite::Result<Session> {
    Ok(Session {
        id: row.get("id")?,
        thread_id: row.get("thread_id")?,
        game_channel_id: row.get("game_channel_id")?,
        kind: row.get("kind")?,
        active: row.get("active")?,
        momentum: row.get("momentum")?,
        start_momentum: row.get("start_momentum")?,
        cast_ids: json(row, "cast_ids")?,
        pin_message_id: row.get("pin_message_id")?,
    })
}

fn vote(row: &Row) -> rusqlite::Result<Vote> {
    Ok(Vote {
        id: row.get("id")?,
        session_id: row.get("session_id")?,
        roll_id: row.get("roll_id")?,
        requester_id: row.get("requester_id")?,
        character_id: row.get("character_id")?,
        amount: row.get("amount")?,
        reason: row.get("reason")?,
        status: row.get("status")?,
        voters: json(row, "voters")?,
        ballots: json(row, "ballots")?,
        channel_id: row.get("channel_id")?,
        message_id: row.get("message_id")?,
        created_at: row.get("created_at")?,
        deadline: row.get("deadline")?,
        reminded: row.get("reminded")?,
    })
}

fn roll(row: &Row) -> rusqlite::Result<Roll> {
    Ok(Roll {
        id: row.get("id")?,
        game_channel_id: row.get("game_channel_id")?,
        channel_id: row.get("channel_id")?,
        session_id: row.get("session_id")?,
        character_id: row.get("character_id")?,
        actor: row.get("actor")?,
        user_id: row.get("user_id")?,
        practice: row.get("practice")?,
        secret: row.get("secret")?,
        payload: json(row, "payload")?,
        message_id: row.get("message_id")?,
        rerolled: row.get("rerolled")?,
        consolation_paid: row.get("consolation_paid")?,
        created_at: row.get("created_at")?,
    })
}

fn event(row: &Row) -> rusqlite::Result<Event> {
    Ok(Event {
        id: row.get("id")?,
        game_channel_id: row.get("game_channel_id")?,
        channel_id: row.get("channel_id")?,
        character_id: row.get("character_id")?,
        text: row.get("text")?,
        created_at: row.get("created_at")?,
    })
}

fn momentum_entry(row: &Row) -> rusqlite::Result<MomentumEntry> {
    Ok(MomentumEntry {
        id: row.get("id")?,
        session_id: row.get("session_id")?,
        delta: row.get("delta")?,
        reason: row.get("reason")?,
        user_id: row.get("user_id")?,
        undone: row.get("undone")?,
    })
}

fn request(row: &Row) -> rusqlite::Result<Request> {
    Ok(Request {
        id: row.get("id")?,
        game_channel_id: row.get("game_channel_id")?,
        channel_id: row.get("channel_id")?,
        character_id: row.get("character_id")?,
        pool: row.get("pool")?,
        difficulty: row.get("difficulty")?,
        complication: row.get("complication")?,
        hidden: row.get("hidden")?,
        note: row.get("note")?,
        opposed_name: row.get("opposed_name")?,
        opposed_pool: row.get("opposed_pool")?,
        used: row.get("used")?,
    })
}

pub struct Store {
    db: Connection,
}

impl Store {
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Self> {
        let db = Connection::open(path)?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.execute_batch(SCHEMA)?;
        let store = Self { db };
        store.migrate()?;
        Ok(store)
    }

    /// Bring a database made by an older version up to date.
    fn migrate(&self) -> Result<()> {
        for &(table, column, kind) in ADDED_COLUMNS {
            if !self.db.column_exists(None, table, column)? {
                self.db
                    .execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {kind}"))?;
            }
        }
        Ok(())
    }

    fn one<T>(
        &self,
        sql: &str,
        args: impl Params,
        read: fn(&Row) -> rusqlite::Result<T>,
    ) -> Result<Option<T>> {
        Ok(self
            .db
            .prepare_cached(sql)?
            .query_row(args, read)
            .optional()?)
    }

    fn all<T>(
        &self,
        sql: &str,
        args: impl Params,
        read: fn(&Row) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>> {
        Ok(self
            .db
            .prepare_cached(sql)?
            .query_map(args, read)?
            .collect::<rusqlite::Result<_>>()?)
    }

    fn run(&self, sql: &str, args: impl Params) -> Result<i64> {
        self.db.prepare_cached(sql)?.execute(args)?;
        Ok(self.db.last_insert_rowid())
    }

    /// Do several changes as one, so a crash partway through leaves none of them.
    fn together<T>(&self, work: impl FnOnce() -> Result<T>) -> Result<T> {
        // One already open covers this work too.
        if !self.db.is_autocommit() {
            return work();
        }
        let change = self.db.unchecked_transaction()?;
        let out = work()?;
        change.commit()?;
        Ok(out)
    }

    // Games

    pub fn game(&self, channel_id: i64) -> Result<Option<Game>> {
        self.one("SELECT * FROM games WHERE channel_id=?", [channel_id], game)
    }

    pub fn setup_game(
        &self,
        channel_id: i64,
        guild_id: i64,
        sg_log_channel_id: Option<i64>,
    ) -> Result<Game> {
        self.run(
            "INSERT INTO games(channel_id, guild_id, sg_log_channel_id, created_at) VALUES (?,?,?,?) \
             ON CONFLICT(channel_id) DO UPDATE \
             SET sg_log_channel_id=COALESCE(excluded.sg_log_channel_id, sg_log_channel_id)",
            params![channel_id, guild_id, sg_log_channel_id, now()],
        )?;
        self.game(channel_id)?.ok_or(Error::Missing("the game"))
    }

    pub fn set_vote_hours(&self, channel_id: i64, hours: i64) -> Result<()> {
        self.run(
            "UPDATE games SET vote_hours=? WHERE channel_id=?",
            [hours, channel_id],
        )
        .map(drop)
    }

    pub fn set_animate(&self, channel_id: i64, on: bool) -> Result<()> {
        self.run(
            "UPDATE games SET animate=? WHERE channel_id=?",
            params![on, channel_id],
        )
        .map(drop)
    }

    pub fn set_sg_log(&self, channel_id: i64, log: Option<i64>) -> Result<()> {
        self.run(
            "UPDATE games SET sg_log_channel_id=? WHERE channel_id=?",
            params![log, channel_id],
        )
        .map(drop)
    }

    // Events

    pub fn add_event(
        &self,
        game: i64,
        text: &str,
        channel: Option<i64>,
        character: Option<i64>,
    ) -> Result<i64> {
        self.together(|| {
            let id = self.run(
                "INSERT INTO events(game_channel_id, channel_id, character_id, text, created_at) VALUES (?,?,?,?,?)",
                params![game, channel, character, text, now()],
            )?;
            self.keep_newest("events", "game_channel_id", game, KEEP_EVENTS)?;
            Ok(id)
        })
    }

    /// Delete the oldest rows past a limit, so background records can't grow without end.
    fn keep_newest(&self, table: &str, column: &str, value: i64, keep: i64) -> Result<()> {
        let sql = format!(
            "DELETE FROM {table} WHERE {column}=?1 AND id <= \
             (SELECT id FROM {table} WHERE {column}=?1 ORDER BY id DESC LIMIT 1 OFFSET ?2)"
        );
        self.run(&sql, [value, keep])?;
        Ok(())
    }

    pub fn event(&self, id: i64) -> Result<Option<Event>> {
        self.one("SELECT * FROM events WHERE id=?", [id], event)
    }

    /// The newest events first, for the whole game or one character.
    pub fn events(&self, game: i64, character: Option<i64>, limit: i64) -> Result<Vec<Event>> {
        self.all(
            "SELECT * FROM events WHERE game_channel_id=?1 AND (?2 IS NULL OR character_id=?2) \
             ORDER BY id DESC LIMIT ?3",
            params![game, character, limit],
            event,
        )
    }

    // Characters

    pub fn character(&self, id: i64) -> Result<Option<Character>> {
        self.one("SELECT * FROM characters WHERE id=?", [id], character)
    }

    /// Every character in a game by name, or only those with one of these statuses.
    pub fn characters(&self, game: i64, statuses: Option<&[&str]>) -> Result<Vec<Character>> {
        let mut all = self.all(
            "SELECT * FROM characters WHERE game_channel_id=? ORDER BY name",
            [game],
            character,
        )?;
        all.retain(|c| statuses.is_none_or(|list| list.contains(&c.status.as_str())));
        Ok(all)
    }

    pub fn find_character(&self, game: i64, name: &str) -> Result<Option<Character>> {
        let name = name.trim().to_lowercase();
        let matches = |c: &Character| {
            c.name.to_lowercase() == name
                || c.id.to_string() == name
                || c.sheet()
                    .is_ok_and(|s| s.roll_name().to_lowercase() == name)
        };
        Ok(self.characters(game, None)?.into_iter().find(matches))
    }

    pub fn owned(&self, game: i64, owner: i64) -> Result<Vec<Character>> {
        let mut all = self.characters(game, None)?;
        all.retain(|c| c.owner_id == Some(owner));
        Ok(all)
    }

    /// Create a character, or replace the sheet of one with the same name and owner.
    /// Returns the character, and whether it was replaced.
    pub fn save_character(
        &self,
        game: i64,
        owner: Option<i64>,
        sheet: &Sheet,
        yaml: &str,
    ) -> Result<(Character, bool)> {
        let same = |c: &Character| {
            c.name.to_lowercase() == sheet.name.to_lowercase() && c.owner_id == owner
        };
        let old = self.characters(game, None)?.into_iter().find(same);
        let id = match &old {
            Some(c) => {
                self.update_sheet(c.id, yaml, Some(&sheet.name))?;
                c.id
            }
            None => self.run(
                "INSERT INTO characters(game_channel_id, owner_id, name, status, sheet_yaml, inspiration, created_at, \
                 updated_at) VALUES (?,?,?,?,?,?,?,?)",
                params![
                    game,
                    owner,
                    sheet.name,
                    if owner.is_some() { "active" } else { "npc" },
                    yaml,
                    sheet.inspiration,
                    now(),
                    now()
                ],
            )?,
        };
        Ok((
            self.character(id)?.ok_or(Error::Missing("the character"))?,
            old.is_some(),
        ))
    }

    /// Replace a character's sheet. Current Inspiration, injuries, status, and history stay.
    pub fn update_sheet(&self, id: i64, yaml: &str, name: Option<&str>) -> Result<()> {
        self.run(
            "UPDATE characters SET sheet_yaml=?, name=COALESCE(?, name), updated_at=? WHERE id=?",
            params![yaml, name.filter(|n| !n.is_empty()), now(), id],
        )
        .map(drop)
    }

    pub fn set_status(&self, id: i64, status: &str, away_until: Option<&str>) -> Result<()> {
        self.run(
            "UPDATE characters SET status=?, away_until=?, updated_at=? WHERE id=?",
            params![status, away_until, now(), id],
        )
        .map(drop)
    }

    pub fn set_owner(&self, id: i64, owner: Option<i64>) -> Result<()> {
        self.run(
            "UPDATE characters SET owner_id=?, updated_at=? WHERE id=?",
            params![owner, now(), id],
        )
        .map(drop)
    }

    /// Characters whose return date has come. Dates are written like 2026-01-31.
    pub fn away_due(&self, today: &str) -> Result<Vec<Character>> {
        self.all(
            "SELECT * FROM characters WHERE status='away' AND away_until IS NOT NULL AND away_until<=?",
            [today],
            character,
        )
    }

    pub fn clear_away_reminder(&self, id: i64) -> Result<()> {
        self.run("UPDATE characters SET away_until=NULL WHERE id=?", [id])
            .map(drop)
    }

    // Resources, with practice sessions kept apart from the real record

    pub fn resources(&self, char: &Character, session: Option<&Session>) -> Result<Resources> {
        let real = |practice_session_id| Resources {
            character_id: char.id,
            inspiration: char.inspiration,
            injuries: char.injuries.clone(),
            taken_out: char.taken_out,
            practice_session_id,
        };
        let Some(session) = session.filter(|s| s.practice()) else {
            return Ok(real(None));
        };
        let saved = self.one(
            "SELECT * FROM practice_state WHERE session_id=? AND character_id=?",
            [session.id, char.id],
            |row| {
                Ok(Resources {
                    character_id: row.get("character_id")?,
                    inspiration: row.get("inspiration")?,
                    injuries: json(row, "injuries")?,
                    taken_out: row.get("taken_out")?,
                    practice_session_id: row.get("session_id")?,
                })
            },
        )?;
        if let Some(saved) = saved {
            return Ok(saved);
        }
        self.run(
            "INSERT INTO practice_state(session_id, character_id, inspiration, injuries, taken_out) VALUES (?,?,?,?,?)",
            params![session.id, char.id, char.inspiration, to_json(&char.injuries), char.taken_out],
        )?;
        Ok(real(Some(session.id)))
    }

    pub fn save_resources(&self, res: &Resources) -> Result<()> {
        let injuries = to_json(&res.injuries);
        match res.practice_session_id {
            Some(session) => self.run(
                "UPDATE practice_state SET inspiration=?, injuries=?, taken_out=? WHERE session_id=? AND character_id=?",
                params![res.inspiration, injuries, res.taken_out, session, res.character_id],
            ),
            None => self.run(
                "UPDATE characters SET inspiration=?, injuries=?, taken_out=?, updated_at=? WHERE id=?",
                params![res.inspiration, injuries, res.taken_out, now(), res.character_id],
            ),
        }
        .map(drop)
    }

    // Sessions

    pub fn active_session(&self, thread_id: i64) -> Result<Option<Session>> {
        self.one(
            "SELECT * FROM sessions WHERE thread_id=? AND active=1 ORDER BY id DESC LIMIT 1",
            [thread_id],
            session,
        )
    }

    pub fn session(&self, id: i64) -> Result<Option<Session>> {
        self.one("SELECT * FROM sessions WHERE id=?", [id], session)
    }

    fn fresh(&self, id: i64) -> Result<Session> {
        self.session(id)?.ok_or(Error::Missing("the session"))
    }

    /// How many people have an active character in the cast.
    pub fn counted_players(&self, session: &Session) -> Result<i64> {
        let mut owners: Vec<_> = self
            .cast(session)?
            .iter()
            .filter(|c| c.counted())
            .map(|c| c.owner_id)
            .collect();
        owners.sort_unstable();
        owners.dedup();
        Ok(owners.len() as i64)
    }

    /// Start a session. `momentum` sets the current pool when joining a thread already in play, and turning
    /// `refill` off keeps everyone's current Inspiration instead of refilling it.
    pub fn start_session(
        &self,
        thread_id: i64,
        game: i64,
        kind: &str,
        cast: &[i64],
        momentum: Option<i64>,
        refill: bool,
    ) -> Result<Session> {
        self.together(|| {
            let id = self.run(
                "INSERT INTO sessions(thread_id, game_channel_id, kind, momentum, start_momentum, cast_ids, created_at) \
                 VALUES (?,?,?,0,0,?,?)",
                params![thread_id, game, kind, to_json(&cast), now()],
            )?;
            let start = momentum::starting_pool(self.counted_players(&self.fresh(id)?)?);
            let current = momentum.map_or(start, |m| m.max(0));
            self.run("UPDATE sessions SET momentum=?, start_momentum=? WHERE id=?", [current, start, id])?;
            if refill {
                self.refill_inspiration(&self.fresh(id)?)?;
            }
            self.fresh(id)
        })
    }

    pub fn end_session(&self, id: i64) -> Result<()> {
        self.run(
            "UPDATE sessions SET active=0, ended_at=? WHERE id=?",
            params![now(), id],
        )
        .map(drop)
    }

    pub fn set_cast(&self, id: i64, cast: &[i64]) -> Result<()> {
        self.run(
            "UPDATE sessions SET cast_ids=? WHERE id=?",
            params![to_json(&cast), id],
        )
        .map(drop)
    }

    pub fn set_pin(&self, id: i64, message_id: Option<i64>) -> Result<()> {
        self.run(
            "UPDATE sessions SET pin_message_id=? WHERE id=?",
            params![message_id, id],
        )
        .map(drop)
    }

    pub fn cast(&self, session: &Session) -> Result<Vec<Character>> {
        session
            .cast_ids
            .iter()
            .filter_map(|&id| self.character(id).transpose())
            .collect()
    }

    pub fn refill_inspiration(&self, session: &Session) -> Result<()> {
        self.together(|| {
            for c in self.cast(session)? {
                let mut res = self.resources(&c, Some(session))?;
                res.inspiration = c.sheet()?.inspiration;
                self.save_resources(&res)?;
            }
            Ok(())
        })
    }

    // Momentum

    /// Add or remove Momentum. Returns the new pool and the amount that actually changed.
    pub fn change_momentum(
        &self,
        session_id: i64,
        delta: i64,
        reason: &str,
        user_id: Option<i64>,
        cap_applies: bool,
    ) -> Result<(i64, i64)> {
        self.together(|| {
            let session = self.fresh(session_id)?;
            let new = if delta > 0 && cap_applies {
                momentum::add(session.momentum, delta, self.counted_players(&session)?)
            } else {
                (session.momentum + delta).max(0)
            };
            let changed = new - session.momentum;
            self.run("UPDATE sessions SET momentum=? WHERE id=?", [new, session_id])?;
            if changed != 0 {
                self.run(
                    "INSERT INTO momentum_log(session_id, delta, reason, user_id, created_at) VALUES (?,?,?,?,?)",
                    params![session_id, changed, reason, user_id, now()],
                )?;
                self.keep_newest("momentum_log", "session_id", session_id, KEEP_MOMENTUM)?;
            }
            Ok((new, changed))
        })
    }

    pub fn set_momentum(
        &self,
        session_id: i64,
        value: i64,
        reason: &str,
        user_id: Option<i64>,
    ) -> Result<i64> {
        self.together(|| {
            let delta = value - self.fresh(session_id)?.momentum;
            Ok(self
                .change_momentum(session_id, delta, reason, user_id, false)?
                .0)
        })
    }

    pub fn last_momentum(&self, session_id: i64) -> Result<Option<MomentumEntry>> {
        self.one(
            "SELECT * FROM momentum_log WHERE session_id=? AND undone=0 ORDER BY id DESC LIMIT 1",
            [session_id],
            momentum_entry,
        )
    }

    pub fn momentum_entry(&self, id: i64) -> Result<Option<MomentumEntry>> {
        self.one(
            "SELECT * FROM momentum_log WHERE id=?",
            [id],
            momentum_entry,
        )
    }

    pub fn mark_undone(&self, id: i64) -> Result<()> {
        self.run("UPDATE momentum_log SET undone=1 WHERE id=?", [id])
            .map(drop)
    }

    // Snapshots for undoing a session reset

    pub fn snapshot(&self, session: &Session) -> Result<i64> {
        let mut inspiration = BTreeMap::new();
        for c in self.cast(session)? {
            inspiration.insert(c.id, self.resources(&c, Some(session))?.inspiration);
        }
        let data = to_json(&Snapshot {
            momentum: session.momentum,
            inspiration,
        });
        self.together(|| {
            let id = self.run(
                "INSERT INTO snapshots(session_id, data, created_at) VALUES (?,?,?)",
                params![session.id, data, now()],
            )?;
            self.keep_newest("snapshots", "session_id", session.id, KEEP_SNAPSHOTS)?;
            Ok(id)
        })
    }

    /// The session a snapshot is from. Returns None when it was too old to keep.
    pub fn snapshot_session(&self, id: i64) -> Result<Option<Session>> {
        self.one(
            "SELECT s.* FROM sessions s JOIN snapshots p ON p.session_id=s.id WHERE p.id=?",
            [id],
            session,
        )
    }

    /// Put a snapshot back. Returns None when it was already used.
    pub fn restore_snapshot(&self, id: i64) -> Result<Option<Session>> {
        let found = self.one(
            "SELECT * FROM snapshots WHERE id=? AND used=0",
            [id],
            |row| {
                Ok((
                    row.get::<_, i64>("session_id")?,
                    json::<Snapshot>(row, "data")?,
                ))
            },
        )?;
        let Some((session_id, data)) = found else {
            return Ok(None);
        };
        self.together(|| {
            let session = self.fresh(session_id)?;
            self.run(
                "UPDATE sessions SET momentum=? WHERE id=?",
                [data.momentum, session_id],
            )?;
            for (id, value) in data.inspiration {
                if let Some(c) = self.character(id)? {
                    let mut res = self.resources(&c, Some(&session))?;
                    res.inspiration = value;
                    self.save_resources(&res)?;
                }
            }
            self.run("UPDATE snapshots SET used=1 WHERE id=?", [id])?;
            self.session(session_id)
        })
    }

    // Rolls

    /// Save a roll. One made outside a session counts as practice.
    pub fn add_roll(&self, new: &NewRoll) -> Result<i64> {
        self.run(
            "INSERT INTO rolls(game_channel_id, channel_id, session_id, character_id, actor, user_id, practice, \
             secret, payload, created_at) VALUES (?,?,?,?,?,?,?,?,?,?)",
            params![
                new.game_channel_id,
                new.channel_id,
                new.session.map(|s| s.id),
                new.character_id,
                new.actor,
                new.user_id,
                new.session.is_none_or(Session::practice),
                new.secret,
                to_json(new.payload),
                now()
            ],
        )
    }

    pub fn roll(&self, id: i64) -> Result<Option<Roll>> {
        self.one("SELECT * FROM rolls WHERE id=?", [id], roll)
    }

    pub fn update_roll(&self, id: i64, change: &RollUpdate) -> Result<()> {
        self.run(
            "UPDATE rolls SET payload=COALESCE(?, payload), message_id=COALESCE(?, message_id), \
             rerolled=COALESCE(?, rerolled), consolation_paid=COALESCE(?, consolation_paid) WHERE id=?",
            params![change.payload.map(to_json), change.message_id, change.rerolled, change.consolation_paid, id],
        )
        .map(drop)
    }

    /// A character's newest rolls first. Secret rolls are never listed.
    pub fn roll_history(
        &self,
        character_id: i64,
        include_practice: bool,
        limit: i64,
    ) -> Result<Vec<Roll>> {
        self.all(
            "SELECT * FROM rolls WHERE character_id=? AND secret=0 AND (? OR practice=0) ORDER BY id DESC LIMIT ?",
            params![character_id, include_practice, limit],
            roll,
        )
    }

    // Votes

    pub fn create_vote(&self, session: &Session, new: &NewVote) -> Result<Vote> {
        let start = now();
        let id = self.run(
            "INSERT INTO votes(session_id, roll_id, requester_id, character_id, amount, reason, voters, created_at, \
             deadline) VALUES (?,?,?,?,?,?,?,?,?)",
            params![
                session.id,
                new.roll_id,
                new.requester_id,
                new.character_id,
                new.amount,
                new.reason,
                to_json(&new.voters),
                start,
                start + new.hours as f64 * 3600.0
            ],
        )?;
        self.vote(id)?.ok_or(Error::Missing("the vote"))
    }

    pub fn vote(&self, id: i64) -> Result<Option<Vote>> {
        self.one("SELECT * FROM votes WHERE id=?", [id], vote)
    }

    pub fn vote_for_roll(&self, roll_id: i64) -> Result<Option<Vote>> {
        self.one(
            "SELECT * FROM votes WHERE roll_id=? ORDER BY id DESC LIMIT 1",
            [roll_id],
            vote,
        )
    }

    /// Votes still running, everywhere or in one session.
    pub fn open_votes(&self, session_id: Option<i64>) -> Result<Vec<Vote>> {
        self.all(
            "SELECT * FROM votes WHERE status='open' AND (?1 IS NULL OR session_id=?1)",
            [session_id],
            vote,
        )
    }

    pub fn cast_ballot(&self, vote_id: i64, user_id: i64, approve: bool) -> Result<Vote> {
        self.together(|| {
            let mut vote = self.vote(vote_id)?.ok_or(Error::Missing("the vote"))?;
            vote.ballots.insert(user_id.to_string(), approve);
            self.run(
                "UPDATE votes SET ballots=? WHERE id=?",
                params![to_json(&vote.ballots), vote_id],
            )?;
            Ok(vote)
        })
    }

    pub fn close_vote(&self, id: i64, status: &str) -> Result<()> {
        self.run(
            "UPDATE votes SET status=? WHERE id=? AND status='open'",
            params![status, id],
        )
        .map(drop)
    }

    pub fn set_vote_message(&self, id: i64, channel_id: i64, message_id: i64) -> Result<()> {
        self.run(
            "UPDATE votes SET channel_id=?, message_id=? WHERE id=?",
            [channel_id, message_id, id],
        )
        .map(drop)
    }

    pub fn mark_reminded(&self, id: i64) -> Result<()> {
        self.run("UPDATE votes SET reminded=1 WHERE id=?", [id])
            .map(drop)
    }

    // Roll requests

    pub fn create_request(&self, new: &Request) -> Result<i64> {
        self.run(
            "INSERT INTO requests(game_channel_id, channel_id, character_id, pool, difficulty, complication, hidden, \
             note, opposed_name, opposed_pool, created_at) VALUES (?,?,?,?,?,?,?,?,?,?,?)",
            params![
                new.game_channel_id,
                new.channel_id,
                new.character_id,
                new.pool,
                new.difficulty,
                new.complication,
                new.hidden,
                new.note,
                new.opposed_name,
                new.opposed_pool,
                now()
            ],
        )
    }

    pub fn request(&self, id: i64) -> Result<Option<Request>> {
        self.one("SELECT * FROM requests WHERE id=?", [id], request)
    }

    pub fn open_requests(&self, channel_id: i64) -> Result<i64> {
        let count = |row: &Row| row.get(0);
        Ok(self
            .one(
                "SELECT COUNT(*) FROM requests WHERE channel_id=? AND used=0",
                [channel_id],
                count,
            )?
            .unwrap_or(0))
    }

    pub fn use_request(&self, id: i64) -> Result<()> {
        self.run("UPDATE requests SET used=1 WHERE id=?", [id])
            .map(drop)
    }
}
