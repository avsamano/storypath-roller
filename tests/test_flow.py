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


async def test_consolation_gets_sg_button_and_can_be_undone(world, monkeypatch):
    from storypath_roller import ui

    ctx = await world.ctx_for(1)
    world.set_faces([3, 5])
    await core.post_roll(ctx, character=world.chars[0], actor="Ana", spec=dice.RollSpec(label="x", pool=2))
    assert await pool(world) == 3
    roll_msgs = [m for m in world.bot.channels[THREAD].sent if m.kwargs.get("embed")]
    view = roll_msgs[-1].kwargs["view"]
    assert any(getattr(c, "custom_id", "").startswith("sp:sgroll:") for c in view.children)

    row = await world.store._one("SELECT * FROM rolls ORDER BY id DESC LIMIT 1")
    text, can_undo = ui.sg_roll_details(row)
    assert can_undo and "+1 Momentum to the pool as Consolation" in text

    monkeypatch.setattr(ui, "is_sg", lambda user, channel: True)
    edits = []

    async def edit_message(**kwargs):
        edits.append(kwargs)

    interaction = SimpleNamespace(client=world.bot, user=SimpleNamespace(id=9, display_name="SG"),
                                  response=SimpleNamespace(edit_message=edit_message))
    await ui.ConsolationUndo(row["id"])._run(interaction)
    assert await pool(world) == 2
    assert "undone" in edits[0]["content"]
    view = roll_msgs[-1].kwargs["view"]
    assert not any(getattr(c, "custom_id", "").startswith("sp:sgroll:") for c in view.children)
    with pytest.raises(core.UserError):
        await ui.ConsolationUndo(row["id"])._run(interaction)


def test_take_back_skips_undone_consolation():
    from storypath_roller import ui

    assert ui.take_back_consolation({"consolation": 2, "consolation_log_id": 5}) == 2
    payload = {"consolation": 2, "consolation_log_id": 5, "consolation_undone": True}
    assert ui.take_back_consolation(payload) == 0
    assert payload == {}


async def test_hidden_difficulty_shows_sg_button_not_outcome(world):
    from storypath_roller import ui

    ctx = await world.ctx_for(1)
    world.set_faces([9, 9])
    await core.post_roll(ctx, character=world.chars[0], actor="Ana",
                         spec=dice.RollSpec(label="x", pool=2, difficulty=3, difficulty_hidden=True))
    msg = [m for m in world.bot.channels[THREAD].sent if m.kwargs.get("embed")][-1]
    assert "The SG has the result" in msg.content
    assert any(getattr(c, "custom_id", "").startswith("sp:sgroll:") for c in msg.kwargs["view"].children)
    row = await world.store._one("SELECT * FROM rolls ORDER BY id DESC LIMIT 1")
    text, _ = ui.sg_roll_details(row)
    assert "Difficulty 3" in text and "Failure" in text


async def test_secret_roll_posts_nothing_and_is_in_history(world):
    ctx = await world.ctx_for(1)
    before = len(world.bot.channels[THREAD].sent)
    world.set_faces([9])
    shown = await core.post_roll(ctx, character=None, actor="Guard", spec=dice.RollSpec(label="x", pool=1), secret=True)
    assert shown and "Guard" in shown[0]
    assert [m for m in world.bot.channels[THREAD].sent[before:] if m.kwargs.get("embed")] == []
    events = await world.store.events(GAME)
    assert events[0]["text"].startswith("Secret roll")


async def test_history_copies_to_log_channel_only_when_set(world):
    await core.record(world.bot, world.game, "first", channel_id=THREAD)
    assert world.bot.channels[LOG].sent[-1].content == f"<#{THREAD}> first"
    await world.store.set_sg_log(GAME, None)
    game = await world.store.get_game(GAME)
    count = len(world.bot.channels[LOG].sent)
    await core.record(world.bot, game, "second", channel_id=THREAD, character_id=world.chars[0].id)
    assert len(world.bot.channels[LOG].sent) == count
    assert [r["text"] for r in await world.store.events(GAME)][:2] == ["second", "first"]
    assert [r["text"] for r in await world.store.events(GAME, world.chars[0].id)] == ["second"]


