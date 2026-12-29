"""Load and check character sheets written in the Storypath Roller template."""
from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any

import yaml

from .dice import TARGET_BY_TIER

ATTRIBUTES = [
    "intellect", "cunning", "resolve",
    "might", "dexterity", "stamina",
    "presence", "manipulation", "composure",
]
SKILLS = [
    "aim", "athletics", "close_combat", "command", "culture", "empathy", "enigmas",
    "humanities", "integrity", "larceny", "medicine", "persuasion", "pilot", "science",
    "survival", "technology",
]
FACETS = ["destructive", "intuitive", "reflective"]
INJURY_PENALTY = {"bruised": 1, "injured": 2, "maimed": 4}  # p. 106
MAX_FILE_BYTES = 100_000


def display(key: str) -> str:
    return key.replace("_", " ").title()


def norm(text: Any) -> str:
    return str(text or "").strip().lower().replace(" ", "_").replace("-", "_")


class SheetError(Exception):
    """A sheet couldn't be loaded. `problems` lists every issue found."""

    def __init__(self, problems: list[str]):
        super().__init__("; ".join(problems))
        self.problems = problems


@dataclass
class Bonus:
    name: str
    value: int
    kind: str  # specialty, edge, gear, weapon, contact
    applies_to: str = ""
    secret: bool = False
    skill: str = ""  # a Specialty's own Skill, where it doesn't apply

    @property
    def label(self) -> str:
        return f"{self.name} +{self.value}"

    def fits(self, skill: str | None) -> bool:
        """A Specialty adds Enhancement to other Skills, never its own (p. 45)."""
        return not (self.kind == "specialty" and skill and self.skill == skill)


@dataclass
class Path:
    name: str
    type: str
    rating: int
    skills: list[str]
    contact: dict
    secret: bool = False


@dataclass
class Cost:
    name: str
    cost: int
    effect: str = ""
    skill: str = ""
    secret: bool = False


@dataclass
class QuickRoll:
    name: str
    attribute: str
    skill: str  # a skill key, or "path:<name>"
    bonuses: list[str]
    note: str = ""


@dataclass
class Sheet:
    name: str
    short_name: str
    tier: str
    concept: str
    image: str
    attributes: dict[str, int]
    skills: dict[str, int]
    specialties: list[tuple[str, str]]  # (skill, name)
    paths: list[Path]
    bonuses: list[Bonus]
    skill_tricks: list[Cost]
    gifts: list[Cost]
    facets: dict[str, int]
    inspiration: int
    defense: int
    quick_rolls: list[QuickRoll]
    raw: dict
    warnings: list[str] = field(default_factory=list)

    @property
    def target(self) -> int:
        return TARGET_BY_TIER.get(self.tier, 8)

    @property
    def roll_name(self) -> str:
        return self.short_name or self.name

    def injury_track(self) -> list[str]:
        """Bruised, Injured, Maimed, plus an Injured box at Stamina 3 and a Bruised box at Stamina 5 (p. 106)."""
        stamina = self.attributes.get("stamina", 1)
        track = ["bruised"]
        if stamina >= 5:
            track.append("bruised")
        track.append("injured")
        if stamina >= 3:
            track.append("injured")
        track.append("maimed")
        return track

    def path(self, name: str) -> Path | None:
        for p in self.paths:
            if norm(p.name) == norm(name):
                return p
        return None

    def trait_value(self, key: str) -> int | None:
        key = norm(key)
        if key in self.attributes:
            return self.attributes[key]
        if key in self.skills:
            return self.skills[key]
        if key.startswith("path:"):
            p = self.path(key[5:])
            return p.rating if p else None
        p = self.path(key)
        return p.rating if p else None

    def bonus(self, name: str) -> Bonus | None:
        for b in self.bonuses:
            if norm(b.name) == norm(name):
                return b
        return None

    def gift(self, name: str) -> Cost | None:
        for g in self.gifts:
            if norm(g.name) == norm(name):
                return g
        return None

    def bonuses_for(self, skill: str | None) -> list[Bonus]:
        """The bonuses that can apply to a roll of this Skill."""
        return [b for b in self.bonuses if b.fits(skill)]

    def skill_trick(self, name: str) -> Cost | None:
        for t in self.skill_tricks:
            if norm(t.name) == norm(name):
                return t
        return None


