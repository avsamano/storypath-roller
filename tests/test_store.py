from pathlib import Path

import pytest

from storypath_roller import sheet as S
from storypath_roller.db import Store
from storypath_roller.permissions import Grant, decide

EXAMPLE = (Path(__file__).parent.parent / "examples" / "mara.yaml").read_text()
GAME = 100
THREAD = 200


@pytest.fixture
async def store(tmp_path):
    s = Store(str(tmp_path / "test.db"))
    await s.open()
    await s.setup_game(GAME, 1, 300)
    yield s
    await s.close()


async def add_char(store, owner, name):
    text = EXAMPLE.replace("Mara Okafor", name).replace("short_name: Mara", f"short_name: {name.split()[0]}")
    char, _ = await store.save_character(GAME, owner, S.parse(text), text)
    return char


async def test_session_momentum_counts_players(store):
    a = await add_char(store, 1, "Ana One")
    b = await add_char(store, 2, "Bea Two")
    npc = await add_char(store, None, "Npc Three")
    assert npc.status == "npc"
    session = await store.start_session(THREAD, GAME, "canon", [a.id, b.id, npc.id])
    assert session.momentum == 2 and session.start_momentum == 2
    new, changed = await store.change_momentum(session, 10, "test", None)
    assert new == 6 and changed == 4  # capped at 3 x 2 players


async def test_away_player_lowers_cap_without_cutting_pool(store):
    a = await add_char(store, 1, "Ana One")
    b = await add_char(store, 2, "Bea Two")
    session = await store.start_session(THREAD, GAME, "canon", [a.id, b.id])
    await store.set_momentum(session, 6, "test", None)
    await store.set_status(b.id, "away")
    new, changed = await store.change_momentum(session, 1, "test", None)
    assert new == 6 and changed == 0


async def test_practice_changes_stay_in_session(store):
    a = await add_char(store, 1, "Ana One")
    practice = await store.start_session(THREAD, GAME, "practice", [a.id])
    res = await store.resources(a, practice)
    res.inspiration = 0
    res.injuries = ["bruised"]
    await store.save_resources(res)
    real = await store.get_character(a.id)
    assert real.inspiration == 3 and real.injuries == []
    again = await store.resources(real, practice)
    assert again.inspiration == 0 and again.injuries == ["bruised"]


async def test_reimport_keeps_resources(store):
    a = await add_char(store, 1, "Ana One")
    res = await store.resources(a, None)
    res.injuries = ["injured"]
    await store.save_resources(res)
    b = await add_char(store, 1, "Ana One")
    assert b.id == a.id and b.injuries == ["injured"]


async def test_reset_snapshot_restores(store):
    a = await add_char(store, 1, "Ana One")
    session = await store.start_session(THREAD, GAME, "canon", [a.id])
    await store.set_momentum(session, 3, "test", None)
    snap = await store.snapshot(await store.get_session(session.id))
    await store.set_momentum(session, 1, "reset", None)
    restored = await store.restore_snapshot(snap)
    assert restored.momentum == 3
    assert await store.restore_snapshot(snap) is None  # only once


async def test_votes(store):
    a = await add_char(store, 1, "Ana One")
    session = await store.start_session(THREAD, GAME, "canon", [a.id])
    vote = await store.create_vote(session=session, roll_id=None, requester_id=1, character_id=a.id,
                                   amount=1, reason="x", voters=[2, 3], hours=24)
    vote = await store.cast_ballot(vote.id, 2, True)
    assert vote.missing() == [3]
    await store.close_vote(vote.id, "passed")
    assert (await store.get_vote(vote.id)).status == "passed"
    assert await store.open_votes() == []


def test_sg_decision():
    grants = [Grant(10, True, True), Grant(5, False, None)]
    assert decide(grants, 5, {10})
    assert not decide(grants, 5, set())
    assert not decide([Grant(10, True, True), Grant(5, False, False)], 5, {10})  # member deny wins
    assert decide([Grant(5, False, True)], 5, set())
    assert not decide([], 5, {10})


async def test_session_can_join_a_thread_in_play(store):
    a = await add_char(store, 1, "Ana One")
    b = await add_char(store, 2, "Bea Two")
    res = await store.resources(a, None)
    res.inspiration = 1
    await store.save_resources(res)
    session = await store.start_session(THREAD, GAME, "practice", [a.id, b.id], momentum=5, refill=False)
    assert session.momentum == 5 and session.start_momentum == 2
    fresh = await store.get_character(a.id)
    assert (await store.resources(fresh, session)).inspiration == 1


async def test_old_database_gets_new_columns(tmp_path):
    import aiosqlite

    path = str(tmp_path / "old.db")
    async with aiosqlite.connect(path) as db:
        await db.execute("CREATE TABLE games (channel_id INTEGER PRIMARY KEY, guild_id INTEGER NOT NULL, "
                         "sg_log_channel_id INTEGER, vote_hours INTEGER NOT NULL DEFAULT 24, created_at REAL NOT NULL)")
        await db.execute("INSERT INTO games VALUES (1, 2, 3, 24, 0)")
        await db.commit()
    store = Store(path)
    await store.open()
    game = await store.get_game(1)
    assert game.animate is True and game.sg_log_channel_id == 3
    await store.close()


async def test_background_records_have_limits(store, monkeypatch):
    """Written well past each limit, only the newest stay, and other games and sessions aren't touched."""
    from storypath_roller import db

    monkeypatch.setattr(db, "KEEP_EVENTS", 10)
    monkeypatch.setattr(db, "KEEP_MOMENTUM", 5)
    monkeypatch.setattr(db, "KEEP_SNAPSHOTS", 3)
    await store.setup_game(GAME + 1, 1, None)
    char = await add_char(store, 1, "Ana One")
    one = await store.start_session(THREAD, GAME, "canon", [char.id])
    two = await store.start_session(THREAD + 1, GAME, "canon", [char.id])
    other = await store.add_event(GAME + 1, "Another game")
    await store.change_momentum(two, 1, "another session", None)
    kept = await store.snapshot(two)
    for n in range(60):
        event = await store.add_event(GAME, f"event {n}")
        await store.change_momentum(one, 1 if n % 2 == 0 else -1, f"change {n}", None)
        snap = await store.snapshot(one)

    async def count(table):
        return (await store._one(f"SELECT COUNT(*) AS n FROM {table}"))["n"]

    assert await count("events") == 10 + 1
    assert await count("momentum_log") == 5 + 1
    assert await count("snapshots") == 3 + 1
    assert (await store.events(GAME))[0]["id"] == event and await store.get_event(other)
    assert await store.restore_snapshot(snap) and await store.restore_snapshot(kept)