async def test_roll_post_has_dice_animation(world):
    ctx = await world.ctx_for(1)
    world.set_faces([9, 3])
    await core.post_roll(ctx, character=world.chars[0], actor="Ana", spec=dice.RollSpec(label="x", pool=2))
    msg = [m for m in world.bot.channels[THREAD].sent if m.kwargs.get("embed")][-1]
    assert msg.kwargs["file"].filename == "roll.gif"


async def test_rejected_momentum_redraws_still_image(world):
    ctx = await world.ctx_for(1)
    world.set_faces([3, 8])
    await core.post_roll(ctx, character=world.chars[0], actor="Ana",
                         spec=dice.RollSpec(label="x", pool=1, momentum=1))
    msg = [m for m in world.bot.channels[THREAD].sent if m.kwargs.get("embed")][-1]
    vote = (await world.store.open_votes())[0]
    await core.settle_vote(world.bot, vote.id, "rejected")
    assert msg.kwargs["attachments"][0].filename == "roll.png"


async def test_animation_can_be_turned_off(world):
    await world.store.set_animate(GAME, False)
    world.game.animate = False
    ctx = await world.ctx_for(1)
    world.set_faces([9])
    await core.post_roll(ctx, character=world.chars[0], actor="Ana", spec=dice.RollSpec(label="x", pool=1))
    msg = [m for m in world.bot.channels[THREAD].sent if m.kwargs.get("embed")][-1]
    assert "file" not in msg.kwargs


async def test_character_panel_actions(world):
    from storypath_roller import home

    ctx = await world.ctx_for(1)
    char = world.chars[0]
    interaction = SimpleNamespace(channel=world.bot.channels[THREAD])
    sent = len(world.bot.channels[THREAD].sent)

    async def resources():
        return await world.store.resources(await world.store.get_character(char.id), ctx.session)

    await home.spend_inspiration(interaction, ctx, char, 1, "Dramatic Editing")
    assert (await resources()).inspiration == 2
    await home.use_gift(interaction, ctx, char, "Read the Room")
    assert (await resources()).inspiration == 1
    with pytest.raises(core.UserError):
        await home.spend_inspiration(interaction, ctx, char, 5, "too much")
    # Stamina 3 gives Bruised, Injured, Injured, Maimed. Fill them, then Taken Out adds 3 Momentum.
    for level in ("bruised", "injured", "injured", "maimed"):
        await home.take_injury(interaction, ctx, char, level)
    before = await pool(world)
    await home.take_injury(interaction, ctx, char, "maimed")
    assert (await resources()).taken_out
    assert await pool(world) == before + 3
    taken_out = world.bot.channels[THREAD].sent[-1]
    assert "Taken Out" in taken_out.content
    # The SG can undo the Taken Out Momentum from the post.
    assert any(type(item).__name__ == "UndoLogButton" for item in taken_out.kwargs["view"].children)
    await home.heal_injury(interaction, ctx, char, "taken_out")
    assert not (await resources()).taken_out
    posts = [m.content for m in world.bot.channels[THREAD].sent[sent:]]
    assert any("spends 1 Inspiration" in p for p in posts) and any("Taken Out" in p for p in posts)


async def test_secret_gift_hides_its_name(world):
    from storypath_roller import home

    text = EXAMPLE.replace("    keyword: Fixer, Empathy", "    keyword: Fixer, Empathy\n    secret: true")
    sheet = S.parse(text)
    char, _ = await world.store.save_character(GAME, 3, sheet, text)
    ctx = await world.ctx_for(3)
    interaction = SimpleNamespace(channel=world.bot.channels[THREAD])
    await home.use_gift(interaction, ctx, char, "Read the Room")
    post = world.bot.channels[THREAD].sent[-1]
    assert "a secret Gift" in post.content and "Read the Room" not in post.content
    assert post.kwargs["view"].children[0].custom_id.startswith("sp:sgnote:")


async def last_roll(world):
    row = await world.store._one("SELECT * FROM rolls ORDER BY id DESC LIMIT 1")
    return row, json.loads(row["payload"])


