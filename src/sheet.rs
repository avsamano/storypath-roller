//! Load and check character sheets written in the Storypath Roller template.

use crate::dice::target_for;
use crate::yaml::{self, Value, quote, write_scalar};

pub const ATTRIBUTES: [&str; 9] = [
    "intellect",
    "cunning",
    "resolve",
    "might",
    "dexterity",
    "stamina",
    "presence",
    "manipulation",
    "composure",
];
pub const SKILLS: [&str; 16] = [
    "aim",
    "athletics",
    "close_combat",
    "command",
    "culture",
    "empathy",
    "enigmas",
    "humanities",
    "integrity",
    "larceny",
    "medicine",
    "persuasion",
    "pilot",
    "science",
    "survival",
    "technology",
];
pub const FACETS: [&str; 3] = ["destructive", "intuitive", "reflective"];
pub const TIERS: [&str; 6] = ["mundane", "talent", "psion", "proxy", "nova", "aberrant"];
pub const MAX_FILE_BYTES: usize = 100_000;
pub const MAX_SETUPS: usize = 25; // what fits in one dropdown

/// The Complication an injury adds (p. 106).
pub fn injury_penalty(injury: &str) -> i64 {
    match injury {
        "bruised" => 1,
        "injured" => 2,
        "maimed" => 4,
        _ => 0,
    }
}

/// "close_combat" to "Close Combat".
pub fn display(key: &str) -> String {
    let mut out = String::new();
    let mut in_word = false;
    for c in key.replace('_', " ").chars() {
        if !c.is_alphabetic() {
            out.push(c);
        } else if in_word {
            out.extend(c.to_lowercase());
        } else {
            out.extend(c.to_uppercase());
        }
        in_word = c.is_alphabetic();
    }
    out
}

/// "Close Combat" to "close_combat", for matching names however they're typed.
pub fn norm(text: &str) -> String {
    text.trim().to_lowercase().replace([' ', '-'], "_")
}

fn trimmed(value: &Value) -> String {
    value.text().trim().to_string()
}

/// A sheet couldn't be loaded. Lists every problem found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetError(pub Vec<String>);

impl std::fmt::Display for SheetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.join("; "))
    }
}

impl std::error::Error for SheetError {}

