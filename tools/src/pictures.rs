//! Makes the pictures in the README and docs from the bot's real output.
//!
//! Each one plays through the real bot in the tests' stand-in for Discord, lays out the messages it sent, and takes a
//! picture of them with Chrome. Set CHROME to the browser's path if it isn't found.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use image::imageops::{FilterType, resize};
use image::{Rgb, RgbImage, Rgba, RgbaImage};
use storypath_roller::animation::{self, Animate, Entrant, Scene, Spinner};
use storypath_roller::canvas::Canvas;
use testkit::{ANA, BEA, GAME, Post, SERVER, SG, STRANGER, THREAD, World};

use crate::html::{self, message};

const REST: u16 = 350; // how long a repeating picture stays on the result, in hundredths of a second

type Problem<T> = Result<T, String>;

struct Shot {
    name: &'static str,
    body: String,
    dice: Option<Scene>,
}

pub fn make() -> Problem<()> {
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/images");
    let work = env::temp_dir().join(format!("pictures-{}", std::process::id()));
    fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    save_icon(&work.join("avatar.png"))?;
    let chrome = find_chrome()?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    for shot in runtime.block_on(shots()) {
        let data = take(&chrome, &work, &shot)?;
        fs::write(out.join(shot.name), data).map_err(|e| e.to_string())?;
        println!("wrote {}", shot.name);
    }
    for (name, scene, seed) in bare_dice() {
        let data = if scene.animate == Animate::Nothing {
            animation::render(&scene).data
        } else {
            let (mut frames, _) = animation::frames(&scene, Spinner(seed), |_| true);
            let last = frames.len() - 1;
            let timed = frames.drain(..).enumerate();
            let timed: Vec<_> = timed
                .map(|(i, f)| (f, if i == last { REST } else { animation::FRAME }))
                .collect();
            animation::to_gif(&timed)
        };
        fs::write(out.join(name), data).map_err(|e| e.to_string())?;
        println!("wrote {name}");
    }
    fs::remove_dir_all(work).map_err(|e| e.to_string())
}

// The game in the pictures

/// Mara and Jun are playing, Kai is away, and there's a Bouncer.
async fn table() -> World {
    let w = World::empty().await;
    w.app.store().setup_game(GAME, SERVER, None).unwrap();
    w.add("Mara Okafor", Some(ANA));
    w.add("Jun Reyes", Some(BEA));
    let kai = w.add("Kai Dalton", Some(STRANGER));
    w.app.store().set_status(kai, "away", None).unwrap();
    w.add("Bouncer", None);
    w
}

async fn session(momentum: i64) -> World {
    let w = table().await;
    w.start("canon", Some(momentum));
    w
}

/// Pick what to roll on the roll panel, without rolling it.
async fn ready(w: &World, attribute: &str, skill: &str, difficulty: usize) {
    w.command(ANA, THREAD, "roll").await;
    w.pick(ANA, "Attribute", &[attribute]).await;
    w.pick(ANA, "Skill or Path", &[skill]).await;
    w.press(ANA, "Adjust").await;
    w.press_all(ANA, &vec!["Diff +"; difficulty - 1]).await;
    w.press(ANA, "◂ Back").await;
}

async fn bluff(w: &World) {
    ready(w, "Manipulation", "Persuasion", 3).await;
    w.press(ANA, "Bonuses").await;
    w.pick(ANA, "Bonuses that apply", &["Skilled Liar"]).await;
    w.press_all(ANA, &["◂ Back", "Note"]).await;
    w.fill(ANA, &[("note", "Bluffing past the bouncer")]).await;
}

/// The SG asks for a roll nobody else knows the Difficulty of, and its player rolls it.
async fn hidden(w: &World, who: (i64, &str), difficulty: usize, bonus: Option<&str>, dice: &[i64]) {
    w.command(SG, THREAD, "sg").await;
    w.press_all(SG, &["Rolls", "Request a Roll"]).await;
    w.pick(SG, "Attribute", &["Intellect"]).await;
    w.pick(SG, "Skill or Path", &["Enigmas"]).await;
    w.press_all(SG, &["Options", "Hidden"]).await;
    w.press_all(SG, &vec!["Diff +"; difficulty - 1]).await;
    w.press(SG, "Send").await;
    w.press_on(who.0, &w.post(), &format!("Roll for {}", who.1))
        .await;
    if let Some(bonus) = bonus {
        w.press(who.0, "Bonuses").await;
        w.pick(who.0, "Bonuses that apply", &[bonus]).await;
    }
    w.dice(dice);
    w.press(who.0, "Roll").await;
}

