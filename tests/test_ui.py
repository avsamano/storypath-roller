from pathlib import Path
from types import SimpleNamespace

import pytest

from storypath_roller import dice, render
from storypath_roller import sheet as S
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
        width = sum(5 if hasattr(i, "options") else 1 for i in items)
        assert width <= 5
    for item in view.children:
        if hasattr(item, "options"):
            assert 0 < len(item.options) <= 25


@pytest.mark.parametrize("sg", [False, True])
@pytest.mark.parametrize("page", ["main", "more"])
@pytest.mark.parametrize("injuries", [(), ("injured",)])
async def test_panel_fits_discord_limits(page, injuries, sg):
    session = SimpleNamespace(momentum=6)
    fits(make_panel(injuries, session, page, sg=sg))


async def test_secret_toggle_is_sg_only():
    labels = lambda p: [getattr(i, "label", "") for i in p.children]
    assert not any("Secret" in (x or "") for x in labels(make_panel(sg=False)))
    assert any("Secret" in (x or "") for x in labels(make_panel(sg=True)))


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
    fits(panels.InitiativePanel(sg_ctx(), [make_char()], roster, lambda *a: ""))
    spend = panels.SpendPanel(sg_ctx(), make_char())
    fits(spend)
    assert spend.limit() == 3


async def test_panel_builds_spec_from_quick_roll():
    panel = make_panel(attribute="manipulation", skill="persuasion", bonuses=["Bargaining"], difficulty=2)
    spec = panel.spec()
    assert spec.label == "Manipulation + Persuasion"
    assert spec.pool == 6 and spec.enhancement == 1 and spec.difficulty == 2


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
    assert ids == ["sp:vote:3:y", "sp:vote:3:n", "sp:reroll:7"]
    assert roll_view(7, vote_id=None, can_spend=False, can_reroll=False) is None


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
