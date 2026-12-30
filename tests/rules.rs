//! The dice and Momentum rules, checked against results recorded from version 0.4.5, plus a few by hand.

use serde_json::{Value, json, to_value};
use storypath_roller::{dice, momentum};

struct Preset(std::vec::IntoIter<i64>);

impl dice::Faces for Preset {
    fn d10(&mut self) -> i64 {
        self.0
            .next()
            .expect("asked for more dice than the recorded roll used")
    }
}

fn cases() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/recorded/rules.json");
    let text = std::fs::read_to_string(path).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn recorded_rolls_match() {
    let cases = cases();
    let rolls = cases["rolls"].as_array().unwrap();
    assert!(rolls.len() >= 200);
    for case in rolls {
        let spec: dice::RollSpec = serde_json::from_value(case["spec"].clone()).unwrap();
        let faces: Vec<i64> = serde_json::from_value(case["faces"].clone()).unwrap();
        let mut faces = Preset(faces.into_iter());
        let result = dice::perform(spec, &mut faces);
        assert_eq!(faces.0.len(), 0, "rolled fewer dice than recorded: {case}");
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
fn recorded_momentum_matches() {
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

#[test]
fn enhancement_needs_a_success() {
    let none = dice::resolve(0, false, 3, 1, &[]);
    assert!(none.failed() && none.total == 0 && !none.botch);
    let one = dice::resolve(1, false, 3, 2, &[]);
    assert_eq!(
        (one.total, one.leftover, one.degree),
        (4, 2, Some("Well Done"))
    );
}

#[test]
fn a_one_makes_a_failure_a_botch() {
    assert!(dice::resolve(0, true, 0, 1, &[]).botch);
    assert!(!dice::resolve(1, true, 0, 2, &[]).botch); // it had a success
}

#[test]
fn complications_are_bought_off_when_theres_enough() {
    let enough = dice::resolve(4, false, 0, 1, &[2]);
    assert!(enough.complications_bought && enough.leftover == 1);
    let short = dice::resolve(2, false, 0, 1, &[2]);
    assert!(short.succeeded && !short.complications_bought && short.leftover == 1);
}

#[test]
fn tens_roll_again() {
    struct Preset(Vec<i64>);
    impl dice::Faces for Preset {
        fn d10(&mut self) -> i64 {
            self.0.remove(0)
        }
    }
    let mut faces = Preset(vec![10, 10, 3, 9]);
    assert_eq!(
        dice::roll_pool(2, 10, &mut faces),
        [vec![10, 10, 3], vec![9]]
    );
    let mut faces = Preset(vec![9, 8]);
    assert_eq!(dice::roll_pool(1, 9, &mut faces), [vec![9, 8]]);
    assert_eq!(
        dice::count_successes(&[vec![7], vec![8]], dice::target_for("nova").unwrap()),
        2
    );
    assert_eq!(
        dice::count_successes(&[vec![7], vec![8]], dice::target_for("talent").unwrap()),
        1
    );
}
