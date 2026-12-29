"""Record how the Python version reads sheets, good and broken, and saves roll setups to them.

Run from the repository root: python rust/parity/make_sheets.py
A seed and a number of sheets can follow, for a longer check with different sheets.
"""

import datetime
import json
import random
import sys
from dataclasses import asdict
from pathlib import Path

sys.path.insert(0, ".")
from storypath_roller import sheet as S  # noqa: E402

rng = random.Random(int(sys.argv[1]) if len(sys.argv) > 1 else 8)
MARA = Path("examples/mara.yaml").read_text()
TEMPLATE = Path("storypath_roller/data/character-template.yaml").read_text().replace('name: ""  ', "name: Test Person  ", 1)
SPARSE = """
character: {name: Sam Sparse, tier: Nova}
attributes: {intellect: 2, cunning: 2, resolve: 2, might: 2, dexterity: 2, stamina: 5, presence: 2, manipulation: 2, composure: 2}
skills:
  Aim: 4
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
specialties: [{skill: Aim, name: Pistols}, {skill: enigmas, name: "Old: Codes"}]
gifts:
- name: Cold Read
  enhancement: 2
  applies_to: rapport
- name: Plot Twist
  inspiration: 1
  enhancement: 2
quick_rolls:
# My favorites
- name: Interview  # used a lot
  attribute: cunning
  skill: empathy
  bonuses: [Cold Read]
  note: |
    Ask twice.
    Then wait.
# Rarely
- {name: Shoot, attribute: Dexterity, skill: aim}
"""
SHARED = MARA.replace("gear:\n", "gear: &kit\n").replace("weapons:\n", "extras:\n").replace("notes: \"\"", "notes: *kit")
BASES = [MARA, MARA, TEMPLATE, SPARSE, SHARED, MARA.replace("quick_rolls:", "# quick_rolls:\nother:"),
         MARA.split("quick_rolls:")[0], MARA.split("quick_rolls:")[0] + "quick_rolls: []  # none yet\nnotes: hi\n",
         MARA.split("quick_rolls:")[0] + "quick_rolls:\nnotes: hi", MARA.replace("\n", "\r\n")]
ODD = ["yes", "no", "On", "off", "true", "~", "null", '""', "''", "0", "1", "2", "3", "4", "5", "9", "-1", "007", "0x2", "1_0",
       "1:30", "2.5", "2.0", "1e3", ".inf", "+3", "'3'", '" 3 "', "[a, b]", "{a: b}", "[]", "{}", "Tío", "it's", '"a \\"b\\""',
       "Bargaining", "Locks", "Dee", "larceny", "Close Combat", "close-combat", "The Fixer", "Skilled Liar", "Nova", "psion",
       "- x", "a: b", "[broken", "'open", "!!str 5", "!!python/none x", "*nope", "&a b", "x # y", "multi word value", "99999999999999999999999"]


def mangle(text):
    lines = text.split("\n")
    for _ in range(rng.choice([0, 1, 1, 2, 3])):
        i = rng.randrange(len(lines))
        kind = rng.random()
        if kind < 0.7 and ":" in lines[i]:
            lines[i] = lines[i].split(":")[0] + ": " + rng.choice(ODD)

        elif kind < 0.8:
            del lines[i]
        elif kind < 0.9:
            lines.insert(i, lines[i])
        else:
            lines.insert(i, rng.choice(["  secret: yes", "    secret: on", "# note", "", "extra: 1", "    note: hi"]))
    return "\n".join(lines)


def plain(value):
    if isinstance(value, dict):
        return {str(k): plain(v) for k, v in value.items()}
    if isinstance(value, list):
        return [plain(v) for v in value]
    if isinstance(value, float) and (value != value or value in (float("inf"), float("-inf"))):
        return None
    if isinstance(value, int) and not isinstance(value, bool) and abs(value) >= 2**63:
        return str(value)
    return str(value) if isinstance(value, datetime.date) else value


