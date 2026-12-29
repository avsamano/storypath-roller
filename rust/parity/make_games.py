"""Play random games through the Python database code and record every result.

Run from the repository root:
  python rust/parity/make_games.py          record the games, and leave a database behind
  python rust/parity/make_games.py --check  read the database the Rust tests left behind
"""

import asyncio
import json
import random
import sys
from dataclasses import asdict
from pathlib import Path

sys.path.insert(0, ".")
from storypath_roller import sheet as S  # noqa: E402
from storypath_roller.db import Store  # noqa: E402

OUT = Path("rust/target/parity")
MARA = Path("examples/mara.yaml").read_text()
GAMES = [1580292241505779725, 200]
USERS = [1480292241505779001, 11, 12]
THREADS = [1590292241505779725, 301, 302]
TABLES = ["games", "characters", "sessions", "practice_state", "rolls", "votes", "requests", "momentum_log", "events", "snapshots"]


async def dump(store):
    """Every table, without times, and with JSON columns read."""
    out = {}
    for table in TABLES:
        rows = []
        for row in await store._all(f"SELECT * FROM {table} ORDER BY 1, 2"):
            row = dict(row)
            if "deadline" in row:
                row["hours"] = round((row["deadline"] - row["created_at"]) / 3600)
            for key in ("created_at", "updated_at", "deadline"):
                row.pop(key, None)
            if "ended_at" in row:
                row["ended_at"] = row["ended_at"] is not None
            for key in ("injuries", "cast_ids", "voters", "ballots", "payload", "data"):
                if key in row:
                    row[key] = json.loads(row[key])
            rows.append(row)
        out[table] = rows
    return out


def session(s):
    return None if s is None else asdict(s)


def person(c):
    if c is None:
        return None
    return {"id": c.id, "name": c.name, "status": c.status, "owner": c.owner_id, "inspiration": c.inspiration,
            "injuries": c.injuries, "taken_out": c.taken_out, "away_until": c.away_until, "counted": c.counted}


def vote(v):
    return None if v is None else {"id": v.id, "status": v.status, "ballots": v.ballots, "missing": v.missing(), "amount": v.amount,
                                   "reminded": v.reminded, "message": v.message_id, "reason": v.reason}


