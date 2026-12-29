from pathlib import Path
from types import SimpleNamespace

import discord

import pytest

from storypath_roller import dice, render
from storypath_roller.db import Character, Resources
from storypath_roller.ui import PanelState, RollPanel, roll_view

EXAMPLE = (Path(__file__).parent.parent / "examples" / "mara.yaml").read_text()


def make_char(cid=1, name="Mara Okafor", status="active", owner=5):
    text = EXAMPLE.replace("Mara Okafor", name).replace("short_name: Mara", f"short_name: {name.split()[0]}")
    return Character(cid, 100, owner, name, status, text, 3, [], False, None)


def make_panel(injuries=(), session=None, page="main", sg=False, **state):
    char = Character(1, 100, 5, "Mara Okafor", "active", EXAMPLE, 3, list(injuries), False, None)
    res = Resources(1, 3, list(injuries), False)
    ctx = SimpleNamespace(session=session, user=SimpleNamespace(id=5), sg=sg)
    return RollPanel(ctx, char, res, PanelState(char_id=1, page=page, **state))


def rows(view):
    out = {}
    for item in view.children:
        out.setdefault(item.row, []).append(item)
    return out


def fits(view):
    layout = rows(view)
    assert max(layout) <= 4
    for items in layout.values():
        selects = [i for i in items if isinstance(i, discord.ui.Select | discord.ui.UserSelect | discord.ui.ChannelSelect)]
        assert len(selects) <= 1 and (not selects or len(items) == 1)
        # At most three buttons a row, so they're easy to tap on a phone.
        assert len(items) <= 3
    for item in view.children:
        if hasattr(item, "options"):
            assert 0 < len(item.options) <= 25


@pytest.mark.parametrize("sg", [False, True])
@pytest.mark.parametrize("page", ["main", "bonuses", "adjust"])
@pytest.mark.parametrize("injuries", [(), ("injured",)])
async def test_panel_fits_discord_limits(page, injuries, sg):
    session = SimpleNamespace(momentum=6)
    fits(make_panel(injuries, session, page, sg=sg))


async def test_secret_toggle_is_sg_only():
    labels = lambda p: [getattr(i, "label", "") for i in p.children]
    assert not any("Secret" in (x or "") for x in labels(make_panel(sg=False, page="adjust")))
    assert any("Secret" in (x or "") for x in labels(make_panel(sg=True, page="adjust")))


def sg_ctx(momentum=6):
    return SimpleNamespace(session=SimpleNamespace(momentum=momentum), user=SimpleNamespace(id=9), sg=True)


async def test_request_panel_layout_and_pools():
    from storypath_roller import panels

    roster = [make_char(1, "Ana One"), make_char(2, "Bea Two"), make_char(3, "Guard Boss", "npc", None)]
    panel = panels.RequestPanel(sg_ctx(), roster)
    fits(panel)
    assert panel.state.char_ids == [1, 2]
    panel.state.attribute, panel.state.skill = "manipulation", "persuasion"
    assert [p for _, p in panel.entries()] == ["Manipulation + Persuasion"] * 2
    panel.state.skill = "pathtype:role"
    assert [p for _, p in panel.entries()] == ["Manipulation + The Fixer"] * 2
    assert "dice" in panel.embed().description
    panel.state.page = "opposed"
    panel.state.npc_id, panel.state.npc_attribute, panel.state.npc_skill = 3, "cunning", "enigmas"
    panel.rebuild()
    fits(panel)
    assert panel.npc_pool()[0] == "Guard"


async def test_request_path_type_missing():
    from storypath_roller import panels
    from storypath_roller.core import UserError

    char = make_char()
    with pytest.raises(UserError):
        panels.pool_text(char, "cunning", "pathtype:society_none")


async def test_other_panels_fit():
    from storypath_roller import panels

    roster = [make_char(i, f"Npc{i} Person", "npc", None) for i in range(1, 30)]
    fits(panels.SGRollPicker(sg_ctx(), roster))
    fits(panels.InitiativePanel(sg_ctx(), [make_char()], roster))
    spend = panels.SpendPanel(sg_ctx(), make_char())
    fits(spend)
    assert spend.limit() == 3


async def test_panel_builds_spec_from_quick_roll():
    panel = make_panel(attribute="manipulation", skill="persuasion", bonuses=["Skilled Liar"], difficulty=2)
    spec = panel.spec()
    assert spec.label == "Manipulation + Persuasion"
    assert spec.pool == 6 and spec.enhancement == 2 and spec.difficulty == 2
    assert spec.skill == "persuasion"


async def test_specialty_helps_other_skills_not_its_own():
    # Bargaining is a Persuasion Specialty. It adds Enhancement to other Skills only (p. 45).
    own = make_panel(attribute="manipulation", skill="persuasion", bonuses=["Bargaining"])
    assert own.spec().enhancement == 0
    assert "Bargaining" not in [b.name for b in own.bonuses()]
    other = make_panel(attribute="manipulation", skill="culture", bonuses=["Bargaining"])
    assert other.spec().enhancement == 1
    assert "Bargaining" in [b.name for b in other.bonuses()]
    assert len(other.bonuses()) == len(own.bonuses()) + 1