def show(sheet):
    return {
        "name": sheet.name, "roll_name": sheet.roll_name, "tier": sheet.tier, "target": sheet.target,
        "concept": sheet.concept, "image": sheet.image, "attributes": sheet.attributes, "skills": sheet.skills,
        "specialties": sheet.specialties, "track": sheet.injury_track(), "facets": sheet.facets,
        "paths": [[p.name, p.type, p.rating, p.skills, p.secret] for p in sheet.paths],
        "bonuses": [asdict(b) for b in sheet.bonuses], "tricks": [asdict(t) for t in sheet.skill_tricks],
        "gifts": [asdict(g) for g in sheet.gifts], "inspiration": sheet.inspiration, "defense": sheet.defense,
        "setups": [asdict(q) for q in sheet.quick_rolls], "warnings": sheet.warnings,
        "public": plain(S.public_view(sheet, False)), "full": plain(S.public_view(sheet, True)),
        "for_aim": [b.name for b in sheet.bonuses_for("aim")],
    }


def names_are_text(text):
    """Python rewrites setups with a library that reads names like 1e3, 1:30, and no differently from the one that
    loads the sheet, so it can lose or fail to find them. The Rust tests cover those names on their own."""
    try:
        setups = S._round_trip().load(text).get("quick_rolls") or []
        return all(isinstance(item.get("name") or "", str) for data in (setups, S.parse(text).raw.get("quick_rolls") or [])
                   for item in data if isinstance(item, dict))
    except Exception:
        return True


def attempt(run):
    try:
        return {"ok": run()}
    except S.SheetError as error:
        return {"problems": error.problems}
    except Exception as error:  # the Python version has no answer for these
        return {"crash": repr(error)}


POOLS = ["Presence + Persuasion", "7", "The Fixer + Manipulation", "Close Combat, Might, 2", "aim+-3", "Charisma", "", " + ",
         "path:the fixer + cunning", "0", "street-kid", "close-combat"]
# "yes" and "no" are left out: Python reads a setup saved with one of those names back as true or false.
NAMES = ["Search the scene", "pick A LOCK", "Interview", "shoot", "Q: what?", "Tío's # plan", "12", " ", "- dash", "a, b", "“q”"]

def repeats_anchor(text):
    """PyYAML refuses a file that names one anchor twice, though YAML allows it. The Rust version allows it too."""
    try:
        S.yaml.safe_load(text)
    except S.yaml.YAMLError as error:
        return "duplicate anchor" in str(error)
    except Exception:
        pass
    return False


cases = []
while len(cases) < (int(sys.argv[2]) if len(sys.argv) > 2 else 2_000):
    text = mangle(rng.choice(BASES))
    if repeats_anchor(text):
        continue
    case = {"text": text, "sheet": attempt(lambda: show(S.parse(text)))}
    if "ok" in case["sheet"]:
        sheet = S.parse(text)
        case["pools"] = [[p, attempt(lambda: S.parse_pool(p, sheet))] for p in rng.sample(POOLS, 3)]
    # Saving is slow in Python, so only some sheets try it.
    if "ok" in case["sheet"] and rng.random() < 0.4 and names_are_text(text):
        bonuses = rng.sample([b.name for b in sheet.bonuses], k=min(len(sheet.bonuses), rng.randint(0, 2)))
        skill = rng.choice(["aim", "close_combat", "path:the_fixer", "path:gone"])
        args = [rng.choice(NAMES), rng.choice(["cunning", "might"]), skill, bonuses, rng.choice(["", "hi", "Look: twice # ok", "two\nlines"])]
        case["save"] = {"args": args}

        def save():
            _, new, replaced = S.save_setup(text, sheet, *args)
            return [show(new), replaced]
        case["save"]["result"] = attempt(save)
        gone = rng.sample([q.name for q in sheet.quick_rolls], k=min(len(sheet.quick_rolls), rng.randint(0, 4)))
        case["remove"] = {"names": gone, "result": attempt(lambda: show(S.remove_setups(text, gone)[1]))}
    cases.append(case)

out = Path("rust/target/parity")
out.mkdir(parents=True, exist_ok=True)
(out / "sheets.json").write_text(json.dumps(cases))
count = lambda key: sum(key in c["sheet"] for c in cases)  # noqa: E731
print(f"{len(cases)} sheets recorded: {count('ok')} load, {count('problems')} have problems, {count('crash')} crash Python")