def specialty_value(skill_rating: int) -> int:
    """1 Enhancement at 3 dots, plus 1 for each dot above 3 (p. 45)."""
    return max(1, skill_rating - 2)


def _int(value: Any, where: str, problems: list[str], low: int, high: int, default: int | None = None) -> int:
    if value is None or value == "":
        if default is not None:
            return default
        problems.append(f"{where} needs a number from {low} to {high}.")
        return low
    if isinstance(value, bool) or not isinstance(value, int):
        try:
            value = int(str(value).strip())
        except ValueError:
            problems.append(f"{where} should be a number, not {value!r}.")
            return low
    if not low <= value <= high:
        problems.append(f"{where} is {value}, but it must be from {low} to {high}.")
        return min(max(value, low), high)
    return value


def _list(value: Any) -> list:
    if value is None:
        return []
    if isinstance(value, list):
        return [v for v in value if v not in (None, "", {})]
    return [value]


def _items(data: dict, section: str, problems: list[str]):
    """Yield (number, entry) for each filled-in entry of a list section."""
    for i, item in enumerate(_list(data.get(section)), start=1):
        if not isinstance(item, dict):
            problems.append(f"{section} entry {i} should have named fields, like name: and skill:.")
            continue
        if not str(item.get("name") or "").strip():
            continue
        yield i, item


def parse(text: str) -> Sheet:
    if len(text.encode("utf-8")) > MAX_FILE_BYTES:
        raise SheetError(["The file is too big for a character sheet."])
    try:
        data = yaml.safe_load(text)
    except yaml.YAMLError as exc:
        mark = getattr(exc, "problem_mark", None)
        where = f" near line {mark.line + 1}" if mark else ""
        raise SheetError([f"The file isn't valid YAML{where}. Check the indentation and quotes."]) from exc
    except (ValueError, RecursionError) as exc:  # an impossible date, or brackets nested too deep
        raise SheetError(["The file isn't valid YAML. Check the dates, indentation, and quotes."]) from exc
    if not isinstance(data, dict):
        raise SheetError(["The file doesn't look like a character template."])
    return from_dict(data)


def _fields(data: dict, section: str, problems: list[str], example: str = "one per line") -> dict:
    """A section of named fields. Anything else there is a problem the player can fix."""
    value = data.get(section) or {}
    if isinstance(value, dict):
        return value
    problems.append(f"{section} should have named fields, {example}.")
    return {}


