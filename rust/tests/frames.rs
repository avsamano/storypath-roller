//! The dice have to look the way the Python version draws them, frame by frame.
//! Run `python rust/parity/make_frames.py` from the repository root first.

use std::collections::VecDeque;
use std::fs::File;
use std::io::BufReader;

use serde_json::Value;
use storypath_roller::animation::{self, Animate, Entrant, Scene, Spinner, Tumble};
use storypath_roller::canvas::Canvas;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/target/parity/frames");

/// The tumbling Python used.
#[derive(Clone)]
struct Recorded {
    spins: VecDeque<f64>,
    faces: VecDeque<i64>,
}

impl Tumble for Recorded {
    fn spin(&mut self) -> f64 {
        self.spins.pop_front().expect("more dice than Python drew")
    }

    fn face(&mut self) -> i64 {
        self.faces
            .pop_front()
            .expect("more tumbling than Python drew")
    }
}

fn read<T: serde::de::DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap()
}

fn scene(from: &Value) -> Scene {
    if let Some(people) = from["people"].as_array() {
        let person = |p: &Value| Entrant {
            name: read(&p[0]),
            dice: read(&p[1]),
            target: read(&p[2]),
        };
        return Scene::initiative(&people.iter().map(person).collect::<Vec<_>>());
    }
    let mut scene = Scene::roll(
        &read::<Vec<_>>(&from["base"]),
        &read::<Vec<_>>(&from["momentum"]),
        read(&from["target"]),
    );
    scene.rejected = read(&from["rejected"]);
    scene.animate = match from["animate"].as_str().unwrap() {
        "all" => Animate::All,
        "momentum" => Animate::Momentum,
        _ => Animate::Nothing,
    };
    scene
}

fn open(path: &str) -> Canvas {
    let mut reader = png::Decoder::new(BufReader::new(File::open(path).unwrap()))
        .read_info()
        .unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut data).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgb);
    let (width, height) = (info.width as usize, info.height as usize);
    Canvas {
        width,
        height,
        pixels: data.as_chunks::<3>().0[..width * height].to_vec(),
    }
}

/// How far apart two pictures are: the average difference, and the share of pixels that clearly differ. Only the
/// edges of letters should, since the two versions use different font libraries.
fn compare(a: &Canvas, b: &Canvas) -> (f64, f64) {
    let worst = |(x, y): (&[u8; 3], &[u8; 3])| (0..3).map(|c| x[c].abs_diff(y[c])).max().unwrap();
    let all: Vec<u8> = a.pixels.iter().zip(&b.pixels).map(worst).collect();
    let count = all.len() as f64;
    (
        all.iter().map(|&d| f64::from(d)).sum::<f64>() / count,
        all.iter().filter(|&&d| d > 60).count() as f64 / count,
    )
}

#[test]
fn frames_look_like_python() {
    let text = std::fs::read_to_string(format!("{DIR}/scenes.json"))
        .expect("run python rust/parity/make_frames.py first");
    let scenes: Value = serde_json::from_str(&text).unwrap();
    let mut problems = Vec::new();
    for (name, from) in scenes.as_object().unwrap() {
        let kept: Vec<usize> = read(&from["kept"]);
        let tumble = Recorded {
            spins: read(&from["spins"]),
            faces: read(&from["faces"]),
        };
        let (ours, count) = animation::frames(&scene(from), tumble, |f| kept.contains(&f));
        assert_eq!(
            count,
            read::<usize>(&from["count"]),
            "{name} has a different number of frames"
        );
        let mut worst = (0.0f64, 0.0f64, 0);
        for (frame, f) in ours.iter().zip(kept) {
            let theirs = open(&format!("{DIR}/{name}-{f}.png"));
            assert_eq!(
                (frame.width, frame.height),
                (theirs.width, theirs.height),
                "{name} is a different size"
            );
            let (average, clear) = compare(frame, &theirs);
            if clear > worst.1 {
                worst = (average, clear, f);
            }
        }
        println!(
            "{name}: worst frame {} differs by {:.2} on average, {:.2}% clearly",
            worst.2,
            worst.0,
            worst.1 * 100.0
        );
        if worst.0 > 1.5 || worst.1 > 0.01 {
            problems.push(name.clone());
        }
    }
    assert!(
        problems.is_empty(),
        "these don't look the same: {problems:?}"
    );
}

#[test]
fn files_play_and_rest_on_the_result() {
    let base = vec![vec![9], vec![10, 8], vec![3], vec![1]];
    let mut scene = Scene::roll(&base, &[vec![10, 2]], 8);
    let picture = animation::render_with(&scene, Spinner(1));
    assert_eq!(picture.name, "roll.gif");
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let mut file = options.read_info(picture.data.as_slice()).unwrap();
    assert_eq!(file.repeat(), gif::Repeat::Infinite);
    let (w, h) = (usize::from(file.width()), usize::from(file.height()));
    let mut shown = vec![[0u8; 3]; w * h];
    let (mut frames, mut resting) = (0, 0);
    while let Some(frame) = file.read_next_frame().unwrap() {
        for (i, pixel) in frame.buffer.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % usize::from(frame.width), i / usize::from(frame.width));
            shown[(y + usize::from(frame.top)) * w + x + usize::from(frame.left)] =
                [pixel[0], pixel[1], pixel[2]];
        }
        frames += 1;
        // Short enough that no viewer cuts them short, and ten minutes in all.
        assert!(frame.delay <= 100);
        resting += if frame.delay == 100 { 1 } else { 0 };
    }
    assert!(frames > 610 && resting >= 600);
    // What's left on screen is the finished roll.
    let (last, _) = animation::frames(&scene, Spinner(1), |f| f == frames - 601);
    let end = Canvas {
        width: w,
        height: h,
        pixels: shown,
    };
    let (average, clear) = compare(&end, &last[0]);
    assert!(average < 4.0 && clear < 0.002, "{average} {clear}");

    scene.animate = Animate::Nothing;
    let still = animation::render(&scene);
    assert_eq!(still.name, "roll.png");
    assert!(still.data.starts_with(b"\x89PNG"));
}

#[test]
fn any_roll_can_be_drawn() {
    let nobody = Scene::initiative(&[]);
    assert_eq!(animation::render(&nobody).name, "roll.gif");
    let odd = [
        vec![],
        vec![vec![]],
        vec![vec![10; 50]],
        vec![vec![5]; 60],
        vec![vec![10, 10, 1]; 12],
    ];
    for base in &odd {
        for animate in [Animate::All, Animate::Momentum, Animate::Nothing] {
            for momentum in [vec![], vec![vec![10, 10, 9], vec![1]]] {
                let mut scene = Scene::roll(base, &momentum, 8);
                (scene.animate, scene.rejected) = (animate, !momentum.is_empty());
                let (frames, count) = animation::frames(&scene, Spinner(3), |f| f % 40 == 0);
                assert!(!frames.is_empty() && count < 5_000);
            }
        }
    }
    let empty = Entrant {
        name: "Nobody 🎲".into(),
        dice: vec![],
        target: 8,
    };
    let one = Entrant {
        name: "Ana".into(),
        dice: vec![vec![9]],
        target: 8,
    };
    assert!(
        !animation::frames(&Scene::initiative(&[empty, one]), Spinner(1), |_| true)
            .0
            .is_empty()
    );
}