async def test_bonus_after_roll_turns_failure_into_success(world):
    ctx = await world.ctx_for(1)
    world.set_faces([9, 3])  # 1 success against Difficulty 2: a failure with Consolation
    await core.post_roll(ctx, character=world.chars[0], actor="Ana", spec=dice.RollSpec(label="x", pool=2, difficulty=2))
    assert await pool(world) == 3
    row, _ = await last_roll(world)
    payload = await core.add_bonus(world.bot, row["id"], [("Keen Sense (Sight)", 2)], by="Storm")
    out = dice.RollResult.from_dict(payload["result"]).outcome(False)
    assert out.succeeded and out.total == 3 and out.leftover == 1
    assert await pool(world) == 2  # the Consolation came back out
    assert "consolation" not in payload
    msg = [m for m in world.bot.channels[THREAD].sent if m.kwargs.get("embed")][-1]
    embed = msg.kwargs["embed"]
    bonuses = next(f.value for f in embed.fields if f.name == "Bonuses")
    assert "Keen Sense (Sight) +2 added after the roll" in bonuses
    assert "1 extra success to spend, like on a Stunt to complicate, enhance, or defend" in embed.description
    events = [r["text"] for r in await world.store.events(GAME)]
    assert "Storm added Keen Sense (Sight) +2 to Ana's roll after it was rolled." in events


async def test_bonus_after_roll_needs_a_success_to_count(world):
    ctx = await world.ctx_for(1)
    world.set_faces([3, 5])  # no successes, so Enhancement doesn't apply
    await core.post_roll(ctx, character=world.chars[0], actor="Ana", spec=dice.RollSpec(label="x", pool=2))
    row, _ = await last_roll(world)
    payload = await core.add_bonus(world.bot, row["id"], [("Gear", 1)], by="Ana")
    assert dice.RollResult.from_dict(payload["result"]).outcome(False).failed
    assert payload["consolation"] == 1 and await pool(world) == 3  # Consolation stays


async def test_bonus_to_the_opposition_can_flip_the_result(world):
    ctx = await world.ctx_for(1)
    world.set_faces([8, 4, 9, 9])  # the Bouncer rolls 1 success, Ana rolls 2
    await core.post_roll(ctx, character=world.chars[0], actor="Ana", spec=dice.RollSpec(label="x", pool=2),
                         opposed=("Bouncer", 2))
    row, payload = await last_roll(world)
    assert dice.RollResult.from_dict(payload["result"]).outcome(False).succeeded
    before = await pool(world)
    payload = await core.add_bonus(world.bot, row["id"], [("Home turf", 2)], by="Storm", opponent=True)
    assert payload["opposed"]["enhancement"] == 2
    assert dice.RollResult.from_dict(payload["result"]).spec.difficulty == 3
    assert dice.RollResult.from_dict(payload["result"]).outcome(False).failed
    assert await pool(world) == before + 1  # a failure now, so Consolation is paid
    msg = [m for m in world.bot.channels[THREAD].sent if m.kwargs.get("embed")][-1]
    bonuses = next(f.value for f in msg.kwargs["embed"].fields if f.name == "Bonuses")
    assert "Enhancement 2 (Home turf +2)" in bonuses


async def test_bonus_on_hidden_roll_stays_hidden(world):
    from storypath_roller import ui

    ctx = await world.ctx_for(1)
    world.set_faces([9, 3])
    await core.post_roll(ctx, character=world.chars[0], actor="Ana",
                         spec=dice.RollSpec(label="x", pool=2, difficulty=2, difficulty_hidden=True))
    row, _ = await last_roll(world)
    await core.add_bonus(world.bot, row["id"], [("Keen Sense (Sight)", 1)], by="Ana")
    msg = [m for m in world.bot.channels[THREAD].sent if m.kwargs.get("embed")][-1]
    assert "The SG has the result" in msg.content and "Basic success" not in msg.content
    row, _ = await last_roll(world)
    text, _ = ui.sg_roll_details(row)
    assert "Basic success" in text and "Difficulty 2" in text


