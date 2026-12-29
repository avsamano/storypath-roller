"""Feed the same random clicks to the Python and Rust bots, and check that they do the same things.

Each bot talks to its own stand-in for Discord. After every click, both must have sent the same requests, and every
message must look the same. At the end, both databases must match.

Run from the repository root: python rust/parity/compare_bots.py [seed] [clicks]
"""

import asyncio
import json
import os
import random
import re
import shutil
import sqlite3
import sys
import traceback
from pathlib import Path

sys.path.insert(0, ".")
import discord  # noqa: E402
from aiohttp import web  # noqa: E402

from storypath_roller import animation, bot as B, dice, home, panels, sheet as S, ui  # noqa: E402
from storypath_roller.core import context as fresh_context  # noqa: E402
from storypath_roller.db import Store  # noqa: E402

SEED = int(sys.argv[1]) if len(sys.argv) > 1 else 1
CLICKS = int(sys.argv[2]) if len(sys.argv) > 2 else 400
OUT = Path("rust/target/parity/bots")
APP, GUILD, SG_ROLE = 900, 1, 50
GAME, QUIET_GAME, NO_GAME, LOG = 100, 101, 102, 103
THREAD, PRACTICE, NO_SESSION, QUIET_THREAD = 200, 201, 202, 203
PARENTS = {THREAD: GAME, PRACTICE: GAME, NO_SESSION: GAME, QUIET_THREAD: QUIET_GAME}
SG, ANA, BEA, CAL, STRANGER = 11, 12, 13, 14, 15
NAMES = {SG: "Storm", ANA: "Ana P", BEA: "Bea P", CAL: "Cal P", STRANGER: "Nobody"}
MANAGE_THREADS = str(1 << 34)
STAMP = "2026-01-01T00:00:00+00:00"
# IDs that both versions put on posted messages. Other IDs only need to work, not match.
SHARED_IDS = re.compile(r"sp:(vote|spend|reroll|bonus|req|undo|snap|archive|sgroll|sgnote):\d+")


RUNNING = []


class Pattern(random.Random):
    """The dice pattern in rust/examples/replay.rs."""

    state = 1

    def randint(self, a, b):
        self.state = (self.state * 1103515245 + 12345) & 0x7FFFFFFF
        return (self.state >> 16) % 10 + 1


def user(uid):
    return {"id": str(uid), "username": f"user{uid}", "global_name": NAMES.get(uid, "Bot"), "discriminator": "0", "avatar": None}


def channel(cid):
    if cid in PARENTS:
        return {"id": str(cid), "type": 11, "name": f"thread-{cid}", "guild_id": str(GUILD), "parent_id": str(PARENTS[cid]),
                "owner_id": str(SG), "message_count": 0, "member_count": 1,
                "thread_metadata": {"archived": False, "auto_archive_duration": 1440, "archive_timestamp": STAMP, "locked": False}}
    allow = [{"id": str(SG_ROLE), "type": 0, "allow": MANAGE_THREADS, "deny": "0"}] if cid in (GAME, QUIET_GAME, NO_GAME) else []
    return {"id": str(cid), "type": 0, "name": f"channel-{cid}", "guild_id": str(GUILD), "position": cid, "parent_id": None,
            "permission_overwrites": [{"id": str(GUILD), "type": 0, "allow": "0", "deny": "0"}, *allow]}


GUILD_DATA = {
    "id": str(GUILD), "name": "Test", "owner_id": str(SG), "member_count": 5, "large": False, "unavailable": False,
    "roles": [{"id": str(r), "name": f"role{r}", "permissions": "0", "position": 0, "color": 0, "hoist": False,
               "managed": False, "mentionable": False, "flags": 0} for r in (GUILD, SG_ROLE)],
    "channels": [channel(c) for c in (GAME, QUIET_GAME, NO_GAME, LOG)], "threads": [channel(c) for c in PARENTS],
    "members": [], "emojis": [], "stickers": [], "features": [], "presences": [], "voice_states": [],
}


