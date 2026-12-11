"""Saved roll setups: saved into the sheet's own text, keeping the player's comments."""
from pathlib import Path

import pytest

from storypath_roller import sheet as S

ROOT = Path(__file__).parent.parent
EXAMPLE = (ROOT / "examples" / "mara.yaml").read_text()
TEMPLATE = (ROOT / "storypath_roller" / "data" / "character-template.yaml").read_text()


def test_save_adds_a_setup_and_keeps_comments():
    sheet = S.parse(EXAMPLE)
    text, new, replaced = S.save_setup(EXAMPLE, sheet, "Search the scene", "cunning",
                                       "enigmas", ["Bargaining"], "Eyes on the details")
    assert not replaced
    assert text.startswith("# An example Talent for testing Storypath Roller.")
    last = new.quick_rolls[-1]
    assert (last.name, last.skill, last.bonuses, last.note) == ("Search the scene", "enigmas", ["Bargaining"],
                                                               "Eyes on the details")
    assert [q.name for q in new.quick_rolls[:-1]] == [q.name for q in sheet.quick_rolls]
    # The rest of the file is untouched, apart from spacing inside { } on one-line entries.
    before = [line for line in EXAMPLE.splitlines() if "{" not in line]
    after = [line for line in text.splitlines() if "{" not in line]
    added = [line for line in after if line not in before]
    assert all(line.startswith("    ") or line.startswith("  - name: Search") for line in added)


def test_save_with_the_same_name_replaces_it():
    sheet = S.parse(EXAMPLE)
    text, new, replaced = S.save_setup(EXAMPLE, sheet, "pick A LOCK", "dexterity", "larceny", [])
    assert replaced
    assert len(new.quick_rolls) == len(sheet.quick_rolls)
    assert any(q.name == "pick A LOCK" and q.bonuses == [] for q in new.quick_rolls)


def test_save_a_path_setup_writes_the_path_name():
    sheet = S.parse(EXAMPLE)
    _, new, _ = S.save_setup(EXAMPLE, sheet, "Old friends", "presence", "path:street_kid", [])
    assert new.quick_rolls[-1].skill == "path:street_kid"


def test_remove_setup():
    sheet = S.parse(EXAMPLE)
    text, new = S.remove_setups(EXAMPLE, ["Shoot"])
    assert "Shoot" not in [q.name for q in new.quick_rolls]
    assert len(new.quick_rolls) == len(sheet.quick_rolls) - 1
    assert "\n\nnotes:" in text or "notes:" not in text


def test_template_example_entry_is_dropped():
    filled = TEMPLATE.replace('  name: ""', "  name: Test Person", 1)
    try:
        sheet = S.parse(filled)
    except S.SheetError:
        pytest.skip("the blank template needs more than a name to load")
    text, new, _ = S.save_setup(filled, sheet, "First", "intellect", "enigmas", [])
    assert [q.name for q in new.quick_rolls] == ["First"]


def test_setup_limit():
    text, sheet = EXAMPLE, S.parse(EXAMPLE)
    while len(sheet.quick_rolls) < S.MAX_SETUPS:
        text, sheet, _ = S.save_setup(text, sheet, f"Setup {len(sheet.quick_rolls)}", "intellect", "enigmas", [])
    with pytest.raises(S.SheetError):
        S.save_setup(text, sheet, "One too many", "intellect", "enigmas", [])
