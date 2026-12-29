"""SQLite storage. One file holds every game, sheet, session, roll, and vote."""
from __future__ import annotations

import json
import time
from dataclasses import dataclass, field
from typing import Any

import aiosqlite

from . import momentum as M
from .sheet import Sheet, parse

# Records the bot keeps in the background. Each has a limit, so they can't fill the disk.
KEEP_EVENTS = 1_000  # per game: the log in /sg Settings
KEEP_MOMENTUM = 500  # per session: Momentum changes, for the Undo buttons
KEEP_SNAPSHOTS = 20  # per session: for undoing a reset

SCHEMA = """
CREATE TABLE IF NOT EXISTS games (
    channel_id INTEGER PRIMARY KEY,
    guild_id INTEGER NOT NULL,
    sg_log_channel_id INTEGER,
    vote_hours INTEGER NOT NULL DEFAULT 24,
    animate INTEGER NOT NULL DEFAULT 1,
    created_at REAL NOT NULL
);
CREATE TABLE IF NOT EXISTS characters (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    game_channel_id INTEGER NOT NULL,
    owner_id INTEGER,
    name TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'active',
    sheet_yaml TEXT NOT NULL,
    inspiration INTEGER NOT NULL DEFAULT 0,
    injuries TEXT NOT NULL DEFAULT '[]',
    taken_out INTEGER NOT NULL DEFAULT 0,
    away_until TEXT,
    created_at REAL NOT NULL,
    updated_at REAL NOT NULL
);
CREATE INDEX IF NOT EXISTS characters_game ON characters(game_channel_id);
CREATE TABLE IF NOT EXISTS sessions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    thread_id INTEGER NOT NULL,
    game_channel_id INTEGER NOT NULL,
    kind TEXT NOT NULL,
    active INTEGER NOT NULL DEFAULT 1,
    momentum INTEGER NOT NULL,
    start_momentum INTEGER NOT NULL,
    cast_ids TEXT NOT NULL DEFAULT '[]',
    pin_message_id INTEGER,
    created_at REAL NOT NULL,
    ended_at REAL
);
CREATE INDEX IF NOT EXISTS sessions_thread ON sessions(thread_id, active);
CREATE TABLE IF NOT EXISTS practice_state (
    session_id INTEGER NOT NULL,
    character_id INTEGER NOT NULL,
    inspiration INTEGER NOT NULL,
    injuries TEXT NOT NULL,
    taken_out INTEGER NOT NULL,
    PRIMARY KEY (session_id, character_id)
);
CREATE TABLE IF NOT EXISTS rolls (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    game_channel_id INTEGER,
    channel_id INTEGER NOT NULL,
    session_id INTEGER,
    character_id INTEGER,
    actor TEXT NOT NULL,
    user_id INTEGER NOT NULL,
    practice INTEGER NOT NULL DEFAULT 0,
    secret INTEGER NOT NULL DEFAULT 0,
    payload TEXT NOT NULL,
    message_id INTEGER,
    rerolled INTEGER NOT NULL DEFAULT 0,
    consolation_paid INTEGER NOT NULL DEFAULT 0,
    created_at REAL NOT NULL
);
CREATE INDEX IF NOT EXISTS rolls_character ON rolls(character_id);
CREATE TABLE IF NOT EXISTS votes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id INTEGER NOT NULL,
    roll_id INTEGER,
    requester_id INTEGER NOT NULL,
    character_id INTEGER,
    amount INTEGER NOT NULL,
    reason TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'open',
    voters TEXT NOT NULL DEFAULT '[]',
    ballots TEXT NOT NULL DEFAULT '{}',
    channel_id INTEGER,
    message_id INTEGER,
    created_at REAL NOT NULL,
    deadline REAL NOT NULL,
    reminded INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS votes_open ON votes(status);
CREATE TABLE IF NOT EXISTS requests (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    game_channel_id INTEGER NOT NULL,
    channel_id INTEGER NOT NULL,
    character_id INTEGER NOT NULL,
    pool TEXT NOT NULL,
    difficulty INTEGER NOT NULL DEFAULT 1,
    complication INTEGER NOT NULL DEFAULT 0,
    hidden INTEGER NOT NULL DEFAULT 0,
    note TEXT NOT NULL DEFAULT '',
    opposed_name TEXT,
    opposed_pool INTEGER,
    used INTEGER NOT NULL DEFAULT 0,
    created_at REAL NOT NULL
);
CREATE TABLE IF NOT EXISTS momentum_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id INTEGER NOT NULL,
    delta INTEGER NOT NULL,
    reason TEXT NOT NULL,
    user_id INTEGER,
    undone INTEGER NOT NULL DEFAULT 0,
    created_at REAL NOT NULL
);
CREATE TABLE IF NOT EXISTS events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    game_channel_id INTEGER NOT NULL,
    channel_id INTEGER,
    character_id INTEGER,
    text TEXT NOT NULL,
    created_at REAL NOT NULL
);
CREATE INDEX IF NOT EXISTS events_game ON events(game_channel_id, id);
CREATE TABLE IF NOT EXISTS snapshots (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id INTEGER NOT NULL,
    data TEXT NOT NULL,
    used INTEGER NOT NULL DEFAULT 0,
    created_at REAL NOT NULL
);
"""