async def test_panel_injury_and_path_roll():
    panel = make_panel(("injured", "bruised"), attribute="manipulation", skill="path:the_fixer", injury=True)
    spec = panel.spec()
    assert spec.label == "Manipulation + The Fixer"
    assert spec.pool == 4
    assert spec.complications == [2]


async def test_panel_needs_traits():
    panel = make_panel()
    with pytest.raises(Exception):
        panel.spec()
    assert "Pick an Attribute" in panel.embed().description


async def test_roll_view_buttons():
    view = roll_view(7, vote_id=3, can_spend=False, can_reroll=True)
    ids = [c.custom_id for c in view.children]
    assert ids == ["sp:vote:3:y", "sp:vote:3:n", "sp:reroll:7", "sp:bonus:7"]
    assert roll_view(7, vote_id=None, can_spend=False, can_reroll=False, can_bonus=False) is None
    # Votes, then the roller's buttons, then the SG's, never more than three a row.
    full = roll_view(7, vote_id=3, can_spend=True, can_reroll=True, sg=True)
    rows = {}
    for c in full.children:
        rows.setdefault(c.row, []).append(c.custom_id)
    assert rows == {0: ["sp:vote:3:y", "sp:vote:3:n"], 1: ["sp:spend:7", "sp:reroll:7", "sp:bonus:7"],
                    2: ["sp:sgroll:7"]}


def test_render_pending_and_final():
    spec = dice.RollSpec(label="Presence + Persuasion", pool=2, difficulty=2, momentum=1, note="Lean on him")
    result = dice.RollResult(spec, [[8], [3]], [[9]])
    payload = {"result": result.to_dict(), "momentum_status": "pending"}
    plain, embed = render.roll_message("Mara", payload, practice=False, momentum_footer="Momentum 3/12")
    assert "pending a vote" in plain and "Failure" in plain and "Basic success" in plain
    payload["momentum_status"] = "rejected"
    plain, embed = render.roll_message("Mara", payload, practice=True, momentum_footer=None)
    assert plain.startswith("[practice]") and "Failure" in plain
    payload["momentum_status"] = "passed"
    plain, _ = render.roll_message("Mara", payload, practice=False, momentum_footer=None)
    assert "+ 1 Momentum" in plain and "Basic success" in plain


def test_render_hidden_difficulty():
    spec = dice.RollSpec(label="x", pool=2, difficulty=3, difficulty_hidden=True)
    payload = {"result": dice.RollResult(spec, [[8], [9]]).to_dict(), "momentum_status": None}
    plain, _ = render.roll_message("Mara", payload, practice=False, momentum_footer=None)
    assert "SG has the result" in plain and "Difficulty" not in plain
    assert "Failure" in render.sg_outcome_line("Mara", payload)


async def test_plain_dice_roll():
    panel = make_panel(dice=7)
    spec = panel.spec()
    assert spec.pool == 7 and spec.label == "7 dice"


def home_ctx(sg=False, session=True, thread=True):
    game = SimpleNamespace(channel_id=100, vote_hours=24, animate=True, sg_log_channel_id=None)
    channel = SimpleNamespace(id=200) if not thread else discord.Object(id=200)
    sess = SimpleNamespace(momentum=4, practice=False, cast_ids=[1], id=1) if session else None
    return SimpleNamespace(session=sess, user=SimpleNamespace(id=5, display_name="P"), sg=sg, game=game,
                           channel=channel, store=None)


async def test_character_panel_screens_fit():
    from storypath_roller import home
    from storypath_roller.db import Resources

    chars = [make_char(1), make_char(2, "Bea Two")]
    res = Resources(1, 2, ["injured"], False)
    for sg_mode in (False, True):
        panel = home.CharacterPanel(home_ctx(), chars, chars[0], res, sg_mode=sg_mode, back=None if not sg_mode else (lambda i, n=None: None))
        for screen in ("home", "inspiration", "injuries", "sheet", "view", "more", "history", "setups"):
            panel.screen = screen
            panel.rebuild()
            fits(panel)
            assert panel.embed().title
        panel.screen = "setups"
        assert "Talk a price down" in panel.embed().description
        assert "Save Roll Setup" in panel.embed().description
        panel.setup_pick = "Shoot"
        panel.rebuild()
        fits(panel)
        assert not next(b for b in panel.children if getattr(b, "label", "") == "Remove Setup").disabled
    empty = home.CharacterPanel(home_ctx(), [], None, None)
    fits(empty)
    assert "Import Sheet" in [b.label for b in empty.children]


