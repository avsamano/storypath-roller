//! Sheets must load, fail, and save setups exactly as they do in the Python version.
//! Run `python rust/parity/make_sheets.py` from the repository root first.

use serde_json::{Value, json};
use storypath_roller::sheet::{self, Cost, Setup, Sheet, SheetError};

fn pairs(list: &[(&'static str, i64)]) -> Value {
    Value::Object(
        list.iter()
            .map(|(k, v)| (k.to_string(), json!(v)))
            .collect(),
    )
}

fn costs(list: &[Cost]) -> Vec<Value> {
    let one = |c: &Cost| json!({"name": c.name, "cost": c.cost, "effect": c.effect, "skill": c.skill, "secret": c.secret});
    list.iter().map(one).collect()
}

fn show(s: &Sheet) -> Value {
    json!({
        "name": s.name, "roll_name": s.roll_name(), "tier": s.tier, "target": s.target(), "concept": s.concept,
        "image": s.image, "attributes": pairs(&s.attributes), "skills": pairs(&s.skills),
        "specialties": s.specialties, "track": s.injury_track(), "facets": pairs(&s.facets),
        "paths": s.paths.iter().map(|p| json!([p.name, p.kind, p.rating, p.skills, p.secret])).collect::<Vec<_>>(),
        "bonuses": s.bonuses.iter().map(|b| json!({"name": b.name, "value": b.value, "kind": b.kind.name(),
            "applies_to": b.applies_to, "secret": b.secret, "skill": b.skill})).collect::<Vec<_>>(),
        "tricks": costs(&s.skill_tricks), "gifts": costs(&s.gifts), "inspiration": s.inspiration,
        "defense": s.defense, "warnings": s.warnings, "public": s.view(false).to_json(), "full": s.view(true).to_json(),
        "setups": s.setups.iter().map(|q| json!({"name": q.name, "attribute": q.attribute, "skill": q.skill,
            "bonuses": q.bonuses, "note": q.note})).collect::<Vec<_>>(),
        "for_aim": s.bonuses_for("aim").iter().map(|b| b.name.clone()).collect::<Vec<_>>(),
    })
}

/// Every place two results differ.
fn differences(at: &str, ours: &Value, python: &Value, found: &mut Vec<String>) {
    match (ours, python) {
        (Value::Object(a), Value::Object(b)) if a.keys().eq(b.keys()) => {
            a.iter()
                .for_each(|(k, v)| differences(&format!("{at}.{k}"), v, &b[k], found));
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            a.iter()
                .zip(b)
                .enumerate()
                .for_each(|(i, (x, y))| differences(&format!("{at}[{i}]"), x, y, found));
        }
        _ if ours != python => found.push(format!("{at}: ours {ours}, python {python}")),
        _ => {}
    }
}

/// Problems must match word for word, except which line a YAML error is near.
fn same(ours: Result<Value, SheetError>, python: &Value) -> Result<(), String> {
    let strip = |text: &str| {
        text.split_once(" near line ")
            .map_or(text.to_string(), |(a, b)| {
                format!("{a}{}", b.trim_start_matches(|c: char| c.is_ascii_digit()))
            })
    };
    if let (Ok(value), Some(expected)) = (&ours, python.get("ok")) {
        let mut found = Vec::new();
        differences("", value, expected, &mut found);
        return if found.is_empty() {
            Ok(())
        } else {
            Err(found.join("\n"))
        };
    }
    let ok = match (&ours, python) {
        (Err(SheetError(problems)), p) if p.get("problems").is_some() => {
            let theirs: Vec<String> = p["problems"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| strip(t.as_str().unwrap()))
                .collect();
            problems.iter().map(|t| strip(t)).collect::<Vec<_>>() == theirs
        }
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        Err(format!("ours: {ours:?}\npython: {python}"))
    }
}

#[test]
fn sheets_match_python() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/target/parity/sheets.json");
    let text = std::fs::read_to_string(path).expect("run python rust/parity/make_sheets.py first");
    let cases: Vec<Value> = serde_json::from_str(&text).unwrap();
    assert!(cases.len() >= 2_000);
    let mut wrong = Vec::new();
    for case in &cases {
        let text = case["text"].as_str().unwrap();
        let parsed = sheet::parse(text);
        let mut check = |what: &str, ours, python: &Value| {
            if let Err(why) = same(ours, python) {
                wrong.push(format!("== {what}\n{why}\n-- file\n{text}"));
            }
        };
        check(
            "load",
            parsed.as_ref().map(show).map_err(Clone::clone),
            &case["sheet"],
        );
        let Ok(sheet) = parsed else { continue };
        for pool in case["pools"].as_array().unwrap() {
            let ours = sheet::parse_pool(pool[0].as_str().unwrap(), Some(&sheet));
            check(
                "pool",
                ours.map(|p| json!([p.label, p.dice, p.attribute, p.skill])),
                &pool[1],
            );
        }
        if let Some(save) = case.get("save") {
            let arg = |i: usize| save["args"][i].as_str().unwrap().to_string();
            let setup = Setup {
                name: arg(0),
                attribute: arg(1),
                skill: arg(2),
                bonuses: serde_json::from_value(save["args"][3].clone()).unwrap(),
                note: arg(4),
            };
            let saved = sheet::save_setup(text, &sheet, &setup);
            check(
                "save",
                saved.map(|(_, new, replaced)| json!([show(&new), replaced])),
                &save["result"],
            );
        }
        if let Some(remove) = case.get("remove") {
            let names: Vec<String> = serde_json::from_value(remove["names"].clone()).unwrap();
            let removed = sheet::remove_setups(text, &names);
            check(
                "remove",
                removed.map(|(_, new)| show(&new)),
                &remove["result"],
            );
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differences, the first few:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(5)].join("\n")
    );
}

const MARA: &str = include_str!("../../examples/mara.yaml");

fn setup(name: &str) -> Setup {
    Setup {
        name: name.into(),
        attribute: "cunning".into(),
        skill: "enigmas".into(),
        bonuses: vec!["Bargaining".into()],
        note: "Eyes on: the details".into(),
    }
}

#[test]
fn saving_a_setup_changes_nothing_else() {
    let sheet = sheet::parse(MARA).unwrap();
    let (text, _, replaced) = sheet::save_setup(MARA, &sheet, &setup("Search the scene")).unwrap();
    assert!(!replaced);
    let added = "  - name: Search the scene\n    attribute: Cunning\n    skill: Enigmas\n    bonuses: [Bargaining]\n    \
                 note: \"Eyes on: the details\"\n";
    assert_eq!(text, MARA.replace("\nnotes:", &format!("{added}\nnotes:")));
    // Removing it again gives back the same file, byte for byte.
    let (back, _) = sheet::remove_setups(&text, &["search THE scene".into()]).unwrap();
    assert_eq!(back, MARA);
    // Windows line endings stay as they were.
    let windows = MARA.replace('\n', "\r\n");
    let (saved, _, _) = sheet::save_setup(&windows, &sheet, &setup("Search the scene")).unwrap();
    assert_eq!(saved, text.replace('\n', "\r\n"));
}

#[test]
fn hostile_files_are_refused() {
    let nested = format!("a: {}", "[".repeat(50_000));
    assert!(sheet::parse(&nested).is_err());
    let mut bomb = String::from("a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n");
    for i in 1..12 {
        let refs = vec![format!("*a{}", i - 1); 10].join(", ");
        bomb.push_str(&format!("a{i}: &a{i} [{refs}]\n"));
    }
    assert!(sheet::parse(&bomb).is_err());
    assert!(sheet::parse(&"x".repeat(sheet::MAX_FILE_BYTES + 1)).is_err());
}

#[test]
fn setups_the_python_version_gets_wrong() {
    let sheet = sheet::parse(MARA).unwrap();
    for word in ["no", "yes", "off", "2026-01-01", "007", "null", "~"] {
        let mut wanted = setup(word);
        wanted.note = word.into();
        let (_, new, _) = sheet::save_setup(MARA, &sheet, &wanted).unwrap();
        let last = new.setups.last().unwrap();
        assert_eq!((last.name.as_str(), last.note.as_str()), (word, word));
    }
    // A key written twice doesn't stop a save.
    let twice = MARA.replace("  cunning: 3\n", "  cunning: 3\n  cunning: 3\n");
    assert!(sheet::save_setup(&twice, &sheet, &setup("Search")).is_ok());
    // A section that isn't fields gets a readable problem.
    let SheetError(problems) =
        sheet::parse(&MARA.replace("character:\n", "character: 5\nother:\n")).unwrap_err();
    assert_eq!(
        problems[0],
        "character should have named fields, like name: and tier:."
    );
}