async def run(store, op, a):
    """Do one action. The Rust test has the same list."""
    if op == "setup_game":
        g = await store.setup_game(*a)
        return [g.sg_log_channel_id, g.vote_hours, g.animate]
    if op == "game_settings":
        await store.set_vote_hours(a[0], a[1])
        await store.set_animate(a[0], a[2])
        await store.set_sg_log(a[0], a[3])
        g = await store.get_game(a[0])
        return [g.sg_log_channel_id, g.vote_hours, g.animate]
    if op == "save_character":
        text = MARA.replace("Mara Okafor", a[2]).replace("short_name: Mara", f"short_name: {a[2].split()[0]}").replace("inspiration: 3", f"inspiration: {a[3]}")
        c, replaced = await store.save_character(a[0], a[1], S.parse(text), text)
        return [person(c), replaced]
    if op == "find":
        return person(await store.find_character(*a))
    if op == "characters":
        return [person(c) for c in await store.characters(a[0], a[1])] + [person(c) for c in await store.owned(a[0], a[2])]
    if op == "status":
        await store.set_status(*a)
        return person(await store.get_character(a[0]))
    if op == "owner":
        await store.set_owner(*a)
        return person(await store.get_character(a[0]))
    if op == "away":
        due = [person(c) for c in await store.away_due(a[0])]
        if due:
            await store.clear_away_reminder(due[0]["id"])
        return due
    if op == "start":
        return session(await store.start_session(a[0], a[1], a[2], a[3], a[4], a[5]))
    if op == "active":
        return session(await store.active_session(a[0]))
    if op == "resources":
        c, s = await store.get_character(a[0]), await store.get_session(a[1])
        if c is None or s is None:
            return None
        r = await store.resources(c, s)
        r.inspiration, r.injuries, r.taken_out = a[2], a[3], a[4]
        await store.save_resources(r)
        return asdict(await store.resources(await store.get_character(a[0]), s))
    s = await store.get_session(a[0])
    if s is None:
        return None
    if op == "momentum":
        return list(await store.change_momentum(s, a[1], a[2], a[3], a[4]))
    if op == "set_momentum":
        return await store.set_momentum(s, a[1], "set", a[2])
    if op == "undo":
        row = await store.last_log(s.id)
        if row is None:
            return None
        await store.mark_log_undone(row["id"])
        return [row["delta"], row["reason"], row["user_id"], bool((await store.get_log(row["id"]))["undone"])]
    if op == "end":
        await store.end_session(s.id)
        return session(await store.get_session(s.id))
    if op == "cast":
        await store.set_cast(s.id, a[1])
        await store.set_pin(s.id, a[2])
        s = await store.get_session(s.id)
        return [session(s), await store.counted_players(s)]
    if op == "refill":
        await store.refill_inspiration(s)
        return [person(c) for c in await store.cast(s)]
    if op == "snapshot":
        snap = await store.snapshot(s)
        await store.change_momentum(s, -2, "after", None)
        await store.refill_inspiration(s)
        restored = [session(await store.restore_snapshot(snap)), session(await store.restore_snapshot(snap))]
        return [snap, restored]
    if op == "roll":
        rid = await store.add_roll(game_channel_id=s.game_channel_id, channel_id=s.thread_id, session=s if a[1] else None, character_id=a[2],
                                   actor="Ana “A”", user_id=USERS[0], secret=a[3], payload=a[4])
        await store.update_roll(rid, payload=a[5], message_id=a[6], rerolled=a[7], consolation_paid=a[8])
        row = await store.get_roll(rid)
        history = [r["id"] for r in await store.roll_history(a[2], a[9], 4)]
        return [rid, json.loads(row["payload"]), bool(row["practice"]), bool(row["rerolled"]), row["message_id"], history]
    if op == "vote":
        v = await store.create_vote(session=s, roll_id=a[1], requester_id=USERS[1], character_id=None, amount=a[2], reason=a[3],
                                    voters=a[4], hours=a[5])
        out = [vote(v)]
        for user, yes in a[6]:
            out.append(vote(await store.cast_ballot(v.id, user, yes)))
        await store.set_vote_message(v.id, 5, 6)
        await store.mark_reminded(v.id)
        if a[7]:
            await store.close_vote(v.id, a[7])
            await store.close_vote(v.id, "ignored")
        return out + [vote(await store.vote_for_roll(a[1])), len(await store.open_votes()), len(await store.open_votes(s.id))]
    if op == "request":
        rid = await store.create_request(game_channel_id=s.game_channel_id, channel_id=s.thread_id, **a[1])
        if a[2]:
            await store.use_request(rid)
        row = await store.get_request(rid)
        return [rid, row["pool"], bool(row["hidden"]), bool(row["used"]), await store.open_requests(s.thread_id)]
    if op == "event":
        eid = await store.add_event(s.game_channel_id, a[1], s.thread_id, a[2])
        row = await store.get_event(eid)
        return [row["text"], [e["id"] for e in await store.events(s.game_channel_id, a[3], 5)]]
    raise ValueError(op)