def from_dict(data: dict) -> Sheet:
    problems: list[str] = []
    warnings: list[str] = []

    char = _fields(data, "character", problems, "like name: and tier:")
    name = str(char.get("name") or "").strip()
    if not name:
        problems.append("character.name is empty.")
    short_name = str(char.get("short_name") or "").strip()
    tier = norm(char.get("tier") or "talent")
    if tier not in TARGET_BY_TIER:
        problems.append(f"character.tier {char.get('tier')!r} isn't one of: {', '.join(t.title() for t in TARGET_BY_TIER)}.")
        tier = "talent"
    elif tier != "talent":
        warnings.append(f"Tier {tier.title()} sets the target number, but powers for that tier aren't supported yet.")

    raw_attrs = {norm(k): v for k, v in _fields(data, "attributes", problems).items()}
    attributes = {}
    for key in ATTRIBUTES:
        attributes[key] = _int(raw_attrs.get(key), f"attributes.{key}", problems, 1, 5)
    for key in raw_attrs:
        if key not in ATTRIBUTES:
            problems.append(f"attributes.{key} isn't a Trinity Continuum Attribute.")

    raw_skills = {norm(k): v for k, v in _fields(data, "skills", problems).items()}
    skills = {}
    for key in SKILLS:
        skills[key] = _int(raw_skills.get(key), f"skills.{key}", problems, 0, 5)
    for key in raw_skills:
        if key not in SKILLS:
            problems.append(f"skills.{key} isn't a Trinity Continuum Skill.")

    bonuses: list[Bonus] = []
    specialties: list[tuple[str, str]] = []
    for i, item in _items(data, "specialties", problems):
        skill = norm(item.get("skill"))
        sname = str(item.get("name") or "").strip()
        if skill not in SKILLS:
            problems.append(f"specialties entry {i} names skill {item.get('skill')!r}, which isn't a Skill.")
            continue
        if skills[skill] < 3:
            warnings.append(f"Specialty {sname} needs 3 dots in {display(skill)}. It counts as +1 for now.")
        specialties.append((skill, sname))
        bonuses.append(Bonus(sname, specialty_value(skills[skill]), "specialty",
                             f"{display(skill)} specialty, for other Skills", bool(item.get("secret")), skill))

    paths: list[Path] = []
    for i, item in _items(data, "paths", problems):
        pname = str(item.get("name") or "").strip()
        rating = _int(item.get("rating"), f"Path {pname} rating", problems, 1, 5, default=1)
        pskills = [norm(s) for s in _list(item.get("skills"))]
        for s in pskills:
            if s not in SKILLS:
                problems.append(f"Path {pname} lists {s!r}, which isn't a Skill.")
        contact = item.get("contact") or {}
        secret = bool(item.get("secret"))
        paths.append(Path(pname, norm(item.get("type") or ""), rating, pskills, contact, secret))
        if isinstance(contact, dict) and str(contact.get("name") or "").strip():
            # A Contact adds its dots as Enhancement. Its dots come from the Path's dots, and start at 1 (p. 40).
            value = contact.get("enhancement", 1)
            value = _int(value, f"Path {pname} contact enhancement", problems, 0, 10, default=1)
            if value > rating:
                warnings.append(f"Contact {str(contact['name']).strip()} adds {value} Enhancement, but a Contact's "
                                f"dots come from its Path's, and {pname} is rated {rating}.")
            if value:
                tag = str(contact.get("tag") or "").strip()
                bonuses.append(Bonus(str(contact["name"]).strip(), value, "contact", f"when the tag fits: {tag}" if tag else "", secret or bool(contact.get("secret"))))

    for section, kind in (("edges", "edge"), ("gear", "gear"), ("weapons", "weapon")):
        for i, item in _items(data, section, problems):
            value = item.get("enhancement")
            if value in (None, "", 0):
                continue
            value = _int(value, f"{section} entry {i} enhancement", problems, 0, 10)
            bonuses.append(Bonus(str(item["name"]).strip(), value, kind, str(item.get("applies_to") or "").strip(), bool(item.get("secret"))))

    tricks = []
    for i, item in _items(data, "skill_tricks", problems):
        tricks.append(Cost(
            str(item["name"]).strip(),
            _int(item.get("momentum"), f"Skill Trick {item.get('name')} momentum", problems, 0, 10, default=1),
            str(item.get("effect") or ""), norm(item.get("skill")), bool(item.get("secret")),
        ))

    gifts = []
    for i, item in _items(data, "gifts", problems):
        gname = str(item["name"]).strip()
        # A Gift with no cost listed is treated as free, like a passive bonus.
        cost = _int(item.get("inspiration"), f"Gift {gname} inspiration", problems, 0, 10, default=0)
        gifts.append(Cost(gname, cost, str(item.get("effect") or ""), "", bool(item.get("secret"))))
        value = item.get("enhancement")
        if value not in (None, "", 0):
            value = _int(value, f"Gift {gname} enhancement", problems, 0, 10)
            note = str(item.get("applies_to") or "").strip()
            if cost:
                note = f"{note} (Gift, spend {cost} Inspiration from /character)".strip()
            bonuses.append(Bonus(gname, value, "gift", note, bool(item.get("secret"))))

    seen: set[str] = set()
    for b in bonuses:
        key = norm(b.name)
        if key in seen:
            problems.append(f"Two bonuses are both called {b.name}. Give them different names.")
        seen.add(key)

    raw_facets = _fields(data, "facets", problems)
    facets = {}
    for key in FACETS:
        value = raw_facets.get(key)
        if isinstance(value, dict):
            value = value.get("rating")
        facets[key] = _int(value, f"facets.{key}", problems, 0, 5, default=0)

    inspiration = _int(data.get("inspiration"), "inspiration", problems, 0, 10, default=0)
    defense = _int(data.get("defense"), "defense", problems, 1, 10, default=1)

    own_skill = {norm(b.name): b.skill for b in bonuses if b.kind == "specialty"}
    quick_rolls = []
    for i, item in _items(data, "quick_rolls", problems):
        qname = str(item["name"]).strip()
        attr = norm(item.get("attribute"))
        skill = norm(item.get("skill"))
        if attr not in ATTRIBUTES:
            problems.append(f"Saved roll setup {qname} needs an Attribute, not {item.get('attribute')!r}.")
        if skill not in SKILLS:
            if any(norm(p.name) == skill for p in paths):
                skill = "path:" + skill
            else:
                problems.append(f"Saved roll setup {qname} needs a Skill or Path name, not {item.get('skill')!r}.")
        names = []
        for bname in _list(item.get("bonuses")):
            if norm(bname) not in seen:
                problems.append(f"Saved roll setup {qname} uses bonus {bname!r}, which isn't on the sheet.")
            elif norm(bname) in own_skill and own_skill[norm(bname)] == skill:
                warnings.append(f"Saved roll setup {qname} uses the Specialty {bname} on its own Skill. Specialties "
                                "add Enhancement to other Skills, so it's left out of that roll.")
                continue
            names.append(str(bname))
        quick_rolls.append(QuickRoll(qname, attr, skill, names, str(item.get("note") or "")))

    if problems:
        raise SheetError(problems)
    return Sheet(
        name=name, short_name=short_name, tier=tier, concept=str(char.get("concept") or ""),
        image=str(char.get("image") or ""), attributes=attributes, skills=skills,
        specialties=specialties, paths=paths, bonuses=bonuses, skill_tricks=tricks, gifts=gifts,
        facets=facets, inspiration=inspiration, defense=defense, quick_rolls=quick_rolls,
        raw=data, warnings=warnings,
    )


