import random
from pathlib import Path

import pytest

from storypath_roller import dice, momentum
from storypath_roller import sheet as S

EXAMPLE = (Path(__file__).parent.parent / "examples" / "mara.yaml").read_text()
TEMPLATE = (Path(__file__).parent.parent / "storypath_roller" / "data" / "character-template.yaml").read_text()


class FixedRng(random.Random):
    """Returns preset faces in order."""

    def __init__(self, faces):
        super().__init__()
        self.faces = list(faces)

    def randint(self, a, b):
        return self.faces.pop(0)


# Dice (pp. 69-73)

def test_ten_again_rerolls_and_counts():
    chains = dice.roll_pool(3, again=10, rng=FixedRng([10, 7, 8, 3]))
    assert chains == [[10, 7], [8], [3]]
    assert dice.count_successes(chains, 8) == 2


def test_ten_again_keeps_exploding():
    chains = dice.roll_pool(1, rng=FixedRng([10, 10, 9]))
    assert chains == [[10, 10, 9]]
    assert dice.count_successes(chains) == 3


def test_nine_again():
    chains = dice.roll_pool(2, again=9, rng=FixedRng([9, 2, 10, 1]))
    assert chains == [[9, 2], [10, 1]]


def test_target_seven_counts_sevens():
    assert dice.count_successes([[7], [6], [10, 7]], target=7) == 3


def test_enhancement_needs_a_success():
    assert dice.resolve(0, False, enhancement=3, difficulty=1).total == 0
    assert dice.resolve(1, False, enhancement=3, difficulty=1).total == 4


def test_difficulty_and_degree():
    out = dice.resolve(3, False, enhancement=1, difficulty=2)
    assert out.succeeded and out.leftover == 2 and out.degree == "Well Done"
    assert dice.resolve(8, False, difficulty=1).degree == "Sublime"
    assert dice.resolve(1, False, difficulty=1).degree == "Basic"


def test_failure_and_botch():
    fail = dice.resolve(1, True, difficulty=2)
    assert fail.failed and not fail.botch
    botch = dice.resolve(0, True, difficulty=1)
    assert botch.failed and botch.botch
    plain_zero = dice.resolve(0, False, difficulty=1)
    assert plain_zero.failed and not plain_zero.botch


def test_complications_bought_off_when_affordable():
    out = dice.resolve(4, False, difficulty=1, complications=[1, 1])
    assert out.complications_bought and out.leftover == 1
    short = dice.resolve(2, False, difficulty=1, complications=[3])
    assert short.succeeded and not short.complications_bought and short.leftover == 1


def test_momentum_dice_outcome_separate():
    spec = dice.RollSpec(label="test", pool=2, difficulty=2, momentum=2)
    result = dice.perform(spec, FixedRng([8, 3, 9, 4]))
    assert result.outcome(False).failed
    assert result.outcome(True).succeeded


def test_roll_result_round_trip():
    spec = dice.RollSpec(label="x", pool=3, enhancement=1, note="hi")
    result = dice.perform(spec)
    again = dice.RollResult.from_dict(result.to_dict())
    assert again.base == result.base and again.spec.note == "hi"


# Momentum (p. 73)

def test_momentum_pool_rules():
    assert momentum.starting_pool(4) == 4
    assert momentum.cap(4) == 12
    assert momentum.max_spend(6) == 3
    assert momentum.max_spend(1) == 0
    assert momentum.add(11, 3, 4) == 12
    assert momentum.add(14, 1, 4) == 14  # over a lowered cap: not cut, not raised
    assert momentum.consolation(True, False) == 1
    assert momentum.consolation(True, True) == 2
    assert momentum.consolation(False, False) == 0


# Sheets

def test_example_sheet_loads():
    sheet = S.parse(EXAMPLE)
    assert sheet.roll_name == "Mara"
    assert sheet.target == 8
    assert sheet.bonus("Bargaining").value == 1
    assert sheet.bonus("Dee").value == 1  # a 1-dot Contact (p. 40)
    assert sheet.bonus("Jules").secret
    assert sheet.injury_track() == ["bruised", "injured", "injured", "maimed"]
    assert sheet.quick_rolls[3].skill == "path:the_fixer"


def test_blank_template_reports_missing_name_only():
    with pytest.raises(S.SheetError) as err:
        S.parse(TEMPLATE)
    assert err.value.problems == ["character.name is empty."]


def test_specialty_value_scales():
    assert S.specialty_value(3) == 1
    assert S.specialty_value(4) == 2
    assert S.specialty_value(5) == 3


