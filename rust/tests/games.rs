//! The database code must do what the Python version does, action by action, and each version must be able to
//! open the other's file. Run `python rust/parity/make_games.py` from the repository root first.

use rusqlite::types::ValueRef;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value as Json, json};
use storypath_roller::db::{
    Character, KEEP_EVENTS, KEEP_MOMENTUM, KEEP_SNAPSHOTS, NewRoll, NewVote, Request, Result,
    RollUpdate, Store, Vote,
};
use storypath_roller::sheet;

const MARA: &str = include_str!("../../examples/mara.yaml");
const USERS: [i64; 2] = [1480292241505779001, 11];
const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/target/parity");

fn person(c: &Character) -> Json {
    json!({"id": c.id, "name": c.name, "status": c.status, "owner": c.owner_id, "inspiration": c.inspiration,
        "injuries": c.injuries, "taken_out": c.taken_out, "away_until": c.away_until, "counted": c.counted()})
}

fn vote(v: &Vote) -> Json {
    json!({"id": v.id, "status": v.status, "ballots": v.ballots, "missing": v.missing(), "amount": v.amount,
        "reminded": v.reminded, "message": v.message_id, "reason": v.reason})
}

fn run(store: &Store, op: &str, a: &[Json]) -> Result<Json> {
    fn get<T: DeserializeOwned>(value: &Json) -> T {
        serde_json::from_value(value.clone()).unwrap()
    }
    let int = |i: usize| a[i].as_i64().unwrap();
    let maybe = |i: usize| a[i].as_i64();
    let text = |i: usize| a[i].as_str().unwrap();
    let on = |i: usize| a[i].as_bool().unwrap();
    let who = |id| Ok(store.character(id)?.as_ref().map_or(Json::Null, person));
    let settings =
        |g: storypath_roller::db::Game| json!([g.sg_log_channel_id, g.vote_hours, g.animate]);
    match op {
        "setup_game" => return Ok(settings(store.setup_game(int(0), int(1), maybe(2))?)),
        "game_settings" => {
            store.set_vote_hours(int(0), int(1))?;
            store.set_animate(int(0), on(2))?;
            store.set_sg_log(int(0), maybe(3))?;
            return Ok(settings(store.game(int(0))?.unwrap()));
        }
        "save_character" => {
            let short = text(2).split(' ').next().unwrap();
            let yaml = MARA
                .replace("Mara Okafor", text(2))
                .replace("short_name: Mara", &format!("short_name: {short}"))
                .replace("inspiration: 3", &format!("inspiration: {}", int(3)));
            let (c, replaced) =
                store.save_character(int(0), maybe(1), &sheet::parse(&yaml).unwrap(), &yaml)?;
            return Ok(json!([person(&c), replaced]));
        }
        "find" => {
            return Ok(store
                .find_character(int(0), text(1))?
                .as_ref()
                .map_or(Json::Null, person));
        }
        "characters" => {
            let statuses: Option<Vec<String>> = get(&a[1]);
            let statuses: Option<Vec<&str>> = statuses
                .as_ref()
                .map(|s| s.iter().map(String::as_str).collect());
            let mut all = store.characters(int(0), statuses.as_deref())?;
            all.extend(store.owned(int(0), int(2))?);
            return Ok(all.iter().map(person).collect());
        }
        "status" => {
            store.set_status(int(0), text(1), a[2].as_str())?;
            return who(int(0));
        }
        "owner" => {
            store.set_owner(int(0), maybe(1))?;
            return who(int(0));
        }
        "away" => {
            let due = store.away_due(text(0))?;
            if let Some(first) = due.first() {
                store.clear_away_reminder(first.id)?;
            }
            return Ok(due.iter().map(person).collect());
        }
        "start" => {
            let cast: Vec<i64> = get(&a[3]);
            return Ok(json!(store.start_session(
                int(0),
                int(1),
                text(2),
                &cast,
                maybe(4),
                on(5)
            )?));
        }
        "active" => return Ok(json!(store.active_session(int(0))?)),
        "resources" => {
            let (Some(c), Some(s)) = (store.character(int(0))?, store.session(int(1))?) else {
                return Ok(Json::Null);
            };
            let mut r = store.resources(&c, Some(&s))?;
            (r.inspiration, r.injuries, r.taken_out) = (int(2), get(&a[3]), on(4));
            store.save_resources(&r)?;
            return Ok(json!(
                store.resources(&store.character(int(0))?.unwrap(), Some(&s))?
            ));
        }
        _ => {}
    }
    let Some(s) = store.session(int(0))? else {
        return Ok(Json::Null);
    };
    Ok(match op {
        "momentum" => json!(store.change_momentum(s.id, int(1), text(2), maybe(3), on(4))?),
        "set_momentum" => json!(store.set_momentum(s.id, int(1), "set", maybe(2))?),
        "undo" => {
            let Some(entry) = store.last_momentum(s.id)? else {
                return Ok(Json::Null);
            };
            store.mark_undone(entry.id)?;
            let undone = store.momentum_entry(entry.id)?.unwrap().undone;
            json!([entry.delta, entry.reason, entry.user_id, undone])
        }
        "end" => {
            store.end_session(s.id)?;
            json!(store.session(s.id)?)
        }
        "cast" => {
            store.set_cast(s.id, &get::<Vec<i64>>(&a[1]))?;
            store.set_pin(s.id, maybe(2))?;
            let s = store.session(s.id)?.unwrap();
            json!([s, store.counted_players(&s)?])
        }
        "refill" => {
            store.refill_inspiration(&s)?;
            store.cast(&s)?.iter().map(person).collect()
        }
        "snapshot" => {
            let snap = store.snapshot(&s)?;
            store.change_momentum(s.id, -2, "after", None, true)?;
            store.refill_inspiration(&s)?;
            json!([
                snap,
                [store.restore_snapshot(snap)?, store.restore_snapshot(snap)?]
            ])
        }
        "roll" => {
            let id = store.add_roll(&NewRoll {
                game_channel_id: Some(s.game_channel_id),
                channel_id: s.thread_id,
                session: on(1).then_some(&s),
                character_id: maybe(2),
                actor: "Ana “A”",
                user_id: USERS[0],
                secret: on(3),
                payload: &a[4],
            })?;
            let change = RollUpdate {
                payload: (!a[5].is_null()).then_some(&a[5]),
                message_id: maybe(6),
                rerolled: a[7].as_bool(),
                consolation_paid: a[8].as_bool(),
            };
            store.update_roll(id, &change)?;
            let roll = store.roll(id)?.unwrap();
            let history: Vec<i64> = store
                .roll_history(int(2), on(9), 4)?
                .iter()
                .map(|r| r.id)
                .collect();
            json!([
                id,
                roll.payload,
                roll.practice,
                roll.rerolled,
                roll.message_id,
                history
            ])
        }
        "vote" => {
            let voters: Vec<i64> = get(&a[4]);
            let new = NewVote {
                roll_id: maybe(1),
                requester_id: USERS[1],
                character_id: None,
                amount: int(2),
                reason: text(3),
                voters: &voters,
                hours: int(5),
            };
            let v = store.create_vote(&s, &new)?;
            let mut out = vec![vote(&v)];
            for (user, yes) in get::<Vec<(i64, bool)>>(&a[6]) {
                out.push(vote(&store.cast_ballot(v.id, user, yes)?));
            }
            store.set_vote_message(v.id, 5, 6)?;
            store.mark_reminded(v.id)?;
            if let Some(status) = a[7].as_str() {
                store.close_vote(v.id, status)?;
                store.close_vote(v.id, "ignored")?;
            }
            out.push(vote(&store.vote_for_roll(int(1))?.unwrap()));
            out.push(json!(store.open_votes(None)?.len()));
            out.push(json!(store.open_votes(Some(s.id))?.len()));
            Json::Array(out)
        }
        "request" => {
            let mut fields = a[1].clone();
            fields["hidden"] = json!(fields["hidden"] == 1);
            let new = Request {
                game_channel_id: s.game_channel_id,
                channel_id: s.thread_id,
                ..get(&fields)
            };
            let id = store.create_request(&new)?;
            if on(2) {
                store.use_request(id)?;
            }
            let r = store.request(id)?.unwrap();
            json!([
                id,
                r.pool,
                r.hidden,
                r.used,
                store.open_requests(s.thread_id)?
            ])
        }
        "event" => {
            let id = store.add_event(s.game_channel_id, text(1), Some(s.thread_id), maybe(2))?;
            let newest: Vec<i64> = store
                .events(s.game_channel_id, maybe(3), 5)?
                .iter()
                .map(|e| e.id)
                .collect();
            json!([store.event(id)?.unwrap().text, newest])
        }
        other => panic!("no action called {other}"),
    })
}