def choose(rng):
    game, char, sid = rng.choice(GAMES), rng.randint(1, 9), rng.randint(1, 14)
    maybe = lambda value: rng.choice([None, value])  # noqa: E731
    payload = lambda: {"result": {"base": [[10, rng.randint(1, 9)]]}, "note": rng.choice(["", "é", "🎲"]), "n": None}  # noqa: E731
    injuries = rng.sample(["bruised", "injured", "injured", "maimed"], rng.randint(0, 3))
    return rng.choice([
        ("setup_game", [game, 1, maybe(77)]),
        ("game_settings", [game, rng.choice([1, 24, 48]), rng.random() < 0.5, maybe(88)]),
        ("save_character", [game, rng.choice([*USERS, None]), rng.choice(["Ana One", "Bea Two", "Émile Three", "ana one"]), rng.randint(0, 5)]),
        ("find", [game, rng.choice(["ana", " BEA two ", "émile", "3", "nobody"])]),
        ("characters", [game, rng.choice([None, ["active"], ["away", "npc"]]), rng.choice(USERS)]),
        ("status", [char, rng.choice(["active", "active", "away", "retired", "npc", "dead"]), maybe(rng.choice(["2026-01-05", "2026-02-01"]))]),
        ("owner", [char, rng.choice([*USERS, None])]),
        ("away", ["2026-01-20"]),
        ("start", [rng.choice(THREADS), game, rng.choice(["canon", "practice"]), rng.sample(range(1, 11), rng.randint(0, 5)), maybe(rng.randint(-2, 9)), rng.random() < 0.7]),
        ("active", [rng.choice(THREADS)]),
        ("resources", [char, sid, rng.randint(0, 4), injuries, rng.random() < 0.3]),
        ("resources", [char, sid, rng.randint(0, 4), injuries, rng.random() < 0.3]),
        ("momentum", [sid, rng.randint(-5, 8), "why", maybe(USERS[0]), rng.random() < 0.7]),
        ("momentum", [sid, rng.randint(-5, 8), "why", maybe(USERS[0]), rng.random() < 0.7]),
        ("set_momentum", [sid, rng.randint(-3, 12), None]),
        ("undo", [sid]), ("end", [sid]), ("refill", [sid]), ("snapshot", [sid]),
        ("cast", [sid, rng.sample(range(1, 11), rng.randint(0, 5)), maybe(1234)]),
        ("roll", [sid, rng.random() < 0.7, char, rng.random() < 0.2, payload(), rng.choice([None, payload()]), maybe(99),
                  rng.choice([None, True, False]), rng.choice([None, True]), rng.random() < 0.5]),
        ("vote", [sid, rng.randint(1, 5), rng.randint(1, 4), "It's “time”", rng.sample(USERS, rng.randint(1, 3)), rng.choice([1, 24]),
                  [[u, rng.random() < 0.6] for u in rng.sample(USERS, rng.randint(0, 3))], rng.choice([None, "passed", "rejected"])]),
        ("request", [sid, {"character_id": char, "pool": "Presence + Persuasion", "difficulty": rng.randint(0, 3), "complication": 1,
                           "hidden": rng.choice([0, 1]), "note": "hi", "opposed_name": maybe("Bouncer"), "opposed_pool": maybe(5)}, rng.random() < 0.5]),
        ("event", [sid, "Something happened", maybe(char), maybe(char)]),
    ])


async def record():
    OUT.mkdir(parents=True, exist_ok=True)
    games = []
    for seed in range(25):
        path = OUT / "python.db"
        for old in OUT.glob("python.db*"):
            old.unlink()
        rng = random.Random(seed)
        store = Store(str(path))
        await store.open()
        await store.db.execute("PRAGMA synchronous=OFF")
        steps = [("setup_game", [GAMES[0], 1, None]), ("setup_game", [GAMES[1], 1, 77])]
        steps += [choose(rng) for _ in range(200)]
        games.append({"steps": [[op, a, await run(store, op, a)] for op, a in steps], "tables": await dump(store)})
        await store.close()
    (OUT / "games.json").write_text(json.dumps(games))
    done = sum(s[2] is not None for g in games for s in g["steps"])
    print(f"{len(games)} games recorded, {done} actions with results")


async def check():
    """The last game, as the Rust version wrote it, has to read back the same here."""
    store = Store(str(OUT / "rust.db"))
    await store.open()
    try:
        game = json.loads((OUT / "games.json").read_text())[-1]
        assert json.loads(json.dumps(await dump(store))) == game["tables"], "the tables differ"
        for thread in THREADS:
            await store.active_session(thread)
        for c in await store.characters(GAMES[0]) + await store.characters(GAMES[1]):
            assert c.sheet.roll_name
        await store.open_votes()
    finally:
        await store.close()
    print("Python reads the Rust database")


asyncio.run(check() if "--check" in sys.argv else record())