def test_injury_track_by_stamina():
    sheet = S.parse(EXAMPLE.replace("stamina: 3", "stamina: 5"))
    assert sheet.injury_track() == ["bruised", "bruised", "injured", "injured", "maimed"]
    sheet = S.parse(EXAMPLE.replace("stamina: 3", "stamina: 2"))
    assert sheet.injury_track() == ["bruised", "injured", "maimed"]


def test_bad_values_are_reported():
    bad = EXAMPLE.replace("cunning: 3", "cunning: 9").replace("aim: 2", "aimm: 2")
    with pytest.raises(S.SheetError) as err:
        S.parse(bad)
    text = " ".join(err.value.problems)
    assert "cunning is 9" in text
    assert "aimm" in text and "skills.aim needs a number" in text


def test_unknown_quick_roll_bonus():
    bad = EXAMPLE.replace("bonuses: [Compact pistol]", "bonuses: [Nope]")
    assert bad != EXAMPLE
    with pytest.raises(S.SheetError) as err:
        S.parse(bad)
    assert "Nope" in err.value.problems[0]


def test_setup_with_specialty_on_its_own_skill_drops_it():
    # Specialties add Enhancement to other Skills (p. 45).
    own = EXAMPLE.replace("    bonuses: [Lockpick set]", "    bonuses: [Locks, Lockpick set]")
    assert own != EXAMPLE
    sheet = S.parse(own)
    pick = next(q for q in sheet.quick_rolls if q.name == "Pick a lock")
    assert pick.bonuses == ["Lockpick set"]
    assert any("Locks" in w and "own Skill" in w for w in sheet.warnings)
    assert [b.name for b in sheet.bonuses_for("larceny") if b.kind == "specialty"] == ["Bargaining"]


def test_invalid_yaml():
    with pytest.raises(S.SheetError):
        S.parse("character: [unclosed")


def test_parse_pool():
    sheet = S.parse(EXAMPLE)
    assert S.parse_pool("Presence + Persuasion", sheet)[:2] == ("Presence + Persuasion", 6)
    assert S.parse_pool("The Fixer + Manipulation", sheet)[1] == 4
    assert S.parse_pool("Close Combat + Might + 2", sheet)[1] == 5
    assert S.parse_pool("6", None)[1] == 6
    with pytest.raises(S.SheetError):
        S.parse_pool("Charisma + Persuasion", sheet)


def test_public_view_hides_secrets():
    sheet = S.parse(EXAMPLE)
    public = S.public_view(sheet, include_secret=False)
    assert all(e["name"] != "Covert" for e in public["edges"])
    assert len(public["paths"]) == 2
    private = S.public_view(sheet, include_secret=True)
    assert any(e["name"] == "Covert" for e in private["edges"])


SPARSE = """
character:
  name: Sam Sparse
attributes: {intellect: 2, cunning: 2, resolve: 2, might: 2, dexterity: 2, stamina: 2, presence: 2, manipulation: 2, composure: 2}
skills:
  Aim: 1
  Athletics: 1
  Close Combat: 1
  Command: 0
  Culture: 0
  Empathy: 2
  Enigmas: 3
  Humanities: 0
  Integrity: 0
  Larceny: 0
  Medicine: 0
  Persuasion: 1
  Pilot: 0
  Science: 0
  Survival: 0
  Technology: "1"
"""


def test_sparse_sheet_loads_with_defaults():
    sheet = S.parse(SPARSE)
    assert sheet.roll_name == "Sam Sparse"
    assert sheet.skills["close_combat"] == 1 and sheet.skills["technology"] == 1
    assert sheet.bonuses == [] and sheet.gifts == [] and sheet.paths == []
    assert sheet.inspiration == 0 and sheet.defense == 1 and sheet.target == 8
    assert sheet.injury_track() == ["bruised", "injured", "maimed"]


def test_gifts_free_by_default_and_can_add_bonuses():
    text = SPARSE + """
gifts:
  - name: Cold Read
    enhancement: 2
    applies_to: rapport
  - name: Plot Twist
    inspiration: 1
    enhancement: 2
  - name: Destined for Damage
    inspiration: 1
quick_rolls:
  - name: Interview
    attribute: cunning
    skill: empathy
    bonuses: [Cold Read]
"""
    sheet = S.parse(text)
    assert [(g.name, g.cost) for g in sheet.gifts] == [("Cold Read", 0), ("Plot Twist", 1), ("Destined for Damage", 1)]
    assert sheet.bonus("Cold Read").value == 2 and sheet.bonus("Cold Read").kind == "gift"
    assert "spend 1 Inspiration" in sheet.bonus("Plot Twist").applies_to
    assert sheet.bonus("Destined for Damage") is None