async def test_bonus_during_momentum_vote_updates_both_lines(world):
    ctx = await world.ctx_for(1)
    world.set_faces([9, 3])  # 1 success, Difficulty 2; the Momentum die is a 3
    await core.post_roll(ctx, character=world.chars[0], actor="Ana",
                         spec=dice.RollSpec(label="x", pool=1, difficulty=2, momentum=1))
    row, _ = await last_roll(world)
    payload = await core.add_bonus(world.bot, row["id"], [("Gear", 1)], by="Ana")
    result = dice.RollResult.from_dict(payload["result"])
    assert result.outcome(False).succeeded and result.outcome(True).succeeded
    msg = [m for m in world.bot.channels[THREAD].sent if m.kwargs.get("embed")][-1]
    assert "pending a vote" in msg.content


async def test_add_bonus_view_hides_result_from_players_on_hidden_rolls(world):
    from storypath_roller import ui

    ctx = await world.ctx_for(1)
    world.set_faces([9, 3])
    await core.post_roll(ctx, character=world.chars[0], actor="Ana",
                         spec=dice.RollSpec(label="x", pool=2, difficulty=2, difficulty_hidden=True))
    row, _ = await last_roll(world)
    edits = []

    async def edit_message(**kwargs):
        edits.append(kwargs)

    def interaction(user_id):
        return SimpleNamespace(client=world.bot, user=SimpleNamespace(id=user_id, display_name="P"),
                               response=SimpleNamespace(edit_message=edit_message))

    sheet_bonuses = world.chars[0].sheet.bonuses
    player = ui.AddBonusView(row["id"], 1, False, sheet_bonuses, None, True)
    assert player.add.disabled  # nothing picked yet
    await player.apply(interaction(1), [(sheet_bonuses[0].name, sheet_bonuses[0].value)], opponent=False)
    assert edits[-1]["content"].endswith("The SG has the new result.")
    sg = ui.AddBonusView(row["id"], 9, True, [], None, True)
    await sg.apply(interaction(9), [("Good light", 1)], opponent=False)
    assert "Now: Ana:" in edits[-1]["content"]
    with pytest.raises(core.UserError):
        await sg.apply(interaction(9), [], opponent=False)


async def test_updated_roll_keeps_the_characters_picture(world):
    """A failure updates its own post to show Consolation. The picture has to be there before and after."""
    char = world.chars[0]
    await world.store.update_sheet_yaml(char.id, char.sheet_yaml.replace('image: ""', "image: https://example.com/ana.png"))
    char = await world.store.get_character(char.id)
    ctx = await world.ctx_for(1)
    world.set_faces([3, 5])
    await core.post_roll(ctx, character=char, actor="Ana", spec=dice.RollSpec(label="x", pool=2))
    post = next(m for m in world.bot.channels[THREAD].sent if m.kwargs.get("embed"))
    assert "+1 Momentum to the pool" in post.kwargs["embed"].description
    assert post.kwargs["embed"].thumbnail.url == "https://example.com/ana.png"


async def test_sg_button_without_an_undo(world, monkeypatch):
    """discord.py raises an error when it's given None in place of buttons, after the message is already sent."""
    from storypath_roller import ui

    ctx = await world.ctx_for(1)
    world.set_faces([9, 9])
    await core.post_roll(ctx, character=world.chars[0], actor="Ana",
                         spec=dice.RollSpec(label="x", pool=2, difficulty_hidden=True))
    sent = {}

    async def send_message(text, **kwargs):
        sent.update(kwargs, text=text)

    monkeypatch.setattr(ui, "is_sg", lambda *a: True)
    interaction = SimpleNamespace(client=world.bot, user=SimpleNamespace(id=9), response=SimpleNamespace(send_message=send_message))
    await ui.SGRollButton(1)._run(interaction)
    assert "Ana" in sent["text"] and sent.get("view") is not None