async def test_sg_panel_screens_fit():
    from storypath_roller import home

    roster = [make_char(1), make_char(2, "Guard Boss", "npc", None)]
    panel = home.SGPanel(home_ctx(sg=True), SimpleNamespace(mention="#c"), True, None)
    panel.roster = roster
    panel.player = roster[0]
    panel.reset_lines = ["x"]
    panel.end_lines = ["x"]
    panel.summary = ["**Session**: none"]
    for screen in ("home", "session", "start", "cast", "reset", "end", "rolls", "momentum", "players", "player",
                   "import", "settings", "log"):
        panel.screen = screen
        panel.rebuild()
        fits(panel)
        assert panel.embed().description


def test_template_message_has_prompt_and_file():
    from storypath_roller import home

    text, file = home.template_message()
    assert home.AI_PROMPT in text and home.WIKI_URL in text
    assert file.filename == "character-template.yaml"


def test_vote_text_lists_who_is_left():
    vote = SimpleNamespace(amount=2, reason="Fast Talk", requester_id=1, voters=[2, 3], ballots={"2": True},
                           deadline=1_900_000_000, missing=lambda: [3])
    text = render.vote_text(vote)
    assert text.startswith("## Spend 2 Momentum?") and "Approved: <@2>" in text and "Waiting on: <@3>" in text
    assert render.vote_text(vote, "rejected", "Mara rejected").startswith("## Momentum spend rejected")


def test_result_card_leads_with_the_result():
    spec = dice.RollSpec(label="Might + Athletics", pool=3, difficulty=2)
    payload = {"result": dice.RollResult(spec, [[1], [3], [5]]).to_dict(), "momentum_status": None, "consolation": 2}
    plain, embed = render.roll_message("Rafa", payload, practice=False, momentum_footer=None)
    assert embed.description.startswith("## Botch")
    assert "• +2 Momentum to the pool" in embed.description
    assert plain.startswith("Rafa: Botch")


def test_bonuses_button_shows_count():
    panel = make_panel()
    total = len(panel.sheet.bonuses)
    label = next(i.label for i in panel.children if getattr(i, "label", "") and i.label.startswith("Bonuses"))
    assert label == f"Bonuses ({total}) ▸"
    first = panel.sheet.bonuses[0].name
    panel = make_panel(bonuses=[first])
    label = next(i.label for i in panel.children if getattr(i, "label", "") and i.label.startswith("Bonuses"))
    assert label == f"Bonuses 1 of {total} ▸"


def test_save_roll_setup_needs_a_pool_and_explains_itself():
    from storypath_roller.ui import SaveSetupButton, SaveSetupModal

    panel = make_panel()
    button = next(i for i in panel.children if isinstance(i, SaveSetupButton))
    assert button.disabled and button.label == "Save Roll Setup"
    fits(panel)
    first = panel.sheet.bonuses[0]
    panel = make_panel(attribute="cunning", skill="enigmas", bonuses=[first.name], note="Eyes on it")
    button = next(i for i in panel.children if isinstance(i, SaveSetupButton))
    assert not button.disabled
    modal = SaveSetupModal(panel)
    text = next(i for i in modal.children if isinstance(i, discord.ui.TextDisplay)).content
    assert "Cunning + Enigmas" in text and first.label in text and "your note" in text
    assert "dice are rolled fresh every time" in text


async def test_save_roll_setup_saves_to_the_sheet():
    from storypath_roller.ui import SaveSetupModal

    panel = make_panel(attribute="cunning", skill="enigmas", note="Eyes on it")
    saved = {}

    async def get_character(cid):
        return Character(1, 100, 5, "Mara Okafor", "active", saved.get("text", EXAMPLE), 3, [], False, None)

    async def update_sheet_yaml(cid, text, name=None):
        saved["text"] = text

    panel.ctx.store = SimpleNamespace(get_character=get_character, update_sheet_yaml=update_sheet_yaml)
    modal = SaveSetupModal(panel)
    modal.setup_name._value = "Search the scene"
    edits = []

    async def edit_message(**kwargs):
        edits.append(kwargs)

    await modal._run(SimpleNamespace(response=SimpleNamespace(edit_message=edit_message)))
    assert "name: Search the scene" in saved["text"]
    assert panel.sheet.quick_rolls[int(panel.state.quick)].name == "Search the scene"
    assert edits[0]["embed"].description.startswith("✓ Saved roll setup: Search the scene.")
    assert panel.saved_note is None  # shown once


async def test_new_skill_starts_at_the_first_page_of_bonuses(monkeypatch):
    from storypath_roller import ui

    async def refresh(interaction):
        pass

    for select, value in ((ui.SkillSelect, "persuasion"), (ui.QuickSelect, "0")):
        panel = make_panel(skill="aim", bonus_page=1)
        monkeypatch.setattr(panel, "refresh", refresh)
        menu = select(panel, 0)
        monkeypatch.setattr(select, "values", property(lambda self, value=value: [value]))
        await menu.callback(None)
        assert panel.state.skill != "aim" and panel.state.bonus_page == 0