/// Every table, without times, and with JSON columns read.
fn dump(path: &str, tables: &Map<String, Json>) -> Json {
    let db = rusqlite::Connection::open(path).unwrap();
    let mut out = Map::new();
    for table in tables.keys() {
        let mut query = db
            .prepare(&format!("SELECT * FROM {table} ORDER BY 1, 2"))
            .unwrap();
        let names: Vec<String> = query.column_names().map(String::from).collect();
        let mut rows = query.query([]).unwrap();
        let mut all = Vec::new();
        while let Some(row) = rows.next().unwrap() {
            let mut fields = Map::new();
            let mut times = (0.0, 0.0);
            for (i, name) in names.iter().enumerate() {
                let value = match row.get_ref(i).unwrap() {
                    ValueRef::Null => Json::Null,
                    ValueRef::Integer(n) => json!(n),
                    ValueRef::Real(n) => json!(n),
                    ValueRef::Text(t) => json!(std::str::from_utf8(t).unwrap()),
                    ValueRef::Blob(_) => panic!("no blobs expected"),
                };
                match name.as_str() {
                    "created_at" => times.0 = value.as_f64().unwrap(),
                    "deadline" => times.1 = value.as_f64().unwrap(),
                    "updated_at" => {}
                    "ended_at" => drop(fields.insert(name.clone(), json!(!value.is_null()))),
                    "injuries" | "cast_ids" | "voters" | "ballots" | "payload" | "data" => {
                        fields.insert(
                            name.clone(),
                            serde_json::from_str(value.as_str().unwrap()).unwrap(),
                        );
                    }
                    _ => drop(fields.insert(name.clone(), value)),
                }
            }
            if times.1 > 0.0 {
                fields.insert(
                    "hours".into(),
                    json!(((times.1 - times.0) / 3600.0).round() as i64),
                );
            }
            all.push(Json::Object(fields));
        }
        out.insert(table.clone(), Json::Array(all));
    }
    Json::Object(out)
}

