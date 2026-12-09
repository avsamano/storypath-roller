from pathlib import Path
from types import SimpleNamespace

import pytest

from storypath_roller import dice, render
from storypath_roller import sheet as S
from storypath_roller.db import Character, Resources
from storypath_roller.ui import PanelState, RollPanel, roll_view

EXAMPLE = (Path(__file__).parent.parent / "examples" / "mara.yaml").read_text()


def make_panel(injuries=(), session=None, page="main", **state):
    char = Character(1, 100, 5, "Mara Okafor", "active", EXAMPLE, 3, list(injuries), False, None)
    res = Resources(1, 3, list(injuries), False)
    ctx = SimpleNamespace(session=session, user=SimpleNamespace(id=5))
    return RollPanel(ctx, char, res, PanelState(char_id=1, page=page, **state))


def rows(view):
    out = {}
    for item in view.children:
        out.setdefault(item.row, []).append(item)
    return out


@pytest.mark.parametrize("page", ["main", "more"])
@pytest.mark.parametrize("injuries", [(), ("injured",)])
async def test_panel_fits_discord_limits(page, injuries):
    session = SimpleNamespace(momentum=6)
    panel = make_panel(injuries, session, page)
    layout = rows(panel)
    assert max(layout) <= 4
    for items in layout.values():
        width = sum(5 if hasattr(i, "options") else 1 for i in items)
        assert width <= 5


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