class PanelClick:
    """A click on a private panel. Remembers what was shown or said back."""

    def __init__(self, world, user=9):
        self.client, self.channel = world.bot, world.bot.channels[THREAD]
        self.user = SimpleNamespace(id=user, display_name="Storm", mention=f"<@{user}>")
        self.guild = SimpleNamespace(id=1)
        self.shown, self.said, self.form = [], [], None
        self.response = SimpleNamespace(is_done=lambda: bool(self.shown), edit_message=self._show,
                                        send_message=self._say, send_modal=self._ask)

    async def _show(self, **kwargs):
        self.shown.append(kwargs)

    async def _say(self, text, **kwargs):
        self.said.append((text, kwargs))

    async def _ask(self, form):
        self.form = form

    edit_original_response = _show


@pytest.fixture
def fresh(world, monkeypatch):
    """Makes panels see the game as it is now, the way a real click does."""
    from storypath_roller import home, panels

    async def context(interaction):
        game = await world.store.get_game(GAME)
        session = await world.store.active_session(THREAD)
        return core.Ctx(world.bot, world.store, game, SimpleNamespace(id=GAME), world.bot.channels[THREAD], session,
                        interaction.user, True)

    monkeypatch.setattr(home, "context", context)
    monkeypatch.setattr(panels, "context", context)
    return context


async def character_panel(world, fresh):
    from storypath_roller import home

    ctx = await fresh(PanelClick(world))
    char = await world.store.get_character(world.chars[0].id)
    return home.CharacterPanel(ctx, [char], char, await world.store.resources(char, ctx.session), sg_mode=True)


async def test_setting_inspiration_keeps_new_injuries(world, fresh):
    from storypath_roller import home

    await world.ctx_for(1)
    panel = await character_panel(world, fresh)
    # The character gets hurt from another panel while this one is open.
    await home.take_injury(PanelClick(world, 1), await fresh(PanelClick(world, 1)), world.chars[0], "injured")
    click = PanelClick(world)
    await panel._set_inspiration(click)
    await click.form.done(PanelClick(world), {"value": "1"})
    char = await world.store.get_character(world.chars[0].id)
    assert (char.inspiration, char.injuries) == (1, ["injured"])


async def test_open_panels_notice_changes(world, fresh, monkeypatch):
    from storypath_roller import home, panels

    ctx = await world.ctx_for(1)
    panel = await character_panel(world, fresh)
    rolling = panels.InitiativePanel(ctx, [world.chars[0]], [])
    drawn = []

    async def draw(game, dice):
        drawn.append(game.animate)

    monkeypatch.setattr(panels, "initiative_file", draw)
    await world.store.set_animate(GAME, False)
    await world.store.set_sg_log(GAME, None)
    await world.store.end_session(ctx.session.id)
    world.set_faces([2] * 20)
    await rolling._roll(PanelClick(world))
    assert drawn == [False]
    # Taken Out only adds Momentum in a session that's still going, and the log is off now.
    before, logged = (await world.store.get_session(ctx.session.id)).momentum, len(world.bot.channels[LOG].sent)
    await panel.act(lambda i: home.take_injury(i, panel.ctx, panel.char, "taken_out"))(PanelClick(world))
    assert (await world.store.get_session(ctx.session.id)).momentum == before
    assert len(world.bot.channels[LOG].sent) == logged


async def test_sg_buttons_explain_an_ended_session(world, fresh):
    from storypath_roller import home

    ctx = await world.ctx_for(1)
    panel = home.SGPanel(await fresh(PanelClick(world)), SimpleNamespace(id=GAME, mention="#c"), True, None)
    await world.store.end_session(ctx.session.id)
    scene, change, value = PanelClick(world), PanelClick(world), PanelClick(world)
    await panel._scene(scene)
    await panel._momentum_modal(change, 1)
    await panel._momentum_set(value)
    for action in (panel._reset, panel._end, panel._momentum_reset, panel._momentum_undo,
                   lambda i: panel.prepare(i, "reset"), lambda i: panel.prepare(i, "end"),
                   lambda i: scene.form.done(i, {"title": ""}),
                   lambda i: change.form.done(i, {"amount": "1", "reason": ""}),
                   lambda i: value.form.done(i, {"value": "3"})):
        with pytest.raises(core.UserError, match="session has ended"):
            await action(PanelClick(world))