class Server:
    """Enough of Discord for a bot to work, with a record of what it was asked to do."""

    def __init__(self):
        self.messages, self.answers, self.log, self.forms = {}, {}, [], {}
        self.next_id = 10_000
        self.last = {False: 20_000, True: 500_000}

    async def start(self):
        app = web.Application(client_max_size=50_000_000)
        app.router.add_route("*", "/api/v10/{path:.*}", self.handle)
        app.router.add_get("/", self.gateway)
        app.router.add_get("/files/{n}", self.file)
        self.runner = web.AppRunner(app, shutdown_timeout=0.1)
        await self.runner.setup()
        site = web.TCPSite(self.runner, "127.0.0.1", 0)
        await site.start()
        self.address = "127.0.0.1:%d" % site._server.sockets[0].getsockname()[1]

    async def file(self, request):
        return web.Response(body=FILES[int(request.match_info["n"])])

    def post(self, cid, body, owner=None):
        """Private messages are numbered apart, so answering a click sooner doesn't change the numbers on posts."""
        self.last[bool(owner)] += 1
        mid = self.last[bool(owner)]
        self.messages[mid] = {"channel": cid, "owner": owner}
        self.apply(mid, body)
        return mid

    def apply(self, mid, body):
        """A part that's missing stays as it was. One that's null or empty is cleared."""
        msg = self.messages[mid]
        for key in ("content", "embeds", "components", "attachments"):
            if key in body:
                msg[key] = body[key]

    def shown(self, mid):
        msg = self.messages[mid]
        return {"id": str(mid), "channel_id": str(msg["channel"]), "author": user(APP), "content": msg.get("content") or "",
                "embeds": [], "attachments": [], "components": msg.get("components") or [], "timestamp": STAMP, "edited_timestamp": None,
                "tts": False, "mention_everyone": False, "mentions": [], "mention_roles": [], "pinned": False, "type": 0,
                "flags": 64 if msg["owner"] else 0}

    async def handle(self, request):
        path, method = request.match_info["path"], request.method
        body = {}
        if request.content_type.startswith("multipart/"):
            async for part in await request.multipart():
                if part.name == "payload_json":
                    body = json.loads(await part.text())
                else:
                    assert part.name == "files[0]" and await part.read()
        elif request.can_read_body:
            body = await request.json()
        reply = self.route(method, path.split("/"), body)
        if reply is None:
            return web.Response(status=204)
        return web.Response(body=json.dumps(reply).encode(), headers={"Content-Type": "application/json"})

    def route(self, method, path, body):
        match method, path:
            case "GET", ["users", "@me"]:
                return user(APP) | {"bot": True}
            case "GET", ["applications", "@me"] | ["oauth2", "applications", "@me"]:
                return {"id": str(APP), "name": "Test", "description": "", "icon": None, "bot_public": True,
                        "bot_require_code_grant": False, "verify_key": "", "flags": 0, "summary": "", "owner": user(SG)}
            case "PUT", ["applications", _, "commands"]:
                self.commands = {c["name"]: c["description"] for c in body}
                return []
            case "GET", ["channels", cid]:
                return channel(int(cid))
            case "PATCH", ["channels", cid]:
                self.log.append(f"change channel {cid} {body}")
                return channel(int(cid))
            case "POST", ["channels", cid, "messages"]:
                mid = self.post(int(cid), body)
                mentions = body.get("allowed_mentions", {})
                reply_to = (body.get("message_reference") or {}).get("message_id")
                self.log.append(f"post {mid} in {cid}, notify {sorted(mentions.get('parse', []))}, reply to {reply_to}")
                return self.shown(mid)
            case "PATCH", ["channels", _, "messages", mid]:
                if int(mid) not in self.messages:
                    raise web.HTTPNotFound(text='{"code": 10008, "message": "Unknown Message"}', content_type="application/json")
                self.apply(int(mid), body)
                self.log.append(f"edit {mid}")
                return self.shown(int(mid))
            case "PUT", ["channels", _, "pins", mid] | ["channels", _, "messages", "pins", mid]:
                self.log.append(f"pin {mid}")
                return None
            case "POST", ["interactions", iid, token, "callback"]:
                return self.callback(iid, token, body)
            case "PATCH", ["webhooks", _, token, "messages", "@original"]:
                mid = self.answers[token]["message"]
                self.apply(mid, body)
                self.log.append(f"edit private {mid}")
                return self.shown(mid)
            case "POST", ["webhooks", _, token]:
                answer = self.answers[token]
                assert body["flags"] == 64
                mid = self.post(answer["channel"], body, owner=answer["user"])
                self.log.append(f"tell {answer['user']} {mid}")
                return self.shown(mid)
        raise AssertionError(f"{method} {path}")

    def callback(self, iid, token, body):
        answer, data = self.answers[token], body.get("data") or {}
        assert not answer.get("done"), "answered twice"
        answer["done"] = True
        kind = body["type"]
        if kind == 4:
            assert data["flags"] == 64, "every direct answer is private"
            answer["message"] = self.post(answer["channel"], data, owner=answer["user"])
        elif kind == 7:
            self.apply(answer["message"], data)
        elif kind == 9:
            self.forms[answer["user"]] = (data, answer["message"], answer["channel"])
        self.log.append(f"answer {kind} on {answer['message']}")
        resource = {"type": kind}
        if kind in (4, 7):
            resource["message"] = self.shown(answer["message"])
        return {"interaction": {"id": iid, "type": 2, "response_message_id": str(answer["message"] or 0),
                                "response_message_loading": False, "response_message_ephemeral": True}, "resource": resource}

    async def gateway(self, request):
        """Accept a connection, say hello, and send one /help."""
        ws = web.WebSocketResponse()
        await ws.prepare(request)
        await ws.send_json({"op": 10, "s": None, "t": None, "d": {"heartbeat_interval": 40_000}})
        seq = 0
        async for packet in ws:
            data = json.loads(packet.data)
            if data["op"] == 1:
                await ws.send_json({"op": 11, "s": None, "t": None, "d": None})
            elif data["op"] == 2:
                events = [("READY", {"v": 10, "user": user(APP), "guilds": [{"id": str(GUILD), "unavailable": True}],
                                     "session_id": "x", "resume_gateway_url": f"ws://{self.address}",
                                     "application": {"id": str(APP), "flags": 0}}),
                          ("GUILD_CREATE", GUILD_DATA), ("INTERACTION_CREATE", self.interaction(ANA, GAME, 2, {"name": "help"}))]
                for name, event in events:
                    seq += 1
                    await ws.send_json({"op": 0, "s": seq, "t": name, "d": event})
        return ws

    def interaction(self, uid, cid, kind, data, message=None):
        self.next_id += 1
        iid, token = self.next_id, f"token{self.next_id}"
        self.answers[token] = {"user": uid, "channel": cid, "message": message}
        out = {
            "id": str(iid), "application_id": str(APP), "type": kind, "token": token, "version": 1, "guild_id": str(GUILD),
            "guild": {"id": str(GUILD), "locale": "en-US", "features": []}, "channel": channel(cid), "channel_id": str(cid),
            "member": {"user": user(uid), "nick": None, "roles": [str(SG_ROLE)] if uid == SG else [], "permissions": "0",
                       "joined_at": STAMP, "deaf": False, "mute": False, "flags": 0},
            "app_permissions": "0", "locale": "en-US", "guild_locale": "en-US", "entitlements": [], "context": 0,
            "authorizing_integration_owners": {}, "attachment_size_limit": 10_000_000, "data": data,
        }
        if message:
            out["message"] = self.shown(message)
        return out