STATUSES = ["active", "away", "retired", "npc", "dead"]
COUNTED = {"active"}


def now() -> float:
    return time.time()


@dataclass
class Game:
    channel_id: int
    guild_id: int
    sg_log_channel_id: int | None
    vote_hours: int
    animate: bool = True


@dataclass
class Character:
    id: int
    game_channel_id: int
    owner_id: int | None
    name: str
    status: str
    sheet_yaml: str
    inspiration: int
    injuries: list[str]
    taken_out: bool
    away_until: str | None
    _sheet: Sheet | None = field(default=None, repr=False)

    @property
    def sheet(self) -> Sheet:
        if self._sheet is None:
            self._sheet = parse(self.sheet_yaml)
        return self._sheet

    @property
    def counted(self) -> bool:
        return self.status in COUNTED and self.owner_id is not None


@dataclass
class Session:
    id: int
    thread_id: int
    game_channel_id: int
    kind: str
    active: bool
    momentum: int
    start_momentum: int
    cast_ids: list[int]
    pin_message_id: int | None

    @property
    def practice(self) -> bool:
        return self.kind == "practice"


@dataclass
class Resources:
    """A character's current Inspiration and injuries, from the real record or a practice copy."""

    character_id: int
    inspiration: int
    injuries: list[str]
    taken_out: bool
    practice_session_id: int | None = None


@dataclass
class Vote:
    id: int
    session_id: int
    roll_id: int | None
    requester_id: int
    character_id: int | None
    amount: int
    reason: str
    status: str
    voters: list[int]
    ballots: dict[str, bool]
    channel_id: int | None
    message_id: int | None
    created_at: float
    deadline: float
    reminded: bool

    def missing(self) -> list[int]:
        return [v for v in self.voters if str(v) not in self.ballots]