def parse_pool(text: str, sheet: Sheet | None) -> tuple[str, int, str | None, str | None]:
    """Read a typed pool like "Presence + Persuasion", "7", or "The Family + Presence".

    Returns (label, dice, attribute_key, skill_key). Raises SheetError when a trait is unknown.
    """
    text = (text or "").strip()
    if not text:
        raise SheetError(["Give a pool, like Presence + Persuasion or 7."])
    if text.isdigit():
        return (f"{int(text)} dice", int(text), None, None)
    parts = [p.strip() for p in text.replace("+", ",").split(",") if p.strip()]
    if sheet is None:
        raise SheetError(["Named traits need a character with a sheet. Use a number for a plain pool."])
    total = 0
    labels = []
    attr = skill = None
    for part in parts:
        if part.lstrip("-").isdigit():
            total += int(part)
            labels.append(part)
            continue
        key = norm(part)
        value = sheet.trait_value(key)
        if value is None:
            raise SheetError([f"{part} isn't an Attribute, Skill, or Path on {sheet.roll_name}'s sheet."])
        total += value
        if key in ATTRIBUTES:
            attr = key
            labels.append(display(key))
        elif key in SKILLS:
            skill = key
            labels.append(display(key))
        else:
            p = sheet.path(key.removeprefix("path:"))
            skill = "path:" + norm(p.name)
            labels.append(p.name)
    return (" + ".join(labels), max(total, 0), attr, skill)


def public_view(sheet: Sheet, include_secret: bool) -> dict:
    """The sheet's raw data with secret items removed when needed."""

    def strip(value):
        if isinstance(value, dict):
            if value.get("secret") and not include_secret:
                return None
            out = {}
            for k, v in value.items():
                if k == "secret":
                    continue
                s = strip(v)
                if s is not None:
                    out[k] = s
            return out
        if isinstance(value, list):
            return [s for s in (strip(v) for v in value) if s is not None]
        return value

    return strip(sheet.raw)


# Saved roll setups. These edit the sheet's own text, so the player's comments and layout stay.

MAX_SETUPS = 25  # what fits in one dropdown


def _round_trip():
    from ruamel.yaml import YAML

    y = YAML()
    y.preserve_quotes = True
    y.width = 4096
    y.indent(mapping=2, sequence=4, offset=2)  # "  - name:", like the template
    return y


def _as_text(value: str) -> str:
    """Quote text that would read back as something else, like no, yes, or a date."""
    from ruamel.yaml.scalarstring import DoubleQuotedScalarString

    try:
        same = yaml.safe_load(value) == value
    except (yaml.YAMLError, ValueError):
        same = True  # the editor quotes these by itself
    return value if same else DoubleQuotedScalarString(value)