# Looking at messages

def parts(components):
    return [[tidy(c) for c in row["components"]] for row in components or []]


def tidy(c):
    """One button or menu as a person would see it, plus its ID when both versions share it."""
    found = SHARED_IDS.match(c["custom_id"])
    out = {"id": found and found[0], "kind": c["type"], "label": c.get("label"), "style": c.get("style"), "off": bool(c.get("disabled")),
           "emoji": (c.get("emoji") or {}).get("name"), "text": c.get("placeholder")}
    if c["type"] != 2:
        out |= {"min": c.get("min_values", 1), "max": c.get("max_values", 1), "channels": c.get("channel_types"),
                "options": [(o["label"], o.get("description"), bool(o.get("default"))) for o in c.get("options", [])]}
        if out["text"] == "Switch character":  # Rust keeps this in order after an import too
            out["options"].sort()
    return out


def words(text):
    """Leave out small differences: the bots run a moment apart, and list who approved a vote in another order."""
    text = re.sub(r"<t:\d+", "<t:", text or "")
    text = re.sub(r"near line \d+", "near line N", text)  # they blame a different line for some broken files
    return re.sub(r"(?<=Approved: ).*", lambda m: ", ".join(sorted(m[0].split(", "))), text)


def look(msg):
    embeds = [{"title": e.get("title"), "text": words(e.get("description")), "color": e.get("color"),
               "fields": [(f["name"], f["value"], f.get("inline", False)) for f in e.get("fields", [])],
               "footer": (e.get("footer") or {}).get("text"), "picture": (e.get("thumbnail") or {}).get("url")}
              for e in msg.get("embeds") or []]
    return {"channel": msg["channel"], "owner": msg["owner"], "text": words(msg.get("content")), "embeds": embeds,
            "rows": parts(msg.get("components")), "files": [a.get("filename") for a in msg.get("attachments") or []]}


