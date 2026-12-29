-- The same tables as the Python version, so either one can open the other's database.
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