def _edit_setups(text: str, change) -> tuple[str, "Sheet"]:
    """Change the sheet's setups. change gets them as a list of (name, entry)."""
    import io

    from ruamel.yaml.comments import CommentedSeq
    from ruamel.yaml.constructor import DuplicateKeyError
    from ruamel.yaml.error import YAMLError

    y = _round_trip()
    try:
        data = y.load(text)
    except DuplicateKeyError as exc:
        # Saving would keep the first one, but the sheet uses the last, so the player has to pick.
        key = str(exc.problem).split('"')[1] if '"' in str(exc.problem) else "a field"
        line = f" on line {exc.problem_mark.line + 1}" if exc.problem_mark else ""
        raise SheetError([f"The sheet lists {key} twice, the second time{line}. Download the sheet, remove one of "
                          "them, and use Replace Sheet. Then try again."]) from exc
    except YAMLError as exc:
        raise SheetError(["The bot can't edit this sheet's file. Download it, add the setup under quick_rolls, "
                          "and use Replace Sheet."]) from exc
    if not isinstance(data, dict):
        raise SheetError(["The sheet doesn't look like a character template."])
    current = data.get("quick_rolls")
    # The editor reads a few names differently from the rest of the bot, like 1:30, so take the names from there.
    raw = yaml.safe_load(text).get("quick_rolls")
    setups = []
    for item, read in zip(current, raw) if isinstance(current, list) else []:
        name = read.get("name") if isinstance(read, dict) else None
        # Drop the template's blank example entry. A setup named no reads as false but isn't blank.
        if isinstance(read, dict) and name is not False and not str(name or "").strip():
            continue
        setups.append((norm(str(name)), item))
    change(setups)
    data["quick_rolls"] = CommentedSeq(item for _, item in setups)
    out = io.StringIO()
    y.dump(data, out)
    new_text = _blank_line_after(out.getvalue(), "quick_rolls:")
    return new_text, parse(new_text)


def _blank_line_after(text: str, key: str) -> str:
    """Keep a blank line between a section and the next top-level key."""
    lines = text.split("\n")
    inside = False
    for i, line in enumerate(lines):
        if line.startswith(key):
            inside = True
            continue
        if inside and line and not line[0].isspace() and not line.startswith(("-", "#")):
            if lines[i - 1].strip():
                lines.insert(i, "")
            break
    return "\n".join(lines)


def save_setup(text: str, sheet: "Sheet", name: str, attribute: str, skill: str,
               bonuses: list[str], note: str = "") -> tuple[str, "Sheet", bool]:
    """Add a saved roll setup to a sheet, or replace the one with the same name.
    Returns the new text, the new sheet, and whether one was replaced."""
    from ruamel.yaml.comments import CommentedMap, CommentedSeq

    name = name.strip()
    if not name:
        raise SheetError(["Give the setup a name."])
    if skill.startswith("path:"):
        path = next((p for p in sheet.paths if norm(p.name) == skill[5:]), None)
        if path is None:
            raise SheetError(["That Path isn't on the sheet anymore."])
        skill_text = path.name
    else:
        skill_text = display(skill)
    entry = CommentedMap()
    entry["name"] = _as_text(name)
    entry["attribute"] = display(attribute)
    entry["skill"] = _as_text(skill_text)
    if bonuses:
        names = CommentedSeq(_as_text(b) for b in bonuses)
        names.fa.set_flow_style()
        entry["bonuses"] = names
    if note.strip():
        entry["note"] = _as_text(note.strip())
    replaced = False

    def change(setups):
        nonlocal replaced
        for i, (have, _) in enumerate(setups):
            if have == norm(name):
                setups[i] = (have, entry)
                replaced = True
                return
        if len(setups) >= MAX_SETUPS:
            raise SheetError([f"A sheet can hold {MAX_SETUPS} saved roll setups. Remove one first."])
        setups.append((norm(name), entry))

    new_text, new_sheet = _edit_setups(text, change)
    return new_text, new_sheet, replaced


def remove_setups(text: str, names: list[str]) -> tuple[str, "Sheet"]:
    """Remove saved roll setups by name."""
    gone = {norm(n) for n in names}

    def change(setups):
        setups[:] = [(name, item) for name, item in setups if name not in gone]

    return _edit_setups(text, change)