def inputs(form):
    """The text boxes in a form, with the words around each."""
    out = []
    for part in form["components"]:
        if part["type"] == 10:
            continue
        inner = part.get("component") or part["components"][0]
        out.append((inner, part.get("label") or inner.get("label"), part.get("description")))
    return out


def form_look(form):
    text = [c["content"] for c in form["components"] if c["type"] == 10]
    boxes = [{"kind": i["type"], "label": label, "about": about, "value": i.get("value"), "hint": i.get("placeholder"), "max": i.get("max_length"),
              "required": i.get("required", True)} for i, label, about in inputs(form)]
    return {"title": form["title"], "text": text, "boxes": boxes}


# The two bots

class PythonBot:
    async def start(self, db):
        self.server = Server()
        await self.server.start()
        discord.http.Route.BASE = f"http://{self.server.address}/api/v10"
        self.bot = B.RollerBot(str(db))
        await self.bot.login("test")
        self.bot._connection._add_guild_from_data(json.loads(json.dumps(GUILD_DATA)))

    async def do(self, make):
        before = asyncio.all_tasks()
        make = make(self.server)
        if make.get("chores"):
            await self.bot.housekeeping.coro(self.bot)
        elif "event" not in make:
            self.bot._connection.parse_interaction_create(make)
        while True:
            await asyncio.sleep(0)
            busy = [t for t in asyncio.all_tasks() - before if not any(
                n in t.get_coro().__qualname__ for n in ("RequestHandler", "timeout_task", "PythonBot", "main"))]
            if not busy:
                return
            if os.environ.get("DEBUG"):
                print([t.get_coro().__qualname__ for t in busy], flush=True)
            await asyncio.wait(busy, timeout=0.05)

    async def stop(self):
        await self.bot.close()


class RustBot:
    async def start(self, db):
        self.server = Server()
        await self.server.start()
        self.run = await asyncio.create_subprocess_exec(
            "rust/target/release/examples/replay", str(db), self.server.address, stdin=asyncio.subprocess.PIPE,
            stdout=asyncio.subprocess.PIPE)
        RUNNING.append(self.run)
        await self.done()
        await self.do(lambda _: {"event": "GUILD_CREATE", "data": GUILD_DATA})

    async def done(self):
        line = await asyncio.wait_for(self.run.stdout.readline(), 30)
        assert line == b"done\n", "the Rust bot stopped"

    async def do(self, make):
        self.run.stdin.write(json.dumps(make(self.server)).encode() + b"\n")
        await self.run.stdin.drain()
        await self.done()

    async def stop(self):
        self.run.stdin.close()
        await self.run.wait()


def first_bonus_page():
    """Python stays on the same page of bonuses when the Skill changes. Rust goes back to the first."""
    rebuild = ui.RollPanel.rebuild

    def run(self):
        if self.__dict__.setdefault("last_skill", self.state.skill) != self.state.skill:
            self.state.bonus_page = 0
        self.last_skill = self.state.skill
        rebuild(self)
    ui.RollPanel.rebuild = run