class Store:
    def __init__(self, path: str):
        self.path = path
        self.db: aiosqlite.Connection | None = None

    async def open(self) -> None:
        self.db = await aiosqlite.connect(self.path)
        self.db.row_factory = aiosqlite.Row
        await self.db.execute("PRAGMA journal_mode=WAL")
        await self.db.executescript(SCHEMA)
        await self._migrate()
        await self.db.commit()

    async def _migrate(self) -> None:
        """Add columns that newer versions need to a database made by an older one."""
        added = {"games": [("animate", "INTEGER NOT NULL DEFAULT 1")]}
        for table, columns in added.items():
            have = {row["name"] for row in await self._all(f"PRAGMA table_info({table})")}
            for name, decl in columns:
                if name not in have:
                    await self.db.execute(f"ALTER TABLE {table} ADD COLUMN {name} {decl}")

    async def close(self) -> None:
        if self.db:
            await self.db.close()

    async def _one(self, sql: str, args: tuple = ()) -> aiosqlite.Row | None:
        async with self.db.execute(sql, args) as cur:
            return await cur.fetchone()

    async def _all(self, sql: str, args: tuple = ()) -> list[aiosqlite.Row]:
        async with self.db.execute(sql, args) as cur:
            return list(await cur.fetchall())

    async def _run(self, sql: str, args: tuple = ()) -> int:
        cur = await self.db.execute(sql, args)
        await self.db.commit()
        return cur.lastrowid

    # Games

    async def get_game(self, channel_id: int) -> Game | None:
        row = await self._one("SELECT * FROM games WHERE channel_id=?", (channel_id,))
        return Game(row["channel_id"], row["guild_id"], row["sg_log_channel_id"], row["vote_hours"],
                    bool(row["animate"])) if row else None

    async def setup_game(self, channel_id: int, guild_id: int, sg_log_channel_id: int | None) -> Game:
        await self._run(
            "INSERT INTO games(channel_id, guild_id, sg_log_channel_id, created_at) VALUES (?,?,?,?) "
            "ON CONFLICT(channel_id) DO UPDATE SET sg_log_channel_id=COALESCE(excluded.sg_log_channel_id, sg_log_channel_id)",
            (channel_id, guild_id, sg_log_channel_id, now()),
        )
        return await self.get_game(channel_id)

    async def set_vote_hours(self, channel_id: int, hours: int) -> None:
        await self._run("UPDATE games SET vote_hours=? WHERE channel_id=?", (hours, channel_id))

    async def set_animate(self, channel_id: int, on: bool) -> None:
        await self._run("UPDATE games SET animate=? WHERE channel_id=?", (int(on), channel_id))

    async def set_sg_log(self, channel_id: int, sg_log_channel_id: int | None) -> None:
        await self._run("UPDATE games SET sg_log_channel_id=? WHERE channel_id=?", (sg_log_channel_id, channel_id))

    # Events (the history in /sg Settings)

    async def add_event(self, game_channel_id: int, text: str, channel_id: int | None = None,
                        character_id: int | None = None) -> int:
        event_id = await self._run(
            "INSERT INTO events(game_channel_id, channel_id, character_id, text, created_at) VALUES (?,?,?,?,?)",
            (game_channel_id, channel_id, character_id, text, now()),
        )
        await self._keep_newest("events", "game_channel_id", game_channel_id, KEEP_EVENTS)
        return event_id

    async def _keep_newest(self, table: str, column: str, value: int, keep: int) -> None:
        """Delete the oldest rows past a limit. SQLite reuses the space for new ones."""
        await self._run(
            f"DELETE FROM {table} WHERE {column}=? AND id <= "
            f"(SELECT id FROM {table} WHERE {column}=? ORDER BY id DESC LIMIT 1 OFFSET ?)",
            (value, value, keep),
        )

    async def get_event(self, event_id: int) -> aiosqlite.Row | None:
        return await self._one("SELECT * FROM events WHERE id=?", (event_id,))

    async def events(self, game_channel_id: int, character_id: int | None = None, limit: int = 20) -> list[aiosqlite.Row]:
        if character_id is not None:
            return await self._all(
                "SELECT * FROM events WHERE game_channel_id=? AND character_id=? ORDER BY id DESC LIMIT ?",
                (game_channel_id, character_id, limit))
        return await self._all("SELECT * FROM events WHERE game_channel_id=? ORDER BY id DESC LIMIT ?",
                               (game_channel_id, limit))

    # Characters

    def _char(self, row) -> Character:
        return Character(
            row["id"], row["game_channel_id"], row["owner_id"], row["name"], row["status"],
            row["sheet_yaml"], row["inspiration"], json.loads(row["injuries"]), bool(row["taken_out"]),
            row["away_until"],
        )

    async def get_character(self, char_id: int) -> Character | None:
        row = await self._one("SELECT * FROM characters WHERE id=?", (char_id,))
        return self._char(row) if row else None

    async def characters(self, game_channel_id: int, statuses: list[str] | None = None) -> list[Character]:
        rows = await self._all("SELECT * FROM characters WHERE game_channel_id=? ORDER BY name", (game_channel_id,))
        chars = [self._char(r) for r in rows]
        return [c for c in chars if statuses is None or c.status in statuses]

    async def find_character(self, game_channel_id: int, name: str) -> Character | None:
        name = name.strip().lower()
        for c in await self.characters(game_channel_id):
            if c.name.lower() == name or c.sheet.roll_name.lower() == name or str(c.id) == name:
                return c
        return None

    async def owned(self, game_channel_id: int, owner_id: int) -> list[Character]:
        return [c for c in await self.characters(game_channel_id) if c.owner_id == owner_id]

    async def save_character(self, game_channel_id: int, owner_id: int | None, sheet: Sheet, sheet_yaml: str) -> tuple[Character, bool]:
        """Create a character, or replace the sheet of one with the same name and owner. Returns (character, replaced)."""
        for c in await self.characters(game_channel_id):
            if c.name.lower() == sheet.name.lower() and c.owner_id == owner_id:
                await self._run(
                    "UPDATE characters SET sheet_yaml=?, name=?, updated_at=? WHERE id=?",
                    (sheet_yaml, sheet.name, now(), c.id),
                )
                return await self.get_character(c.id), True
        status = "active" if owner_id is not None else "npc"
        char_id = await self._run(
            "INSERT INTO characters(game_channel_id, owner_id, name, status, sheet_yaml, inspiration, created_at, updated_at) "
            "VALUES (?,?,?,?,?,?,?,?)",
            (game_channel_id, owner_id, sheet.name, status, sheet_yaml, sheet.inspiration, now(), now()),
        )
        return await self.get_character(char_id), False

    async def update_sheet_yaml(self, char_id: int, sheet_yaml: str, name: str | None = None) -> None:
        """Replace a character's sheet. Current Inspiration, injuries, status, and history stay."""
        if name:
            await self._run("UPDATE characters SET sheet_yaml=?, name=?, updated_at=? WHERE id=?",
                            (sheet_yaml, name, now(), char_id))
        else:
            await self._run("UPDATE characters SET sheet_yaml=?, updated_at=? WHERE id=?", (sheet_yaml, now(), char_id))

    async def set_status(self, char_id: int, status: str, away_until: str | None = None) -> None:
        await self._run("UPDATE characters SET status=?, away_until=?, updated_at=? WHERE id=?", (status, away_until, now(), char_id))

    async def set_owner(self, char_id: int, owner_id: int | None) -> None:
        await self._run("UPDATE characters SET owner_id=?, updated_at=? WHERE id=?", (owner_id, now(), char_id))

    async def away_due(self, today: str) -> list[Character]:
        rows = await self._all("SELECT * FROM characters WHERE status='away' AND away_until IS NOT NULL AND away_until<=?", (today,))
        return [self._char(r) for r in rows]

    async def clear_away_reminder(self, char_id: int) -> None:
        await self._run("UPDATE characters SET away_until=NULL WHERE id=?", (char_id,))

    # Resources, with practice sessions kept apart from the real record

    async def resources(self, char: Character, session: Session | None) -> Resources:
        if session and session.practice:
            row = await self._one("SELECT * FROM practice_state WHERE session_id=? AND character_id=?", (session.id, char.id))
            if row is None:
                await self._run(
                    "INSERT INTO practice_state(session_id, character_id, inspiration, injuries, taken_out) VALUES (?,?,?,?,?)",
                    (session.id, char.id, char.inspiration, json.dumps(char.injuries), int(char.taken_out)),
                )
                return Resources(char.id, char.inspiration, list(char.injuries), char.taken_out, session.id)
            return Resources(char.id, row["inspiration"], json.loads(row["injuries"]), bool(row["taken_out"]), session.id)
        return Resources(char.id, char.inspiration, list(char.injuries), char.taken_out)

    async def save_resources(self, res: Resources) -> None:
        if res.practice_session_id is not None:
            await self._run(
                "UPDATE practice_state SET inspiration=?, injuries=?, taken_out=? WHERE session_id=? AND character_id=?",
                (res.inspiration, json.dumps(res.injuries), int(res.taken_out), res.practice_session_id, res.character_id),
            )
        else:
            await self._run(
                "UPDATE characters SET inspiration=?, injuries=?, taken_out=?, updated_at=? WHERE id=?",
                (res.inspiration, json.dumps(res.injuries), int(res.taken_out), now(), res.character_id),
            )

    # Sessions

    def _session(self, row) -> Session:
        return Session(
            row["id"], row["thread_id"], row["game_channel_id"], row["kind"], bool(row["active"]),
            row["momentum"], row["start_momentum"], json.loads(row["cast_ids"]), row["pin_message_id"],
        )

    async def active_session(self, thread_id: int) -> Session | None:
        row = await self._one("SELECT * FROM sessions WHERE thread_id=? AND active=1 ORDER BY id DESC LIMIT 1", (thread_id,))
        return self._session(row) if row else None

    async def get_session(self, session_id: int) -> Session | None:
        row = await self._one("SELECT * FROM sessions WHERE id=?", (session_id,))
        return self._session(row) if row else None

    async def counted_players(self, session: Session) -> int:
        owners = set()
        for cid in session.cast_ids:
            c = await self.get_character(cid)
            if c and c.counted:
                owners.add(c.owner_id)
        return len(owners)

    async def start_session(self, thread_id: int, game_channel_id: int, kind: str, cast_ids: list[int],
                            momentum: int | None = None, refill: bool = True) -> Session:
        """Start a session. `momentum` sets the current pool when joining a thread already in play,
        and `refill=False` keeps everyone's current Inspiration instead of refilling it."""
        sid = await self._run(
            "INSERT INTO sessions(thread_id, game_channel_id, kind, momentum, start_momentum, cast_ids, created_at) "
            "VALUES (?,?,?,?,?,?,?)",
            (thread_id, game_channel_id, kind, 0, 0, json.dumps(cast_ids), now()),
        )
        session = await self.get_session(sid)
        players = await self.counted_players(session)
        start = M.starting_pool(players)
        current = start if momentum is None else max(momentum, 0)
        await self._run("UPDATE sessions SET momentum=?, start_momentum=? WHERE id=?", (current, start, sid))
        if refill:
            await self.refill_inspiration(await self.get_session(sid))
        return await self.get_session(sid)

    async def end_session(self, session_id: int) -> None:
        await self._run("UPDATE sessions SET active=0, ended_at=? WHERE id=?", (now(), session_id))

    async def set_cast(self, session_id: int, cast_ids: list[int]) -> None:
        await self._run("UPDATE sessions SET cast_ids=? WHERE id=?", (json.dumps(cast_ids), session_id))

    async def set_pin(self, session_id: int, message_id: int | None) -> None:
        await self._run("UPDATE sessions SET pin_message_id=? WHERE id=?", (message_id, session_id))

    async def cast(self, session: Session) -> list[Character]:
        chars = []
        for cid in session.cast_ids:
            c = await self.get_character(cid)
            if c:
                chars.append(c)
        return chars

    async def refill_inspiration(self, session: Session) -> None:
        for c in await self.cast(session):
            res = await self.resources(c, session)
            res.inspiration = c.sheet.inspiration
            await self.save_resources(res)

    async def change_momentum(self, session: Session, delta: int, reason: str, user_id: int | None, cap_applies: bool = True) -> tuple[int, int]:
        """Add or remove Momentum. Returns (new pool, amount actually changed)."""
        session = await self.get_session(session.id)
        players = await self.counted_players(session)
        if delta > 0 and cap_applies:
            new = M.add(session.momentum, delta, players)
        else:
            new = max(session.momentum + delta, 0)
        changed = new - session.momentum
        await self._run("UPDATE sessions SET momentum=? WHERE id=?", (new, session.id))
        if changed:
            await self._run(
                "INSERT INTO momentum_log(session_id, delta, reason, user_id, created_at) VALUES (?,?,?,?,?)",
                (session.id, changed, reason, user_id, now()),
            )
            await self._keep_newest("momentum_log", "session_id", session.id, KEEP_MOMENTUM)
        return new, changed

    async def set_momentum(self, session: Session, value: int, reason: str, user_id: int | None) -> int:
        session = await self.get_session(session.id)
        return (await self.change_momentum(session, value - session.momentum, reason, user_id, cap_applies=False))[0]

    async def last_log(self, session_id: int) -> aiosqlite.Row | None:
        return await self._one("SELECT * FROM momentum_log WHERE session_id=? AND undone=0 ORDER BY id DESC LIMIT 1", (session_id,))

    async def get_log(self, log_id: int) -> aiosqlite.Row | None:
        return await self._one("SELECT * FROM momentum_log WHERE id=?", (log_id,))

    async def mark_log_undone(self, log_id: int) -> None:
        await self._run("UPDATE momentum_log SET undone=1 WHERE id=?", (log_id,))

    async def last_log_id(self, session_id: int) -> int | None:
        row = await self.last_log(session_id)
        return row["id"] if row else None

    # Snapshots for undoing a session reset

    async def snapshot(self, session: Session) -> int:
        chars = {}
        for c in await self.cast(session):
            res = await self.resources(c, session)
            chars[c.id] = res.inspiration
        data = {"momentum": session.momentum, "inspiration": chars}
        snap_id = await self._run("INSERT INTO snapshots(session_id, data, created_at) VALUES (?,?,?)", (session.id, json.dumps(data), now()))
        await self._keep_newest("snapshots", "session_id", session.id, KEEP_SNAPSHOTS)
        return snap_id

    async def restore_snapshot(self, snap_id: int) -> Session | None:
        row = await self._one("SELECT * FROM snapshots WHERE id=? AND used=0", (snap_id,))
        if not row:
            return None
        data = json.loads(row["data"])
        session = await self.get_session(row["session_id"])
        await self._run("UPDATE sessions SET momentum=? WHERE id=?", (data["momentum"], session.id))
        for cid, value in data["inspiration"].items():
            c = await self.get_character(int(cid))
            if c:
                res = await self.resources(c, session)
                res.inspiration = value
                await self.save_resources(res)
        await self._run("UPDATE snapshots SET used=1 WHERE id=?", (snap_id,))
        return await self.get_session(session.id)

    # Rolls

    async def add_roll(self, *, game_channel_id: int | None, channel_id: int, session: Session | None, character_id: int | None,
                       actor: str, user_id: int, secret: bool, payload: dict) -> int:
        return await self._run(
            "INSERT INTO rolls(game_channel_id, channel_id, session_id, character_id, actor, user_id, practice, secret, payload, created_at) "
            "VALUES (?,?,?,?,?,?,?,?,?,?)",
            (game_channel_id, channel_id, session.id if session else None, character_id, actor, user_id,
             int(bool(session and session.practice) or session is None), int(secret), json.dumps(payload), now()),
        )

    async def get_roll(self, roll_id: int) -> aiosqlite.Row | None:
        return await self._one("SELECT * FROM rolls WHERE id=?", (roll_id,))

    async def update_roll(self, roll_id: int, payload: dict | None = None, message_id: int | None = None,
                          rerolled: bool | None = None, consolation_paid: bool | None = None) -> None:
        sets, args = [], []
        if payload is not None:
            sets.append("payload=?"); args.append(json.dumps(payload))
        if message_id is not None:
            sets.append("message_id=?"); args.append(message_id)
        if rerolled is not None:
            sets.append("rerolled=?"); args.append(int(rerolled))
        if consolation_paid is not None:
            sets.append("consolation_paid=?"); args.append(int(consolation_paid))
        if sets:
            await self._run(f"UPDATE rolls SET {', '.join(sets)} WHERE id=?", (*args, roll_id))

    async def roll_history(self, character_id: int, include_practice: bool, limit: int = 15) -> list[aiosqlite.Row]:
        where = "" if include_practice else " AND practice=0"
        return await self._all(
            f"SELECT * FROM rolls WHERE character_id=? AND secret=0{where} ORDER BY id DESC LIMIT ?", (character_id, limit)
        )

    # Votes

    def _vote(self, row) -> Vote:
        return Vote(
            row["id"], row["session_id"], row["roll_id"], row["requester_id"], row["character_id"], row["amount"],
            row["reason"], row["status"], json.loads(row["voters"]), json.loads(row["ballots"]), row["channel_id"],
            row["message_id"], row["created_at"], row["deadline"], bool(row["reminded"]),
        )

    async def create_vote(self, *, session: Session, roll_id: int | None, requester_id: int, character_id: int | None,
                          amount: int, reason: str, voters: list[int], hours: int) -> Vote:
        vid = await self._run(
            "INSERT INTO votes(session_id, roll_id, requester_id, character_id, amount, reason, voters, created_at, deadline) "
            "VALUES (?,?,?,?,?,?,?,?,?)",
            (session.id, roll_id, requester_id, character_id, amount, reason, json.dumps(voters), now(), now() + hours * 3600),
        )
        return await self.get_vote(vid)

    async def get_vote(self, vote_id: int) -> Vote | None:
        row = await self._one("SELECT * FROM votes WHERE id=?", (vote_id,))
        return self._vote(row) if row else None

    async def vote_for_roll(self, roll_id: int) -> Vote | None:
        row = await self._one("SELECT * FROM votes WHERE roll_id=? ORDER BY id DESC LIMIT 1", (roll_id,))
        return self._vote(row) if row else None

    async def open_votes(self, session_id: int | None = None) -> list[Vote]:
        if session_id is None:
            rows = await self._all("SELECT * FROM votes WHERE status='open'")
        else:
            rows = await self._all("SELECT * FROM votes WHERE status='open' AND session_id=?", (session_id,))
        return [self._vote(r) for r in rows]

    async def cast_ballot(self, vote_id: int, user_id: int, approve: bool) -> Vote:
        vote = await self.get_vote(vote_id)
        vote.ballots[str(user_id)] = approve
        await self._run("UPDATE votes SET ballots=? WHERE id=?", (json.dumps(vote.ballots), vote_id))
        return await self.get_vote(vote_id)

    async def close_vote(self, vote_id: int, status: str) -> None:
        await self._run("UPDATE votes SET status=? WHERE id=? AND status='open'", (status, vote_id))

    async def set_vote_message(self, vote_id: int, channel_id: int, message_id: int) -> None:
        await self._run("UPDATE votes SET channel_id=?, message_id=? WHERE id=?", (channel_id, message_id, vote_id))

    async def mark_reminded(self, vote_id: int) -> None:
        await self._run("UPDATE votes SET reminded=1 WHERE id=?", (vote_id,))

    # Roll requests

    async def create_request(self, **fields: Any) -> int:
        fields["created_at"] = now()
        cols = ", ".join(fields)
        marks = ", ".join("?" for _ in fields)
        return await self._run(f"INSERT INTO requests({cols}) VALUES ({marks})", tuple(fields.values()))

    async def get_request(self, request_id: int) -> aiosqlite.Row | None:
        return await self._one("SELECT * FROM requests WHERE id=?", (request_id,))

    async def open_requests(self, channel_id: int) -> int:
        row = await self._one("SELECT COUNT(*) AS n FROM requests WHERE channel_id=? AND used=0", (channel_id,))
        return row["n"]

    async def use_request(self, request_id: int) -> None:
        await self._run("UPDATE requests SET used=1 WHERE id=?", (request_id,))
