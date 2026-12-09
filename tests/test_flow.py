"""Roll, vote, and Consolation flow with stand-ins for Discord."""
import itertools
import json
import random
from pathlib import Path
from types import SimpleNamespace

import pytest

from storypath_roller import core, dice
from storypath_roller import sheet as S
from storypath_roller.db import Store

EXAMPLE = (Path(__file__).parent.parent / "examples" / "mara.yaml").read_text()
GAME, THREAD, LOG = 100, 200, 300
ids = itertools.count(1000)


class FakeMessage:
    def __init__(self, channel, content, kwargs):
        self.id = next(ids)
        self.channel = channel
        self.content = content
        self.kwargs = kwargs

    async def edit(self, **kwargs):
        self.kwargs.update(kwargs)
        if "content" in kwargs:
            self.content = kwargs["content"]

    async def pin(self):
        pass


class FakeChannel:
    def __init__(self, cid):
        self.id = cid
        self.sent: list[FakeMessage] = []

    async def send(self, content="", **kwargs):
        msg = FakeMessage(self, content, kwargs)
        self.sent.append(msg)
        return msg

    def get_partial_message(self, mid):
        for m in self.sent:
            if m.id == mid:
                return m
        return FakeMessage(self, "", {})


class FakeBot:
    def __init__(self, store):
        self.store = store
        self.channels = {THREAD: FakeChannel(THREAD), LOG: FakeChannel(LOG)}

    def get_channel(self, cid):
        return self.channels.get(cid)


class Faces(random.Random):
    def __init__(self, faces):
        super().__init__()
        self.faces = list(faces)

    def randint(self, a, b):
        return self.faces.pop(0)


@pytest.fixture
async def world(tmp_path, monkeypatch):
    store = Store(str(tmp_path / "flow.db"))
    await store.open()
    game = await store.setup_game(GAME, 1, LOG)
    bot = FakeBot(store)
    chars = []
    for owner, name in ((1, "Ana One"), (2, "Bea Two")):
        text = EXAMPLE.replace("Mara Okafor", name).replace("short_name: Mara", f"short_name: {name.split()[0]}")
        c, _ = await store.save_character(GAME, owner, S.parse(text), text)
        chars.append(c)

    def set_faces(faces):
        monkeypatch.setattr(dice, "_system_rng", Faces(faces))

    async def ctx_for(user_id, kind="canon"):
        session = await store.active_session(THREAD)
        if session is None:
            session = await store.start_session(THREAD, GAME, kind, [c.id for c in chars])
        return core.Ctx(bot, store, game, SimpleNamespace(id=GAME), bot.channels[THREAD], session,
                        SimpleNamespace(id=user_id, mention=f"<@{user_id}>"), False)

    yield SimpleNamespace(store=store, bot=bot, chars=chars, set_faces=set_faces, ctx_for=ctx_for, game=game)
    await store.close()


async def pool(world):
    return (await world.store.active_session(THREAD)).momentum


async def test_failure_adds_consolation(world):
    ctx = await world.ctx_for(1)
    assert await pool(world) == 2
    world.set_faces([3, 5])
    await core.post_roll(ctx, character=world.chars[0], actor="Ana", spec=dice.RollSpec(label="x", pool=2))
    assert await pool(world) == 3


async def test_botch_adds_two(world):
    ctx = await world.ctx_for(1)
    world.set_faces([1, 5])
    await core.post_roll(ctx, character=world.chars[0], actor="Ana", spec=dice.RollSpec(label="x", pool=2))
    assert await pool(world) == 4


async def test_momentum_vote_passes(world):
    ctx = await world.ctx_for(1)
    world.set_faces([3, 8])  # base fails, momentum die succeeds
    await core.post_roll(ctx, character=world.chars[0], actor="Ana",
                         spec=dice.RollSpec(label="x", pool=1, momentum=1))
    assert await pool(world) == 1  # reserved
    vote = (await world.store.open_votes())[0]
    assert vote.voters == [2]
    await world.store.cast_ballot(vote.id, 2, True)
    await core.settle_vote(world.bot, vote.id, "passed")
    row = await world.store.get_roll(vote.roll_id)
    payload = json.loads(row["payload"])
    assert payload["momentum_status"] == "passed"
    assert await pool(world) == 1  # spent, and the roll succeeded so no Consolation


async def test_momentum_vote_rejected_refunds_and_pays_consolation(world):
    ctx = await world.ctx_for(1)
    world.set_faces([3, 8])
    await core.post_roll(ctx, character=world.chars[0], actor="Ana",
                         spec=dice.RollSpec(label="x", pool=1, momentum=1))
    vote = (await world.store.open_votes())[0]
    await core.settle_vote(world.bot, vote.id, "rejected")
    # 2 start - 1 reserved + 1 refunded + 1 Consolation for the failed roll without Momentum
    assert await pool(world) == 3


async def test_spend_limit_is_half_the_pool(world):
    ctx = await world.ctx_for(1)
    with pytest.raises(core.UserError):
        await core.post_roll(ctx, character=world.chars[0], actor="Ana",
                             spec=dice.RollSpec(label="x", pool=1, momentum=2))


async def test_practice_facet_spend_stays_in_thread(world):
    ctx = await world.ctx_for(1, kind="practice")
    world.set_faces([9])
    await core.post_roll(ctx, character=world.chars[0], actor="Ana",
                         spec=dice.RollSpec(label="x", pool=1), facet="intuitive")
    real = await world.store.get_character(world.chars[0].id)
    assert real.inspiration == 3
    res = await world.store.resources(real, ctx.session)
    assert res.inspiration == 2
    row = await world.store.get_roll(1)
    assert row["practice"] == 1


async def test_no_session_no_momentum(world):
    ctx = await world.ctx_for(1)
    ctx.session = None
    world.set_faces([1])
    await core.post_roll(ctx, character=world.chars[0], actor="Ana", spec=dice.RollSpec(label="x", pool=1))
    assert await pool(world) == 2  # untouched
    with pytest.raises(core.UserError):
        await core.post_roll(ctx, character=world.chars[0], actor="Ana", spec=dice.RollSpec(label="x", pool=1, momentum=1))


async def test_solo_player_spend_passes_without_vote(world):
    await world.store.set_status(world.chars[1].id, "away")
    ctx = await world.ctx_for(1)
    await world.store.set_momentum(ctx.session, 4, "test", None)
    ctx.session = await world.store.active_session(THREAD)
    world.set_faces([8, 8])
    await core.post_roll(ctx, character=world.chars[0], actor="Ana",
                         spec=dice.RollSpec(label="x", pool=1, momentum=1))
    assert await world.store.open_votes() == []
    assert await pool(world) == 3