fn fresh(name: &str) -> String {
    let path = format!("{DIR}/{name}");
    for end in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{path}{end}"));
    }
    path
}

fn games() -> Vec<Json> {
    let text = std::fs::read_to_string(format!("{DIR}/games.json"));
    serde_json::from_str(&text.expect("run python rust/parity/make_games.py first")).unwrap()
}

#[test]
fn games_match_python() {
    let games = games();
    assert!(games.len() >= 25);
    for (n, game) in games.iter().enumerate() {
        let path = fresh("rust.db"); // the last one stays, for Python to read
        let store = Store::open(&path).unwrap();
        for (i, step) in game["steps"].as_array().unwrap().iter().enumerate() {
            let (op, args) = (step[0].as_str().unwrap(), step[1].as_array().unwrap());
            let ours = run(&store, op, args)
                .unwrap_or_else(|e| panic!("game {n}, step {i}, {op} {args:?}: {e}"));
            assert_eq!(ours, step[2], "game {n}, step {i}, {op} {args:?}");
        }
        drop(store);
        let tables = game["tables"].as_object().unwrap();
        let ours = dump(&path, tables);
        for (table, rows) in tables {
            assert_eq!(&ours[table], rows, "game {n}, table {table}");
        }
    }
}

#[test]
fn opens_a_database_python_made() {
    let path = fresh("copy.db");
    std::fs::copy(format!("{DIR}/python.db"), &path).unwrap();
    let store = Store::open(&path).unwrap();
    let game = games().pop().unwrap();
    let tables = game["tables"].as_object().unwrap();
    for c in tables["characters"].as_array().unwrap() {
        let ours = store.character(c["id"].as_i64().unwrap()).unwrap().unwrap();
        assert_eq!(json!(ours.injuries), c["injuries"]);
        assert!(ours.sheet().is_ok());
    }
    for r in tables["rolls"].as_array().unwrap() {
        assert_eq!(
            store
                .roll(r["id"].as_i64().unwrap())
                .unwrap()
                .unwrap()
                .payload,
            r["payload"]
        );
    }
    drop(store);
    // Opening it changes nothing.
    assert_eq!(&dump(&path, tables), &game["tables"]);
}

