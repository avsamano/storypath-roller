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


def test_contacts_add_their_dots_and_warn_past_the_path_rating():
    # A Contact adds its dots as Enhancement, starting at 1, and its dots come from the Path's (p. 40).
    sheet = S.parse(EXAMPLE)
    contacts = [b for b in sheet.bonuses if b.kind == "contact"]
    assert contacts and all(b.value == 1 for b in contacts)
    assert not [w for w in sheet.warnings if "Contact" in w]
    blank = EXAMPLE.replace("      enhancement: 1\n", "", 1)
    assert [b for b in S.parse(blank).bonuses if b.kind == "contact"][0].value == 1
    high = EXAMPLE.replace("      enhancement: 1\n", "      enhancement: 2\n", 1)
    assert any("rated 1" in w for w in S.parse(high).warnings)


@pytest.mark.parametrize("word", ["no", "yes", "off", "null", "~", "007", "1:30", "1e3", "2026-01-01"])
def test_names_that_yaml_reads_as_something_else(word):
    sheet = S.parse(EXAMPLE)
    text, new, _ = S.save_setup(EXAMPLE, sheet, word, "cunning", "enigmas", [], word)
    assert (new.quick_rolls[-1].name, new.quick_rolls[-1].note) == (word, word)
    _, _, replaced = S.save_setup(text, new, word, "cunning", "enigmas", [])
    assert replaced
    _, gone = S.remove_setups(text, [word])
    assert [q.name for q in gone.quick_rolls] == [q.name for q in sheet.quick_rolls]


@pytest.mark.parametrize("typed, shown", [("1:30", "90"), ("1e3", "1e3"), ("yes", "True")])
def test_remove_a_setup_the_player_typed_without_quotes(typed, shown):
    text = EXAMPLE.replace("  - name: Shoot", f"  - name: {typed}")
    assert shown in [q.name for q in S.parse(text).quick_rolls]
    assert shown not in [q.name for q in S.remove_setups(text, [shown])[1].quick_rolls]


def test_a_repeated_line_is_explained_not_changed():
    text = EXAMPLE.replace("  cunning: 3\n", "  cunning: 3\n  cunning: 4\n")
    sheet = S.parse(text)
    assert sheet.attributes["cunning"] == 4
    for edit in (lambda: S.save_setup(text, sheet, "Search", "cunning", "enigmas", []),
                 lambda: S.remove_setups(text, ["Shoot"])):
        with pytest.raises(S.SheetError) as err:
            edit()
        assert "lists cunning twice" in err.value.problems[0]


@pytest.mark.parametrize("section", ["character", "attributes", "skills", "facets"])
@pytest.mark.parametrize("value", ["5", "[a, b]", "hello"])
def test_a_section_filled_in_wrong_is_explained(section, value):
    text = EXAMPLE.replace(f"\n{section}:\n", f"\n{section}: {value}\nold_{section}:\n")
    assert text != EXAMPLE
    with pytest.raises(S.SheetError) as err:
        S.parse(text)
    assert any(p.startswith(f"{section} should have named fields") for p in err.value.problems)


@pytest.mark.parametrize("extra", ["due: 2026-13-45\n", "deep: " + "[" * 5000 + "\n"])
def test_files_that_used_to_crash_the_import(extra):
    with pytest.raises(S.SheetError):
        S.parse(EXAMPLE + extra)
