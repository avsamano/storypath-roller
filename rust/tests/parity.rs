//! The Rust rules must give exactly what the Python version gives.
//! Run `python rust/parity/make_cases.py` from the repository root first.

use serde_json::{Value, json, to_value};
use storypath_roller::{dice, momentum};

struct Preset(std::vec::IntoIter<i64>);

impl dice::Faces for Preset {
    fn d10(&mut self) -> i64 {
        self.0
            .next()
            .expect("asked for more dice than the Python version rolled")
    }
}

fn cases() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/target/parity/rules.json");
    let text = std::fs::read_to_string(path).expect("run python rust/parity/make_cases.py first");
    serde_json::from_str(&text).unwrap()
}

#[test]
fn rolls_match_python() {
    let cases = cases();
    let rolls = cases["rolls"].as_array().unwrap();
    assert!(rolls.len() >= 20_000);
    for case in rolls {
        let spec: dice::RollSpec = serde_json::from_value(case["spec"].clone()).unwrap();
        let faces: Vec<i64> = serde_json::from_value(case["faces"].clone()).unwrap();
        let mut faces = Preset(faces.into_iter());
        let result = dice::perform(spec, &mut faces);
        assert_eq!(faces.0.len(), 0, "rolled fewer dice than Python: {case}");
        assert_eq!(to_value(&result).unwrap(), case["result"]);
        assert_eq!(
            to_value(result.outcome(false)).unwrap(),
            case["without"],
            "{case}"
        );
        assert_eq!(
            to_value(result.outcome(true)).unwrap(),
            case["with"],
            "{case}"
        );
        assert_eq!(json!(dice::format_chains(&result.base)), case["text"]);
        // A saved roll loads back the same.
        let loaded: dice::RollResult = serde_json::from_value(case["result"].clone()).unwrap();
        assert_eq!(loaded, result);
    }
}

#[test]
fn momentum_matches_python() {
    let cases = cases();
    for case in cases["pools"].as_array().unwrap() {
        let n = |key: &str| case[key].as_i64().unwrap();
        assert_eq!(
            momentum::add(n("pool"), n("amount"), n("players")),
            n("add"),
            "{case}"
        );
        assert_eq!(momentum::cap(n("players")), n("cap"));
        assert_eq!(momentum::starting_pool(n("players")), n("start"));
        assert_eq!(momentum::max_spend(n("pool")), n("spend"));
    }
    for case in cases["consolation"].as_array().unwrap() {
        let (failed, botch) = (case[0].as_bool().unwrap(), case[1].as_bool().unwrap());
        assert_eq!(
            momentum::consolation(failed, botch),
            case[2].as_i64().unwrap()
        );
    }
}

#[test]
fn old_rolls_without_newer_fields_still_load() {
    let old = json!({"spec": {"label": "x", "pool": 2}, "base": [[9], [3]]});
    let roll: dice::RollResult = serde_json::from_value(old).unwrap();
    assert_eq!(
        (roll.spec.target, roll.spec.again, roll.spec.difficulty),
        (8, 10, 1)
    );
    assert!(roll.outcome(false).succeeded);
}

#[test]
fn system_dice_are_even() {
    use dice::Faces;
    let rolls = 200_000;
    let mut counts = [0u32; 10];
    for _ in 0..rolls {
        counts[dice::System.d10() as usize - 1] += 1;
    }
    for (i, &count) in counts.iter().enumerate() {
        let share = f64::from(count) / f64::from(rolls);
        // About seven standard deviations either way, so a fair die essentially never fails this.
        assert!(
            (share - 0.1).abs() < 0.005,
            "face {} came up {share}",
            i + 1
        );
    }
}