def refresh_first(panel, *names):
    """These Python screens act on the session and settings from when they were shown. Rust reads the current ones, so
    give Python the current ones too."""
    def wrap(method):
        async def run(self, interaction, *args):
            self.ctx = await fresh_context(interaction)
            return await method(self, interaction, *args)
        return run

    for name in names:
        setattr(panel, name, wrap(getattr(panel, name)))
    if hasattr(panel, "act") and panel is home.CharacterPanel:
        act = panel.act

        def fresh_act(self, action, done_screen=None):
            async def run(interaction):
                self.ctx = await fresh_context(interaction)
                if self.char:  # Set Inspiration would save an old copy
                    self.char = await self.ctx.store.get_character(self.char.id)
                await act(self, action, done_screen)(interaction)
            return run
        panel.act = fresh_act


# The game they play

BASE = Path("examples/mara.yaml").read_text()


def character(name, **changes):
    text = BASE.replace("name: Mara Okafor", f"name: {name}").replace("short_name: Mara", f"short_name: {name.split()[0]}")
    for old, new in changes.items():
        assert old in text, old
        text = text.replace(old, new)
    return text


async def set_up(path):
    store = Store(str(path))
    await store.open()
    for cid in (GAME, QUIET_GAME):
        await store.setup_game(cid, GUILD, LOG)
    await store.set_animate(QUIET_GAME, False)
    many = "edges:\n" + "".join(f"  - name: Edge {n}\n    dots: 1\n    enhancement: {n % 3 + 1}\n" for n in range(40))
    people = [
        (GAME, ANA, character("Ana One", **{"larceny: 3": "larceny: 5"}), "active", []),
        (GAME, BEA, character("Bea Two", **{"edges:\n": many, "tier: Talent": "tier: Nova"}), "active", ["bruised", "injured"]),
        (GAME, CAL, character("Cal Three", **{'image: ""': "image: https://example.com/cal.png"}), "active", ["maimed"]),
        (GAME, CAL, character("Cee Four", **{"cunning: 3": "cunning: 1"}), "active", []),
        (GAME, None, character("Guard Five"), "npc", ["bruised"]),
        (QUIET_GAME, ANA, character("Dee Six"), "active", []),
        (QUIET_GAME, BEA, character("Eve Seven"), "active", []),
    ]
    ids = []
    for game, owner, text, status, injuries in people:
        if "Cee" in text:  # one with no saved setups
            text = re.sub(r"(?s)\nquick_rolls:.*?\nnotes:", "\nnotes:", text)
        c, _ = await store.save_character(game, owner, S.parse(text), text)
        await store.set_status(c.id, status)
        if injuries:
            res = await store.resources(c, None)
            res.injuries = injuries
            await store.save_resources(res)
        ids.append(c.id)
    one = await store.start_session(THREAD, GAME, "canon", ids[:3])
    await store.start_session(PRACTICE, GAME, "practice", ids[:4])
    await store.start_session(QUIET_THREAD, QUIET_GAME, "canon", ids[5:])
    posts = []

    def post(label, ident, cid):
        posts.append((cid, {"content": f"{label} post", "components": [{"type": 1, "components": [
            {"type": 2, "custom_id": ident, "label": label, "style": 3}]}]}))

    for n in range(24):
        cid = [THREAD, PRACTICE, GAME, QUIET_THREAD][n % 4]
        mine = ids[5:] if cid == QUIET_THREAD else ids[:5]
        qid = await store.create_request(
            game_channel_id=PARENTS.get(cid, cid), channel_id=cid, character_id=mine[n % len(mine)],
            pool=["Cunning + Larceny", "Presence + Persuasion", "Might + The Fixer", "Dexterity + Aim"][n // 2 % 4], difficulty=n % 4,
            complication=n % 3, hidden=int(n % 3 == 0), note=["", "Sneak past"][n % 2], opposed_name="Guard" if n % 5 == 0 else None,
            opposed_pool=6 if n % 5 == 0 else None)
        post("Roll", f"sp:req:{qid}", cid)
    for n in range(4):
        await store.change_momentum(one, 1, f"because {n}", SG)
        post("Undo (SG)", f"sp:undo:{await store.last_log_id(one.id)}", THREAD)
        post("Undo reset (SG)", f"sp:snap:{await store.snapshot(one)}", THREAD)
        post("SG", f"sp:sgnote:{await store.add_event(GAME, f'secret {n}')}", THREAD)
    post("Archive thread", f"sp:archive:{NO_SESSION}", NO_SESSION)
    post("Old", "sp:undo:99999", THREAD)
    post("Old", "sp:snap:99999", THREAD)
    post("Old", "sp:sgnote:99999", THREAD)
    await store.close()
    return posts


def without_blanks(value):
    """Leaving a field out means the same as null."""
    return {k: v for k, v in value.items() if v is not None} if isinstance(value, dict) else value


def dump(path):
    db = sqlite3.connect(path)
    db.row_factory = sqlite3.Row
    out = {}
    for (table,) in db.execute("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'").fetchall():
        rows = []
        for row in db.execute(f"SELECT * FROM {table}"):
            row = {k: v for k, v in dict(row).items() if k not in ("created_at", "updated_at", "ended_at", "deadline")}
            for key, value in row.items():
                if key in ("payload", "data", "cast_ids", "voters", "ballots", "injuries"):
                    row[key] = without_blanks(json.loads(value))
                elif table == "events" and key == "channel_id":  # none means the game's own channel
                    row[key] = value or row["game_channel_id"]
                elif key == "sheet_yaml":  # Rust keeps more of the file's own layout, so compare what it says
                    row[key] = S.parse(value).raw
            rows.append(row)
        out[table] = rows
    db.close()
    return out


def files():
    """Sheets people might upload, good and bad."""
    good = [character(name) for name in ("New One", "Ana One", "Bea Two", "Extra Person", "Guard Five", "Zed: the 2nd")]
    odd = character("Plain Jane").split("\nedges:")[0] + "\nedges:\n  - name: Iron Will\n  - name: 7\n    dots: 2\n"
    bad = ["name: [", "just words", "name: X\nattributes: {might: 99}\n", "", "a: 1\n" * 30_000]
    return [text.encode() for text in [*good, "\ufeff" + good[0], odd, *bad]] + [b"\xff\xfe\x00bad"]


# Picking what to click

rng = random.Random(SEED)
WORDS = ["Keen Sense", "Ana's plan", "no", "Pick a lock", "x" * 300, "A: b #c", "*bold*", "Tío"]
NUMBERS = ["", "1", "2", "3", "5", "+2", "0", "12", "40", "99", "-1", "ab"]


SEEN = {}


def plain(label):
    return re.sub(r"\d+", "N", label or "")


def pick(server):
    """Something a person could click now, as a description that works for either bot."""
    # Even seeds are mostly the SG, who has the most screens.
    uid = SG if SEED % 2 == 0 and rng.random() < 0.7 else rng.choice([SG, ANA, ANA, BEA, BEA, CAL, CAL, STRANGER])
    if uid in server.forms and rng.random() < 0.85:
        typed = []
        for box, label, _ in inputs(server.forms[uid][0]):
            if box["type"] == 19:
                typed.append(rng.choice([*range(len(FILES)), *range(8)]))
                continue
            number = box.get("max_length", 99) <= 2
            text = rng.choice(NUMBERS if number else WORDS)[: box.get("max_length", 99)]
            if box.get("max_length") == 10:
                text = rng.choice(["", "2026-12-28", "2027-02-31", "soon", "2027-1-5"])
            if number and rng.random() < 0.6:
                text = "4"
            typed.append(text or ("1" if box.get("required", True) else ""))
        return ("form", uid, typed)
    if rng.random() < 0.02:
        return ("chores", uid)
    if rng.random() < 0.08:
        return ("command", uid, rng.choice([GAME, THREAD, THREAD, PRACTICE, NO_SESSION, QUIET_THREAD, NO_GAME]),
                "help" if rng.random() < 0.02 else rng.choice(["sg", "sg", "roll", "character"] if uid == SG else COMMANDS))
    spots = []
    for mid, msg in server.messages.items():
        if msg["owner"] not in (None, uid):
            continue
        for r, row in enumerate(msg.get("components") or []):
            for c, part in enumerate(row["components"]):
                if not part.get("disabled"):
                    # Private panels, and newer posts, get most of the clicks. Cancel ends a panel, so it's rarer.
                    weight = (40 if msg["owner"] else 1) * (3 if mid > server.last[bool(msg["owner"])] - 8 else 0.3)
                    if part.get("label") in ("Cancel", "SG"):
                        weight *= 0.2
                    if part.get("label") == "Roll" and (msg["owner"] or SEED % 2):
                        weight *= 8
                    if part.get("label") in ("End Session", "Confirm Reset"):
                        weight *= 0.3
                    # Buttons that haven't been pressed much go first, to reach every corner.
                    weight /= 1 + SEEN.get(plain(part.get("label") or part.get("placeholder")), 0)
                    spots.append((weight, mid, r, c))
    if not spots:
        return ("command", uid, THREAD, "roll")
    _, mid, r, c = rng.choices(spots, [s[0] for s in spots])[0]
    part = server.messages[mid]["components"][r]["components"][c]
    picked = []
    if part["type"] == 3:
        count = rng.randint(part.get("min_values", 1), min(part.get("max_values", 1), 4))
        picked = sorted(rng.sample(range(len(part["options"])), count))
    elif part["type"] == 5:
        picked = rng.sample([SG, ANA, BEA, CAL, STRANGER], rng.randint(part.get("min_values", 1), 1))
    elif part["type"] == 8:
        picked = [rng.choice([LOG, LOG, GAME])]
    return ("press", uid, mid, r, c, picked)


def build(action, server):
    if action[0] in ("command", "press"):
        server.forms.pop(action[1], None)  # a form covers the screen, so clicking anything else means it was closed
    match action:
        case ("chores", _):
            return {"chores": True}
        case ("command", uid, cid, name):
            return server.interaction(uid, cid, 2, {"id": "1", "name": name, "type": 1})
        case ("form", uid, typed):
            form, mid, cid = server.forms.pop(uid)
            boxes, dropped = [], {}
            for n, ((box, _, _), value) in enumerate(zip(inputs(form), typed)):
                part = {"type": box["type"], "id": n + 50, "custom_id": box["custom_id"]}
                if box["type"] == 19:
                    part["values"] = ["777"]
                    url = f"http://{server.address}/files/{value}"
                    dropped["777"] = {"id": "777", "filename": "sheet.yaml", "size": len(FILES[value]), "url": url,
                                      "proxy_url": url, "content_type": "text/plain"}
                else:
                    part["value"] = value
                boxes.append({"type": 18, "id": n, "component": part})
            data = {"custom_id": form["custom_id"], "components": boxes, "resolved": {"attachments": dropped}}
            return server.interaction(uid, cid, 5, data, mid)
        case ("press", uid, mid, r, c, picked):
            msg = server.messages[mid]
            part = msg["components"][r]["components"][c]
            data = {"custom_id": part["custom_id"], "component_type": part["type"]}
            if part["type"] == 3:
                data["values"] = [part["options"][i]["value"] for i in picked]
            elif part["type"] == 5:
                member = {"roles": [], "joined_at": STAMP, "permissions": "0", "deaf": False, "mute": False, "flags": 0}
                data["values"] = [str(i) for i in picked]
                data["resolved"] = {"users": {str(i): user(i) for i in picked}, "members": {str(i): member for i in picked}}
            elif part["type"] == 8:
                data["values"] = [str(i) for i in picked]
                data["resolved"] = {"channels": {str(i): channel(i) | {"permissions": "0"} for i in picked}}
            return server.interaction(uid, msg["channel"], 3, data, mid)


FILES = files()
PROBLEM = "Something went wrong. The error is in the bot's log."
TYPED = ("Use an amount from 1 to 30.", "Use a number from 0 to 99.")
ENDED = "This thread's session has ended."
COMMANDS = ["roll", "character", "character", "sg"]


def compare(what, python, rust):
    if python != rust:
        lines = lambda x: json.dumps(x, indent=1, ensure_ascii=False, sort_keys=True, default=str).splitlines()  # noqa: E731
        import difflib

        diff = "\n".join(list(difflib.unified_diff(lines(python), lines(rust), "python", "rust", lineterm="", n=2))[:80])
        sys.exit(f"DIFFERENT: {what}\n{diff}")


async def gateway_check(db):
    """The Rust bot connects, logs in, answers a command, and stops cleanly."""
    server = Server()
    await server.start()
    run = await asyncio.create_subprocess_exec("rust/target/release/examples/replay", str(db), server.address,
                                               f"ws://{server.address}")
    RUNNING.append(run)
    for _ in range(100):
        await asyncio.sleep(0.1)
        if server.messages:
            break
    else:
        sys.exit("The Rust bot didn't answer a command that came through the gateway.")
    assert "four commands" in next(iter(server.messages.values()))["content"]
    run.terminate()
    assert await asyncio.wait_for(run.wait(), 10) == 0
    return server.commands


async def main():
    shutil.rmtree(OUT, ignore_errors=True)
    OUT.mkdir(parents=True)
    posts = await set_up(OUT / "python.db")
    shutil.copy(OUT / "python.db", OUT / "rust.db")
    shutil.copy(OUT / "python.db", OUT / "gateway.db")
    animation.render = lambda *a, animate="all", **k: (b"dice", "roll.png" if animate == "none" else "roll.gif")
    first_bonus_page()
    refresh_first(home.CharacterPanel, "_initiative", "_history")
    refresh_first(panels.InitiativePanel, "_roll")
    animation.render_initiative = lambda *a, **k: (b"dice", "roll.gif")
    dice._system_rng = Pattern()

    python, rust = PythonBot(), RustBot()
    await python.start(OUT / "python.db")
    await rust.start(OUT / "rust.db")
    compare("commands", python.server.commands, await gateway_check(OUT / "gateway.db"))
    for b in (python, rust):
        for cid, body in posts:
            b.server.post(cid, body)
    for n in range(CLICKS):
        action = pick(python.server)
        what = action[0]
        if what == "press":
            part = python.server.messages[action[2]]["components"][action[3]]["components"][action[4]]
            what = part.get("label") or part.get("placeholder")
        name = f"click {n}: {action} {what}"
        for b in (python, rust):
            b.server.log.clear()
        if action[0] == "chores" and rng.random() < 0.7:
            for path in ("python.db", "rust.db"):  # half the votes come due, and the rest are halfway there
                with sqlite3.connect(OUT / path) as db:
                    db.execute("UPDATE votes SET deadline=created_at-1 WHERE id%2=0 AND status='open'")
                    db.execute("UPDATE votes SET created_at=created_at-90000, deadline=created_at+30000 WHERE id%2=1 AND status='open' AND reminded=0")
        await python.do(lambda s: build(action, s))
        await rust.do(lambda s: build(action, s))
        # Answering the click sooner is fine, since Discord only waits 3 seconds. The rest has to be in order.
        logs = [sorted(b.server.log, key=lambda line: not line.startswith("answer")) for b in (python, rust)]
        compare(f"{name}: requests", *logs)
        for mid, msg in python.server.messages.items():
            # When a session ended after a panel opened, Python has no answer and Rust explains.
            # It also checks what was typed first.
            if msg.get("content") in (PROBLEM, *TYPED) and rust.server.messages[mid].get("content") == ENDED:
                msg["content"] = ENDED
            compare(f"{name}: message {mid}", look(python.server.messages[mid]), look(rust.server.messages[mid]))
        forms = [{u: form_look(f[0]) for u, f in b.server.forms.items()} for b in (python, rust)]
        compare(f"{name}: forms", *forms)
        SEEN[plain(what)] = SEEN.get(plain(what), 0) + 1
        if n % 100 == 99:
            compare(f"{name}: databases", dump(OUT / "python.db"), dump(OUT / "rust.db"))
    compare("databases", dump(OUT / "python.db"), dump(OUT / "rust.db"))
    await python.stop()
    await rust.stop()
    data = dump(OUT / "rust.db")
    print(f"Seed {SEED}: {CLICKS} clicks match. {len(data['rolls'])} rolls, {len(data['votes'])} votes, "
          f"{len(python.server.messages)} messages.")
    if os.environ.get("SHOW"):
        print("Clicks:", json.dumps(SEEN, ensure_ascii=False))
        print("Told:", json.dumps(sorted({m["content"] for m in rust.server.messages.values() if m["owner"] and m.get("content")})))


if __name__ == "__main__":
    # A failure leaves the Python bot's database thread open, which would keep this from ending.
    code = 1
    try:
        asyncio.run(main())
        code = 0
    except SystemExit as stop:
        print(stop.code)
    except Exception:
        traceback.print_exc()
    for run in RUNNING:
        if run.returncode is None:
            run.kill()
    sys.stdout.flush()
    sys.stderr.flush()
    os._exit(code)