fn fail<T>(problem: impl Into<String>) -> Result<T, SheetError> {
    Err(SheetError(vec![problem.into()]))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Specialty,
    Edge,
    Gear,
    Weapon,
    Contact,
    Gift,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Specialty => "specialty",
            Kind::Edge => "edge",
            Kind::Gear => "gear",
            Kind::Weapon => "weapon",
            Kind::Contact => "contact",
            Kind::Gift => "gift",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bonus {
    pub name: String,
    pub value: i64,
    pub kind: Kind,
    pub applies_to: String,
    pub secret: bool,
    /// A Specialty's own Skill, where it doesn't apply. Blank for everything else.
    pub skill: String,
}

impl Bonus {
    pub fn label(&self) -> String {
        format!("{} +{}", self.name, self.value)
    }

    /// A Specialty adds Enhancement to other Skills, never its own (p. 45).
    pub fn fits(&self, skill: &str) -> bool {
        self.kind != Kind::Specialty || skill.is_empty() || self.skill != skill
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    pub name: String,
    pub kind: String,
    pub rating: i64,
    pub skills: Vec<String>,
    pub contact: Value,
    pub secret: bool,
}

/// A Skill Trick or a Gift.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cost {
    pub name: String,
    pub cost: i64,
    pub effect: String,
    pub skill: String,
    pub secret: bool,
}

/// A saved roll setup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    pub name: String,
    pub attribute: String,
    /// A Skill key, or "path:<name>".
    pub skill: String,
    pub bonuses: Vec<String>,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub short_name: String,
    pub tier: String,
    pub concept: String,
    pub image: String,
    pub attributes: Vec<(&'static str, i64)>,
    pub skills: Vec<(&'static str, i64)>,
    /// Each Specialty's Skill and name.
    pub specialties: Vec<(String, String)>,
    pub paths: Vec<Path>,
    pub bonuses: Vec<Bonus>,
    pub skill_tricks: Vec<Cost>,
    pub gifts: Vec<Cost>,
    pub facets: Vec<(&'static str, i64)>,
    pub inspiration: i64,
    pub defense: i64,
    pub setups: Vec<Setup>,
    pub raw: Value,
    pub warnings: Vec<String>,
}

fn rating(list: &[(&'static str, i64)], key: &str) -> Option<i64> {
    list.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

impl Sheet {
    pub fn target(&self) -> i64 {
        target_for(&self.tier).unwrap_or(8)
    }

    pub fn roll_name(&self) -> &str {
        if self.short_name.is_empty() {
            &self.name
        } else {
            &self.short_name
        }
    }

    /// Bruised, Injured, and Maimed, plus an Injured box at Stamina 3 and a Bruised box at Stamina 5 (p. 106).
    pub fn injury_track(&self) -> Vec<&'static str> {
        let stamina = rating(&self.attributes, "stamina").unwrap_or(1);
        let mut track = vec!["bruised"];
        if stamina >= 5 {
            track.push("bruised");
        }
        track.push("injured");
        if stamina >= 3 {
            track.push("injured");
        }
        track.push("maimed");
        track
    }

    pub fn path(&self, name: &str) -> Option<&Path> {
        self.paths.iter().find(|p| norm(&p.name) == norm(name))
    }

    pub fn trait_value(&self, key: &str) -> Option<i64> {
        let key = norm(key);
        rating(&self.attributes, &key)
            .or_else(|| rating(&self.skills, &key))
            .or_else(|| {
                self.path(key.strip_prefix("path:").unwrap_or(&key))
                    .map(|p| p.rating)
            })
    }

    pub fn bonus(&self, name: &str) -> Option<&Bonus> {
        self.bonuses.iter().find(|b| norm(&b.name) == norm(name))
    }

    /// The bonuses that can apply to a roll of this Skill.
    pub fn bonuses_for(&self, skill: &str) -> Vec<&Bonus> {
        self.bonuses.iter().filter(|b| b.fits(skill)).collect()
    }

    pub fn gift(&self, name: &str) -> Option<&Cost> {
        self.gifts.iter().find(|g| norm(&g.name) == norm(name))
    }

    pub fn skill_trick(&self, name: &str) -> Option<&Cost> {
        self.skill_tricks
            .iter()
            .find(|t| norm(&t.name) == norm(name))
    }

    /// The sheet's own data, with secret items left out unless they're wanted.
    pub fn view(&self, include_secret: bool) -> Value {
        strip(&self.raw, include_secret).unwrap_or(Value::Null)
    }
}

fn strip(value: &Value, include_secret: bool) -> Option<Value> {
    let is_secret = |k: &Value| matches!(k, Value::Str(s) if s == "secret");
    match value {
        Value::Null => None,
        Value::Map(_) if value.get("secret").truthy() && !include_secret => None,
        Value::Map(entries) => Some(Value::Map(
            entries
                .iter()
                .filter(|(k, _)| !is_secret(k))
                .filter_map(|(k, v)| Some((k.clone(), strip(v, include_secret)?)))
                .collect(),
        )),
        Value::List(items) => Some(Value::List(
            items
                .iter()
                .filter_map(|v| strip(v, include_secret))
                .collect(),
        )),
        other => Some(other.clone()),
    }
}

/// 1 Enhancement at 3 dots, plus 1 for each dot above 3 (p. 45).
pub fn specialty_value(rating: i64) -> i64 {
    (rating - 2).max(1)
}

/// Collects everything wrong with a sheet, so a player can fix it all at once.
#[derive(Default)]
struct Check {
    problems: Vec<String>,
    warnings: Vec<String>,
}

impl Check {
    fn problem(&mut self, text: String) {
        self.problems.push(text);
    }

    fn number(
        &mut self,
        value: &Value,
        place: &str,
        low: i64,
        high: i64,
        default: Option<i64>,
    ) -> i64 {
        let number = match value {
            Value::Null => None,
            Value::Str(s) if s.is_empty() => None,
            Value::Int(n) => Some(*n),
            other => match whole_number(&other.show()) {
                Some(n) => Some(n),
                None => {
                    self.problem(format!(
                        "{place} should be a number, not {}.",
                        other.quoted()
                    ));
                    return low;
                }
            },
        };
        match number {
            None => default.unwrap_or_else(|| {
                self.problem(format!("{place} needs a number from {low} to {high}."));
                low
            }),
            Some(n) if n < low.into() || n > high.into() => {
                self.problem(format!(
                    "{place} is {n}, but it must be from {low} to {high}."
                ));
                if n < low.into() { low } else { high }
            }
            Some(n) => n as i64,
        }
    }

    /// The filled-in entries of a list section, with their numbers.
    fn entries<'a>(&mut self, data: &'a Value, section: &str) -> Vec<(usize, &'a Value)> {
        let mut out = Vec::new();
        for (i, item) in listed(data.get(section)).into_iter().enumerate() {
            if !matches!(item, Value::Map(_)) {
                self.problem(format!(
                    "{section} entry {} should have named fields, like name: and skill:.",
                    i + 1
                ));
            } else if !trimmed(item.get("name")).is_empty() {
                out.push((i + 1, item));
            }
        }
        out
    }

    /// A section of named fields. Anything else there is a problem.
    fn fields<'a>(&mut self, data: &'a Value, section: &str) -> Vec<(String, &'a Value)> {
        match data.get(section) {
            Value::Map(entries) => entries.iter().map(|(k, v)| (norm(&k.text()), v)).collect(),
            value => {
                if value.truthy() {
                    self.problem(format!("{section} should have named fields, one per line."));
                }
                Vec::new()
            }
        }
    }

    fn ratings<const N: usize>(
        &mut self,
        data: &Value,
        section: &str,
        keys: [&'static str; N],
        low: i64,
        what: &str,
    ) -> Vec<(&'static str, i64)> {
        let fields = self.fields(data, section);
        let find = |key: &str| {
            fields
                .iter()
                .rev()
                .find(|(k, _)| k == key)
                .map_or(&yaml::NULL, |(_, v)| *v)
        };
        let out = keys.map(|key| {
            (
                key,
                self.number(find(key), &format!("{section}.{key}"), low, 5, None),
            )
        });
        let mut seen: Vec<&str> = Vec::new();
        for (key, _) in &fields {
            if !keys.contains(&key.as_str()) && !seen.contains(&key.as_str()) {
                self.problem(format!("{section}.{key} isn't a Trinity Continuum {what}."));
                seen.push(key);
            }
        }
        out.to_vec()
    }
}

/// Read a whole number, allowing spaces around it and underscores between digits.
fn whole_number(text: &str) -> Option<i128> {
    let text = text.trim();
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    let tidy = !digits.starts_with('_') && !digits.ends_with('_') && !digits.contains("__");
    if !tidy || digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit() || c == '_') {
        return None;
    }
    text.replace('_', "").parse().ok()
}

/// A section as a list, without blank entries. A single value counts as a list of one.
fn listed(value: &Value) -> Vec<&Value> {
    let blank = |v: &Value| match v {
        Value::Null => true,
        Value::Str(s) => s.is_empty(),
        Value::Map(entries) => entries.is_empty(),
        _ => false,
    };
    match value {
        Value::Null => Vec::new(),
        Value::List(items) => items.iter().filter(|v| !blank(v)).collect(),
        other => vec![other],
    }
}

/// No bonus was filled in: blank or zero.
fn no_bonus(value: &Value) -> bool {
    !matches!(value, Value::List(_) | Value::Map(_)) && !value.truthy()
}

pub fn parse(text: &str) -> Result<Sheet, SheetError> {
    if text.len() > MAX_FILE_BYTES {
        return fail("The file is too big for a character sheet.");
    }
    from_value(load(text)?.value)
}

fn load(text: &str) -> Result<yaml::Document, SheetError> {
    let document = yaml::read(text).map_err(|error| {
        let place = error
            .line
            .map(|n| format!(" near line {n}"))
            .unwrap_or_default();
        SheetError(vec![format!(
            "The file isn't valid YAML{place}. Check the indentation and quotes."
        )])
    })?;
    match document.value {
        Value::Map(_) => Ok(document),
        _ => fail("The file doesn't look like a character template."),
    }
}

fn from_value(data: Value) -> Result<Sheet, SheetError> {
    let mut check = Check::default();

    let char = data.get("character");
    if char.truthy() && !matches!(char, Value::Map(_)) {
        check.problem("character should have named fields, like name: and tier:.".into());
    }
    let name = trimmed(char.get("name"));
    if name.is_empty() {
        check.problem("character.name is empty.".into());
    }
    let given = char.get("tier");
    let mut tier = if given.truthy() {
        norm(&given.show())
    } else {
        "talent".into()
    };
    if target_for(&tier).is_none() {
        let all = TIERS.map(display).join(", ");
        check.problem(format!(
            "character.tier {} isn't one of: {all}.",
            given.quoted()
        ));
        tier = "talent".into();
    } else if tier != "talent" {
        check.warnings.push(format!(
            "Tier {} sets the target number, but powers for that tier aren't supported yet.",
            display(&tier)
        ));
    }

    let attributes = check.ratings(&data, "attributes", ATTRIBUTES, 1, "Attribute");
    let skills = check.ratings(&data, "skills", SKILLS, 0, "Skill");

    let mut bonuses: Vec<Bonus> = Vec::new();
    let mut specialties = Vec::new();
    for (i, item) in check.entries(&data, "specialties") {
        let skill = norm(&item.get("skill").text());
        let sname = trimmed(item.get("name"));
        let Some(dots) = rating(&skills, &skill) else {
            let given = item.get("skill").quoted();
            check.problem(format!(
                "specialties entry {i} names skill {given}, which isn't a Skill."
            ));
            continue;
        };
        if dots < 3 {
            check.warnings.push(format!(
                "Specialty {sname} needs 3 dots in {}. It counts as +1 for now.",
                display(&skill)
            ));
        }
        specialties.push((skill.clone(), sname.clone()));
        bonuses.push(Bonus {
            name: sname,
            value: specialty_value(dots),
            kind: Kind::Specialty,
            applies_to: format!("{} specialty, for other Skills", display(&skill)),
            secret: item.get("secret").truthy(),
            skill,
        });
    }

    let mut paths: Vec<Path> = Vec::new();
    for (_, item) in check.entries(&data, "paths") {
        let pname = trimmed(item.get("name"));
        let dots = check.number(
            item.get("rating"),
            &format!("Path {pname} rating"),
            1,
            5,
            Some(1),
        );
        let path_skills: Vec<String> = listed(item.get("skills"))
            .iter()
            .map(|s| norm(&s.text()))
            .collect();
        for s in &path_skills {
            if !SKILLS.contains(&s.as_str()) {
                check.problem(format!(
                    "Path {pname} lists {}, which isn't a Skill.",
                    quote(s)
                ));
            }
        }
        let contact = item.get("contact");
        let secret = item.get("secret").truthy();
        let cname = trimmed(contact.get("name"));
        if !cname.is_empty() {
            // A Contact adds its dots as Enhancement. Its dots come from the Path's dots, and start at 1 (p. 40).
            let place = format!("Path {pname} contact enhancement");
            let value = check.number(contact.get("enhancement"), &place, 0, 10, Some(1));
            if value > dots {
                check.warnings.push(format!(
                    "Contact {cname} adds {value} Enhancement, but a Contact's dots come from its Path's, and \
                     {pname} is rated {dots}."
                ));
            }
            if value != 0 {
                let tag = trimmed(contact.get("tag"));
                bonuses.push(Bonus {
                    name: cname,
                    value,
                    kind: Kind::Contact,
                    applies_to: if tag.is_empty() {
                        tag
                    } else {
                        format!("when the tag fits: {tag}")
                    },
                    secret: secret || contact.get("secret").truthy(),
                    skill: String::new(),
                });
            }
        }
        paths.push(Path {
            name: pname,
            kind: norm(&item.get("type").text()),
            rating: dots,
            skills: path_skills,
            contact: contact.clone(),
            secret,
        });
    }

    for (section, kind) in [
        ("edges", Kind::Edge),
        ("gear", Kind::Gear),
        ("weapons", Kind::Weapon),
    ] {
        for (i, item) in check.entries(&data, section) {
            let value = item.get("enhancement");
            if no_bonus(value) {
                continue;
            }
            let value = check.number(
                value,
                &format!("{section} entry {i} enhancement"),
                0,
                10,
                None,
            );
            bonuses.push(Bonus {
                name: trimmed(item.get("name")),
                value,
                kind,
                applies_to: trimmed(item.get("applies_to")),
                secret: item.get("secret").truthy(),
                skill: String::new(),
            });
        }
    }

    let mut skill_tricks = Vec::new();
    for (_, item) in check.entries(&data, "skill_tricks") {
        let place = format!("Skill Trick {} momentum", item.get("name").show());
        skill_tricks.push(Cost {
            name: trimmed(item.get("name")),
            cost: check.number(item.get("momentum"), &place, 0, 10, Some(1)),
            effect: item.get("effect").text(),
            skill: norm(&item.get("skill").text()),
            secret: item.get("secret").truthy(),
        });
    }

    let mut gifts = Vec::new();
    for (_, item) in check.entries(&data, "gifts") {
        let gname = trimmed(item.get("name"));
        let secret = item.get("secret").truthy();
        // A Gift with no cost listed is treated as free, like a passive bonus.
        let cost = check.number(
            item.get("inspiration"),
            &format!("Gift {gname} inspiration"),
            0,
            10,
            Some(0),
        );
        gifts.push(Cost {
            name: gname.clone(),
            cost,
            effect: item.get("effect").text(),
            skill: String::new(),
            secret,
        });
        let value = item.get("enhancement");
        if !no_bonus(value) {
            let value = check.number(value, &format!("Gift {gname} enhancement"), 0, 10, None);
            let mut note = trimmed(item.get("applies_to"));
            if cost != 0 {
                note = format!("{note} (Gift, spend {cost} Inspiration from /character)")
                    .trim()
                    .into();
            }
            bonuses.push(Bonus {
                name: gname,
                value,
                kind: Kind::Gift,
                applies_to: note,
                secret,
                skill: String::new(),
            });
        }
    }

    let mut seen: Vec<String> = Vec::new();
    for b in &bonuses {
        let key = norm(&b.name);
        if seen.contains(&key) {
            check.problem(format!(
                "Two bonuses are both called {}. Give them different names.",
                b.name
            ));
        }
        seen.push(key);
    }

    let raw_facets = data.get("facets");
    if raw_facets.truthy() && !matches!(raw_facets, Value::Map(_)) {
        check.problem("facets should have named fields, one per line.".into());
    }
    let facets = FACETS.map(|key| {
        let value = match raw_facets.get(key) {
            map @ Value::Map(_) => map.get("rating"),
            value => value,
        };
        (
            key,
            check.number(value, &format!("facets.{key}"), 0, 5, Some(0)),
        )
    });
    let inspiration = check.number(data.get("inspiration"), "inspiration", 0, 10, Some(0));
    let defense = check.number(data.get("defense"), "defense", 1, 10, Some(1));

    let mut setups = Vec::new();
    for (_, item) in check.entries(&data, "quick_rolls") {
        let qname = trimmed(item.get("name"));
        let attribute = norm(&item.get("attribute").text());
        let mut skill = norm(&item.get("skill").text());
        if !ATTRIBUTES.contains(&attribute.as_str()) {
            let given = item.get("attribute").quoted();
            check.problem(format!(
                "Saved roll setup {qname} needs an Attribute, not {given}."
            ));
        }
        if !SKILLS.contains(&skill.as_str()) {
            if paths.iter().any(|p| norm(&p.name) == skill) {
                skill = format!("path:{skill}");
            } else {
                let given = item.get("skill").quoted();
                check.problem(format!(
                    "Saved roll setup {qname} needs a Skill or Path name, not {given}."
                ));
            }
        }
        let mut names = Vec::new();
        for given in listed(item.get("bonuses")) {
            let key = norm(&given.text());
            let own_skill =
                |b: &&Bonus| norm(&b.name) == key && b.kind == Kind::Specialty && b.skill == skill;
            if !seen.contains(&key) {
                let given = given.quoted();
                check.problem(format!(
                    "Saved roll setup {qname} uses bonus {given}, which isn't on the sheet."
                ));
            } else if bonuses.iter().rfind(own_skill).is_some() {
                check.warnings.push(format!(
                    "Saved roll setup {qname} uses the Specialty {} on its own Skill. Specialties add Enhancement to \
                     other Skills, so it's left out of that roll.",
                    given.show()
                ));
                continue;
            }
            names.push(given.show());
        }
        setups.push(Setup {
            name: qname,
            attribute,
            skill,
            bonuses: names,
            note: item.get("note").text(),
        });
    }

    if !check.problems.is_empty() {
        return Err(SheetError(check.problems));
    }
    Ok(Sheet {
        name,
        short_name: trimmed(char.get("short_name")),
        tier,
        concept: char.get("concept").text(),
        image: char.get("image").text(),
        attributes,
        skills,
        specialties,
        paths,
        bonuses,
        skill_tricks,
        gifts,
        facets: facets.to_vec(),
        inspiration,
        defense,
        setups,
        warnings: check.warnings,
        raw: data,
    })
}

/// A typed pool, like "Presence + Persuasion", "7", or "The Family + Presence".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pool {
    pub label: String,
    pub dice: i64,
    pub attribute: Option<String>,
    pub skill: Option<String>,
}

pub fn parse_pool(text: &str, sheet: Option<&Sheet>) -> Result<Pool, SheetError> {
    let count = |s: &str| s.parse::<i64>().unwrap_or(i64::from(i32::MAX));
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    let text = text.trim();
    if text.is_empty() {
        return fail("Give a pool, like Presence + Persuasion or 7.");
    }
    if digits(text) {
        let dice = count(text);
        return Ok(Pool {
            label: format!("{dice} dice"),
            dice,
            attribute: None,
            skill: None,
        });
    }
    let Some(sheet) = sheet else {
        return fail("Named traits need a character with a sheet. Use a number for a plain pool.");
    };
    let mut pool = Pool {
        label: String::new(),
        dice: 0,
        attribute: None,
        skill: None,
    };
    let mut labels = Vec::new();
    for part in text
        .split(['+', ','])
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        if digits(part.strip_prefix('-').unwrap_or(part)) {
            pool.dice = pool.dice.saturating_add(count(part));
            labels.push(part.to_string());
            continue;
        }
        let key = norm(part);
        let Some(value) = sheet.trait_value(&key) else {
            return fail(format!(
                "{part} isn't an Attribute, Skill, or Path on {}'s sheet.",
                sheet.roll_name()
            ));
        };
        pool.dice = pool.dice.saturating_add(value);
        if ATTRIBUTES.contains(&key.as_str()) {
            labels.push(display(&key));
            pool.attribute = Some(key);
        } else if SKILLS.contains(&key.as_str()) {
            labels.push(display(&key));
            pool.skill = Some(key);
        } else if let Some(path) = sheet.path(key.strip_prefix("path:").unwrap_or(&key)) {
            labels.push(path.name.clone());
            pool.skill = Some(format!("path:{}", norm(&path.name)));
        }
    }
    pool.label = labels.join(" + ");
    pool.dice = pool.dice.max(0);
    Ok(pool)
}

// Saved roll setups. These edit the sheet's own text, so the player's comments and layout stay.

/// Add a saved roll setup to a sheet, or replace the one with the same name.
/// Returns the new text, the new sheet, and whether one was replaced.
pub fn save_setup(
    text: &str,
    sheet: &Sheet,
    setup: &Setup,
) -> Result<(String, Sheet, bool), SheetError> {
    let name = setup.name.trim();
    if name.is_empty() {
        return fail("Give the setup a name.");
    }
    let skill = match setup.skill.strip_prefix("path:") {
        None => display(&setup.skill),
        Some(key) => match sheet.paths.iter().find(|p| norm(&p.name) == key) {
            Some(path) => path.name.clone(),
            None => return fail("That Path isn't on the sheet anymore."),
        },
    };
    let field = |key: &str, value: &str| (Value::Str(key.into()), Value::Str(value.into()));
    let mut entry = vec![
        field("name", name),
        field("attribute", &display(&setup.attribute)),
        field("skill", &skill),
    ];
    if !setup.bonuses.is_empty() {
        let names = setup.bonuses.iter().cloned().map(Value::Str).collect();
        entry.push((Value::Str("bonuses".into()), Value::List(names)));
    }
    if !setup.note.trim().is_empty() {
        entry.push(field("note", setup.note.trim()));
    }
    let mut replaced = false;
    let (text, sheet) = edit_setups(text, |items| {
        let entry = Item {
            value: Value::Map(entry.clone()),
            lines: None,
        };
        if let Some(old) = items.iter_mut().find(|i| i.named(&norm(name))) {
            *old = entry;
            replaced = true;
        } else if items.len() >= MAX_SETUPS {
            return fail(format!(
                "A sheet can hold {MAX_SETUPS} saved roll setups. Remove one first."
            ));
        } else {
            items.push(entry);
        }
        Ok(())
    })?;
    Ok((text, sheet, replaced))
}

/// Remove saved roll setups by name.
pub fn remove_setups(text: &str, names: &[String]) -> Result<(String, Sheet), SheetError> {
    let gone: Vec<String> = names.iter().map(|n| norm(n)).collect();
    edit_setups(text, |items| {
        items.retain(|item| !gone.iter().any(|name| item.named(name)));
        Ok(())
    })
}

struct Item {
    value: Value,
    /// The entry's own lines in the file, comments included. None for a new one.
    lines: Option<Vec<String>>,
}

impl Item {
    fn named(&self, name: &str) -> bool {
        matches!(self.value, Value::Map(_)) && norm(&self.value.get("name").text()) == name
    }

    fn write(&self, indent: usize) -> Vec<String> {
        self.lines
            .clone()
            .unwrap_or_else(|| write_item(&self.value, indent))
    }
}

/// Write a list entry, one field per line.
fn write_item(value: &Value, indent: usize) -> Vec<String> {
    let pad = " ".repeat(indent);
    match value {
        Value::Map(fields) if !fields.is_empty() => fields
            .iter()
            .enumerate()
            .map(|(i, (k, v))| {
                let lead = if i == 0 { "- " } else { "  " };
                format!(
                    "{pad}{lead}{}: {}",
                    write_scalar(k, false),
                    write_scalar(v, false)
                )
            })
            .collect(),
        other => vec![format!("{pad}- {}", write_scalar(other, false))],
    }
}

fn edit_setups(
    text: &str,
    change: impl FnOnce(&mut Vec<Item>) -> Result<(), SheetError>,
) -> Result<(String, Sheet), SheetError> {
    const KEY: &str = "quick_rolls";
    let yaml::Document {
        value: Value::Map(mut data),
        place,
    } = load(text)?
    else {
        unreachable!("load checks")
    };
    let break_ = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text
        .split('\n')
        .map(|l| l.trim_end_matches('\r').to_string())
        .collect();

    // Find the section, and each entry's own lines when it's a plain dashed list.
    let at = data
        .iter()
        .position(|(k, _)| matches!(k, Value::Str(s) if s == KEY));
    let section = place.parts.chunks(2).rfind(|pair| {
        let key = &pair[0];
        lines
            .get(key.first_line.wrapping_sub(1))
            .is_some_and(|l| l.get(key.column..).is_some_and(|l| l.starts_with(KEY)))
    });
    let current = at.map_or(Value::Null, |i| data[i].1.clone());
    let values = if let Value::List(items) = &current {
        items.clone()
    } else {
        Vec::new()
    };
    let mut items: Vec<Item> = Vec::new();
    let (mut head, mut end, mut indent) = (lines.len(), lines.len(), 2);
    if let Some([key, value]) = section {
        head = key.first_line; // the line after the key, counting from 0
        end = if value.empty {
            head
        } else {
            value.last_line.max(head)
        };
        let dashed =
            matches!(current, Value::List(_)) && !value.flow && value.parts.len() == values.len();
        let mut from = head;
        for (i, entry) in values.into_iter().enumerate() {
            let own = dashed.then(|| {
                let to = value.parts[i].last_line.max(from + 1).min(lines.len());
                let own = lines[from..to].to_vec();
                from = to;
                own
            });
            items.push(Item {
                value: entry,
                lines: own,
            });
        }
        if let Some(first) = items.first_mut().and_then(|i| i.lines.as_mut()) {
            // Comments above the first entry belong to the section, not the entry.
            let notes = first
                .iter()
                .take_while(|l| l.trim().is_empty() || l.trim_start().starts_with('#'))
                .count();
            first.drain(..notes);
            head += notes;
            indent = first.first().map_or(2, |l| l.len() - l.trim_start().len());
        }
    }
    // Drop the template's blank example entry. A setup named `no` reads as false but isn't blank, so it stays.
    items.retain(|i| {
        let name = i.value.get("name");
        !matches!(i.value, Value::Map(_))
            || *name == Value::Bool(false)
            || !trimmed(name).is_empty()
    });
    change(&mut items)?;

    let list = Value::List(items.iter().map(|i| i.value.clone()).collect());
    match at {
        Some(i) => data[i].1 = list,
        None => data.push((Value::Str(KEY.into()), list)),
    }
    let wanted = Value::Map(data);

    let title = if items.is_empty() {
        format!("{KEY}: []")
    } else {
        format!("{KEY}:")
    };
    let mut body: Vec<String> = items.iter().flat_map(|i| i.write(indent)).collect();
    if let Some([key, _]) = section {
        let line = key.first_line - 1;
        if items.is_empty()
            || !lines[line]
                .trim_end()
                .trim_start_matches(KEY)
                .trim_start_matches(':')
                .trim_start()
                .is_empty()
        {
            let kept = lines[line]
                .split_once(" #")
                .filter(|_| end == key.first_line);
            lines[line] = kept.map_or(title.clone(), |(_, note)| format!("{title} #{note}"));
        }
        if lines
            .get(end)
            .is_some_and(|l| !l.trim().is_empty() && !l.starts_with([' ', '\t', '#']))
        {
            body.push(String::new());
        }
        lines.splice(head..end, body);
    } else {
        while lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
        lines.extend([String::new(), title]);
        lines.extend(body);
        lines.push(String::new());
    }
    let edited = lines.join(break_);

    // If the sheet is laid out in a way the edit didn't expect, write the whole thing out again instead.
    // That loses comments but never data.
    let new_text = match load(&edited) {
        Ok(new) if new.value == wanted => edited,
        _ => write_all(&wanted, break_),
    };
    let sheet = parse(&new_text)?;
    Ok((new_text, sheet))
}

fn write_all(data: &Value, break_: &str) -> String {
    let Value::Map(entries) = data else {
        unreachable!("sheets are maps")
    };
    let mut lines = Vec::new();
    for (key, value) in entries {
        let key = write_scalar(key, false);
        match value {
            Value::List(items) if !items.is_empty() => {
                lines.push(format!("{key}:"));
                lines.extend(items.iter().flat_map(|item| write_item(item, 2)));
            }
            Value::Map(fields) if !fields.is_empty() => {
                lines.push(format!("{key}:"));
                let one = |(k, v): &(Value, Value)| {
                    format!("  {}: {}", write_scalar(k, false), write_scalar(v, false))
                };
                lines.extend(fields.iter().map(one));
            }
            other => lines.push(format!("{key}: {}", write_scalar(other, false))),
        }
        lines.push(String::new());
    }
    lines.join(break_)
}