#[test]
fn updates_a_database_from_before_animations() {
    let path = fresh("old.db");
    let old = rusqlite::Connection::open(&path).unwrap();
    old.execute_batch(
        "CREATE TABLE games (channel_id INTEGER PRIMARY KEY, guild_id INTEGER NOT NULL, sg_log_channel_id INTEGER, \
         vote_hours INTEGER NOT NULL DEFAULT 24, created_at REAL NOT NULL); INSERT INTO games VALUES (5, 1, NULL, 12, 0);",
    )
    .unwrap();
    drop(old);
    for _ in 0..2 {
        let game = Store::open(&path).unwrap().game(5).unwrap().unwrap();
        assert!(game.animate && game.vote_hours == 12);
    }
}

/// Written past each limit, only the newest stay, and other games and sessions aren't touched.
#[test]
fn background_records_have_limits() {
    let path = fresh("limits.db");
    let store = Store::open(&path).unwrap();
    let raw = rusqlite::Connection::open(&path).unwrap();
    raw.execute_batch("PRAGMA synchronous=OFF").unwrap();
    store.setup_game(1, 1, None).unwrap();
    store.setup_game(2, 1, None).unwrap();
    let one = store
        .start_session(10, 1, "canon", &[], None, false)
        .unwrap();
    let two = store
        .start_session(11, 1, "canon", &[], None, false)
        .unwrap();
    let other = store.add_event(2, "Another game", None, None).unwrap();
    store
        .set_momentum(two.id, 9, "another session", None)
        .unwrap();
    let kept = store.snapshot(&two).unwrap();
    let mut newest = (0, 0);
    for n in 0..KEEP_EVENTS + 50 {
        newest.0 = store.add_event(1, "event", None, None).unwrap();
        if n < KEEP_MOMENTUM + 50 {
            store
                .set_momentum(one.id, n % 2 + 20, "change", None)
                .unwrap();
        }
        if n < KEEP_SNAPSHOTS + 20 {
            newest.1 = store.snapshot(&one).unwrap();
        }
    }
    let count = |table: &str, column: &str, value: i64| -> i64 {
        let sql = format!("SELECT COUNT(*) FROM {table} WHERE {column}=?");
        raw.query_row(&sql, [value], |row| row.get(0)).unwrap()
    };
    assert_eq!(count("events", "game_channel_id", 1), KEEP_EVENTS);
    assert_eq!(count("momentum_log", "session_id", one.id), KEEP_MOMENTUM);
    assert_eq!(count("snapshots", "session_id", one.id), KEEP_SNAPSHOTS);
    assert_eq!(count("events", "game_channel_id", 2), 1);
    assert!(count("momentum_log", "session_id", two.id) >= 1);
    assert!(store.event(newest.0).unwrap().is_some() && store.event(other).unwrap().is_some());
    assert!(store.restore_snapshot(newest.1).unwrap().is_some());
    assert!(store.restore_snapshot(kept).unwrap().is_some());
}