fn chains(rolled: &[&[i64]]) -> Vec<Vec<i64>> {
    rolled.iter().map(|chain| chain.to_vec()).collect()
}

async fn shots() -> Vec<Shot> {
    let mut shots = Vec::new();
    let mut add = |name, body, dice| shots.push(Shot { name, body, dice });
    let still = |posts: &[Post]| posts.iter().map(|p| message(p, None)).collect::<String>();

    // The roll panel, then the roll as it lands
    let w = session(4).await;
    bluff(&w).await;
    add("roll-panel.png", still(&[w.panel(ANA)]), None);
    let rolled = chains(&[&[10, 7], &[9], &[7], &[5], &[3], &[1]]);
    w.dice(&rolled.concat());
    w.press(ANA, "Roll").await;
    let post = w.post();
    let scene = Scene::roll(&rolled, &[], 8);
    add(
        "roll-post.gif",
        message(&post, Some(size(&scene))),
        Some(scene),
    );
    add(
        "roll-result.png",
        still(&[Post {
            content: String::new(),
            ..post
        }]),
        None,
    );

    // The character panel, before and after there's a character
    let w = session(4).await;
    w.command(ANA, THREAD, "character").await;
    w.press(ANA, "Injuries").await;
    w.pick(ANA, "Take a Condition", &["Bruised"]).await;
    w.press_all(ANA, &["◂ Back", "Inspiration", "Spend"]).await;
    w.fill(ANA, &[("reason", "Dramatic Editing")]).await;
    w.command(ANA, THREAD, "character").await;
    add("character-panel.png", still(&[w.panel(ANA)]), None);
    let w = World::empty().await;
    w.app.store().setup_game(GAME, SERVER, None).unwrap();
    w.command(ANA, GAME, "character").await;
    add("character-new.png", still(&[w.panel(ANA)]), None);
    w.press(ANA, "Get Template").await;
    add("get-template.png", still(&[w.private(ANA)]), None);

    // A roll waiting on a Momentum vote, and a spend that isn't for a roll
    let w = session(5).await;
    let kai = w.character("Kai Dalton").id;
    w.app.store().set_status(kai, "active", None).unwrap();
    let everyone: Vec<i64> = ["Mara Okafor", "Jun Reyes", "Kai Dalton"]
        .iter()
        .map(|n| w.character(n).id)
        .collect();
    let now = w.app.store().active_session(THREAD).unwrap().unwrap().id;
    w.app.store().set_cast(now, &everyone).unwrap();
    ready(&w, "Presence", "Persuasion", 3).await;
    w.press_all(ANA, &["Adjust", "Mom +", "Mom +"]).await;
    w.dice(&[9, 5, 3, 8, 2, 6, 9, 10, 8]);
    w.press(ANA, "Roll").await;
    let roll = Post {
        content: String::new(),
        ..w.post()
    };
    w.command(BEA, THREAD, "character").await;
    w.press(BEA, "Momentum").await;
    w.pick(BEA, "Skill Trick", &["Already Inside"]).await;
    w.press(BEA, "Start vote").await;
    w.press_on(ANA, &w.post(), "Approve").await;
    add("momentum-vote.png", still(&[roll, w.post()]), None);

    // The SG's panel
    let w = session(5).await;
    w.command(BEA, THREAD, "character").await;
    w.press(BEA, "Momentum").await;
    w.pick(BEA, "Skill Trick", &["Already Inside"]).await;
    w.press(BEA, "Start vote").await;
    w.command(SG, THREAD, "sg").await;
    add("sg-panel.png", still(&[w.panel(SG)]), None);
    w.press(SG, "Players").await;
    add("sg-players.png", still(&[w.panel(SG)]), None);

    // A roll request, and what it posts
    let w = session(4).await;
    w.command(SG, THREAD, "sg").await;
    w.press_all(SG, &["Rolls", "Request a Roll"]).await;
    w.pick(SG, "Attribute", &["Manipulation"]).await;
    w.pick(SG, "Skill or Path", &["Persuasion"]).await;
    w.press_all(SG, &["Options", "Diff +", "Comp +", "Note"])
        .await;
    w.fill(SG, &[("note", "Getting past the doorman")]).await;
    w.press(SG, "◂ Back").await;
    let panel = w.panel(SG);
    w.press(SG, "Send").await;
    add("request.png", still(&[panel, w.post()]), None);

    // A hidden result, and what the SG button shows
    let w = session(4).await;
    hidden(&w, (BEA, "Jun"), 4, Some("Dee"), &[9, 8, 4, 10, 3]).await;
    let post = w.post();
    w.press_on(SG, &post, "SG").await;
    add(
        "sg-view.png",
        still(&[
            Post {
                content: String::new(),
                ..post
            },
            w.private(SG),
        ]),
        None,
    );

    // Initiative
    let w = session(4).await;
    let entrants = [
        ("Jun", chains(&[&[2], &[5], &[7], &[4]])),
        ("Mara", chains(&[&[3], &[9], &[10, 8], &[6]])),
        ("Bouncer", chains(&[&[9], &[2], &[10, 3], &[5]])),
        ("Thug", chains(&[&[4], &[8], &[1], &[3], &[5]])),
    ];
    w.command(SG, THREAD, "sg").await;
    w.press(SG, "Initiative").await;
    w.pick(SG, "NPCs from the roster", &["Bouncer"]).await;
    w.press(SG, "Add NPC").await;
    w.fill(SG, &[("name", "Thug"), ("pool", "5")]).await;
    w.dice(
        &entrants
            .iter()
            .flat_map(|(_, dice)| dice.concat())
            .collect::<Vec<_>>(),
    );
    w.press(SG, "Roll").await;
    let entrants = entrants.map(|(name, dice)| Entrant {
        name: name.into(),
        dice,
        target: 8,
    });
    let scene = Scene::initiative(&entrants);
    add(
        "initiative.gif",
        message(&w.post(), Some(size(&scene))),
        Some(scene),
    );

    // Starting a session
    let w = table().await;
    w.command(SG, THREAD, "sg").await;
    w.press_all(SG, &["Session", "Start ▸", "Start"]).await;
    add("session-start.png", still(&[w.post()]), None);

    // How results look
    let mut results = String::new();
    let kinds: [(&str, &str, &str, usize, &[i64]); 3] = [
        (
            "Success",
            "Dexterity",
            "Larceny",
            2,
            &[9, 8, 6, 3, 10, 2, 5],
        ),
        ("Failure", "Cunning", "Enigmas", 2, &[7, 5, 9, 2, 3]),
        ("Botch", "Might", "Athletics", 2, &[1, 3, 5]),
    ];
    let mut result = |name: &str, w: &World| {
        results += &format!(
            r#"<div><div class="label">{name}</div>{}</div>"#,
            html::card(&w.post().cards[0])
        );
    };
    for (name, attribute, skill, difficulty, dice) in kinds {
        let w = session(2).await;
        ready(&w, attribute, skill, difficulty).await;
        w.dice(dice);
        w.press(ANA, "Roll").await;
        result(name, &w);
    }
    let w = session(2).await;
    hidden(&w, (ANA, "Mara"), 2, None, &[9, 4, 8, 2]).await;
    result("Hidden Difficulty", &w);
    add(
        "results.png",
        format!(r#"<div class="grid">{results}</div>"#),
        None,
    );
    shots
}

/// Dice pictures on their own, as the bot draws them.
fn bare_dice() -> Vec<(&'static str, Scene, u64)> {
    let four = chains(&[&[9], &[5], &[3], &[8]]);
    let momentum = chains(&[&[10, 2], &[8]]);
    let mut rejected = Scene::roll(&four, &momentum, 8);
    (rejected.rejected, rejected.animate) = (true, Animate::Nothing);
    let exploding = chains(&[&[10, 10, 4], &[9], &[3], &[10, 8], &[1], &[6], &[5], &[9]]);
    vec![
        (
            "dice-roll.gif",
            Scene::roll(&chains(&[&[9], &[3], &[8], &[1], &[6], &[7]]), &[], 8),
            1,
        ),
        ("dice-explosions.gif", Scene::roll(&exploding, &[], 8), 3),
        ("dice-momentum.gif", Scene::roll(&four, &momentum, 8), 5),
        ("dice-rejected.png", rejected, 1),
    ]
}

// Taking the pictures

fn find_chrome() -> Problem<PathBuf> {
    let usual = [
        "/usr/bin/google-chrome",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
    ];
    let found = env::var_os("CHROME")
        .map(PathBuf::from)
        .or_else(|| usual.iter().map(PathBuf::from).find(|p| p.exists()));
    found.ok_or_else(|| "This needs Chrome or Chromium. Set CHROME to its path.".into())
}

fn size(scene: &Scene) -> (usize, usize) {
    let (first, _) = animation::frames(scene, Spinner(1), |f| f == 0);
    (first[0].width, first[0].height)
}

fn run(chrome: &Path, work: &Path, more: &[String]) -> Problem<Vec<u8>> {
    let page = format!("file://{}", work.join("page.html").display());
    let done = Command::new(chrome)
        .args([
            "--headless",
            "--no-sandbox",
            "--disable-gpu",
            "--hide-scrollbars",
            "--force-device-scale-factor=2",
        ])
        .arg(format!("--user-data-dir={}", work.join("chrome").display()))
        .args(more)
        .arg(page)
        .output()
        .map_err(|e| format!("Couldn't start {}: {e}", chrome.display()))?;
    if done.status.success() {
        Ok(done.stdout)
    } else {
        Err(String::from_utf8_lossy(&done.stderr).into())
    }
}

fn take(chrome: &Path, work: &Path, shot: &Shot) -> Problem<Vec<u8>> {
    fs::write(work.join("page.html"), html::page(&shot.body)).map_err(|e| e.to_string())?;
    // Ask how big everything is, then take a picture with room to spare and trim it.
    let window = |height: usize| format!("--window-size={},{height}", html::WIDTH + 40);
    let page = run(chrome, work, &[window(800), "--dump-dom".into()])?;
    let page = String::from_utf8_lossy(&page);
    let title = page
        .split("<title>")
        .nth(1)
        .and_then(|t| t.split("</title>").next())
        .ok_or("the page has no sizes")?;
    let sizes: Vec<Vec<f64>> = serde_json::from_str(title).map_err(|e| e.to_string())?;
    let double = |n: f64| (n * 2.0).round() as u32;
    let file = work.join("shot.png");
    let tall = sizes[0][3].ceil() as usize + 200;
    run(
        chrome,
        work,
        &[window(tall), format!("--screenshot={}", file.display())],
    )?;
    let full = image::open(&file).map_err(|e| e.to_string())?.to_rgb8();
    let mut chat =
        image::imageops::crop_imm(&full, 0, 0, double(sizes[0][2]), double(sizes[0][3])).to_image();
    let Some(scene) = &shot.dice else {
        return Ok(animation::to_png(&canvas(&chat)));
    };
    // Put each frame of the dice where they go. Every other one keeps these big pictures to a sensible size.
    let [x, y, w, h] = [0, 1, 2, 3].map(|i| double(sizes[1][i]));
    let (dice, count) = animation::frames(scene, Spinner(4), |_| true);
    let last = count - 1;
    let mut frames = Vec::new();
    for (i, frame) in dice
        .iter()
        .enumerate()
        .filter(|(i, _)| i % 2 == 1 || *i == last)
    {
        let pixels = frame.pixels.as_flattened().to_vec();
        let frame = RgbImage::from_raw(frame.width as u32, frame.height as u32, pixels)
            .ok_or("a broken frame")?;
        image::imageops::replace(
            &mut chat,
            &resize(&frame, w, h, FilterType::Lanczos3),
            x.into(),
            y.into(),
        );
        frames.push((
            canvas(&chat),
            if i == last {
                REST
            } else {
                animation::FRAME * 2
            },
        ));
    }
    Ok(animation::to_gif(&frames))
}

fn canvas(img: &RgbImage) -> Canvas {
    let mut out = Canvas::new(img.width() as usize, img.height() as usize, [0; 3]);
    for (to, Rgb(from)) in out.pixels.iter_mut().zip(img.pixels()) {
        *to = *from;
    }
    out
}

/// The bot's icon, cut to a circle.
fn save_icon(path: &Path) -> Problem<()> {
    let icon = animation::icon(160);
    let middle = icon.width as f64 / 2.0;
    let img = RgbaImage::from_fn(icon.width as u32, icon.height as u32, |x, y| {
        let [r, g, b] = icon.pixels[y as usize * icon.width + x as usize];
        let far = (f64::from(x) + 0.5 - middle).hypot(f64::from(y) + 0.5 - middle);
        Rgba([r, g, b, if far <= middle { 255 } else { 0 }])
    });
    img.save(path).map_err(|e| e.to_string())
}
