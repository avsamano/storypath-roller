//! A stand-in for Discord, and people who click things in it.
//!
//! The real bot runs against a small server that keeps messages the way Discord does. Tests press buttons by the
//! words on them and read what each person would see.

mod server;

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use storypath_roller::db::{Character, Resources, Store};
use storypath_roller::dice::Faces;
use storypath_roller::discord::{Discord, Press};
use storypath_roller::game::App;
use storypath_roller::{bot, sheet};

pub use server::{Post, Server, gateway};

pub const SERVER: i64 = 1;
/// A campaign channel, a session thread in it, another thread, and the SG's log channel.
pub const GAME: i64 = 100;
pub const THREAD: i64 = 200;
pub const OTHER_THREAD: i64 = 201;
pub const LOG: i64 = 300;
/// A channel in the same server with no game yet.
pub const NEW_CHANNEL: i64 = 101;

/// The Storyguide, two players with characters, and someone without one.
pub const SG: i64 = 9;
pub const ANA: i64 = 11;
pub const BEA: i64 = 12;
pub const STRANGER: i64 = 13;

const SG_ROLE: i64 = 50;
const MARA: &str = include_str!("../../examples/mara.yaml");

/// Dice that land the way a test says. After those run out, they follow a fixed pattern.
#[derive(Clone, Default)]
struct Loaded(Arc<Mutex<(VecDeque<i64>, u32)>>);

impl Faces for Loaded {
    fn d10(&mut self) -> i64 {
        let mut dice = self.0.lock().unwrap();
        if let Some(face) = dice.0.pop_front() {
            return face;
        }
        dice.1 = dice.1.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7FFF_FFFF;
        i64::from((dice.1 >> 16) % 10) + 1
    }
}

/// The example character's sheet, with another name.
pub fn sheet_for(name: &str) -> String {
    let short = name.split(' ').next().unwrap_or(name);
    MARA.replace("name: Mara Okafor", &format!("name: {name}"))
        .replace("short_name: Mara", &format!("short_name: {short}"))
}

pub struct World {
    pub app: Arc<App>,
    pub discord: Server,
    dice: Loaded,
}

/// What someone did, as Discord reports it.
enum Kind {
    Command,
    Button,
    Form,
}

impl World {
    /// A server with nothing set up.
    pub async fn empty() -> Self {
        let discord = Server::start().await;
        let dice = Loaded::default();
        let store = Store::open(":memory:").unwrap();
        let client = Discord::new("test", Some(&discord.address));
        let app = App::new(store, client, Box::new(dice.clone()));
        app.discord.log_in().await.unwrap();
        app.discord.observe("GUILD_CREATE", &guild());
        Self { app, discord, dice }
    }

    /// A game with a log channel, and one active character each for Ana and Bea.
    pub async fn new() -> Self {
        let world = Self::empty().await;
        world
            .app
            .store()
            .setup_game(GAME, SERVER, Some(LOG))
            .unwrap();
        world.add("Ana One", Some(ANA));
        world.add("Bea Two", Some(BEA));
        world
    }

    /// The same, with a canon session running.
    pub async fn in_session() -> Self {
        let world = Self::new().await;
        world.start("canon", None);
        world
    }

    /// Start a session in the thread with everyone active in it. Returns its ID.
    pub fn start(&self, kind: &str, momentum: Option<i64>) -> i64 {
        let store = self.app.store();
        let cast = store.characters(GAME, Some(&["active"])).unwrap();
        let cast: Vec<i64> = cast.iter().map(|c| c.id).collect();
        store
            .start_session(THREAD, GAME, kind, &cast, momentum, true)
            .unwrap()
            .id
    }

    /// Add a character with the example sheet, or an NPC when nobody owns them.
    pub fn add(&self, name: &str, owner: Option<i64>) -> i64 {
        self.add_sheet(&sheet_for(name), owner)
    }

    pub fn add_sheet(&self, text: &str, owner: Option<i64>) -> i64 {
        let parsed = sheet::parse(text).unwrap();
        self.app
            .store()
            .save_character(GAME, owner, &parsed, text)
            .unwrap()
            .0
            .id
    }

    /// Set how the next dice land.
    pub fn dice(&self, faces: &[i64]) {
        self.dice.0.lock().unwrap().0 = faces.iter().copied().collect();
    }

    // The game as it stands

    pub fn momentum(&self) -> i64 {
        self.app
            .store()
            .active_session(THREAD)
            .unwrap()
            .expect("a session")
            .momentum
    }

    pub fn character(&self, name: &str) -> Character {
        self.app
            .store()
            .find_character(GAME, name)
            .unwrap()
            .expect("a character")
    }

    /// Someone's Inspiration and injuries, in the thread's session if there is one.
    pub fn resources(&self, name: &str) -> Resources {
        let c = self.character(name);
        let store = self.app.store();
        let session = store.active_session(THREAD).unwrap();
        store.resources(&c, session.as_ref()).unwrap()
    }

    // What people see

    /// The message only one person sees that changed most recently.
    pub fn private(&self, user: i64) -> Post {
        self.discord
            .private(user, |_| true)
            .expect("a private message")
    }

    /// The panel someone has open: the last one that changed, with something to press.
    pub fn panel(&self, user: i64) -> Post {
        self.discord
            .private(user, |p| !p.rows.is_empty())
            .expect("an open panel")
    }

    /// The newest post in the session thread, besides the pinned tracker.
    pub fn post(&self) -> Post {
        self.post_in(THREAD)
    }

    pub fn post_in(&self, channel: i64) -> Post {
        self.discord
            .last(|p| p.owner.is_none() && p.channel == channel && !p.pinned)
            .expect("a post")
    }

    /// The newest post with some words anywhere on it.
    pub fn post_with(&self, words: &str) -> Post {
        let found = self
            .discord
            .last(|p| p.owner.is_none() && p.text().contains(words));
        found.unwrap_or_else(|| panic!("nobody posted {words:?}"))
    }

    // What people do

    pub async fn command(&self, user: i64, channel: i64, name: &str) {
        self.act(
            user,
            channel,
            Kind::Command,
            json!({"id": "1", "name": name, "type": 1}),
            None,
        )
        .await;
    }

    /// Roll plain dice with /roll, pressing some buttons on the Adjust page first.
    pub async fn roll(&self, user: i64, dice: usize, more: &[&str]) {
        self.command(user, THREAD, "roll").await;
        self.press(user, "Adjust").await;
        self.press_all(user, &vec!["Dice +"; dice]).await;
        self.press_all(user, more).await;
        self.press(user, "Roll").await;
    }

    /// Press a button on someone's own panel.
    pub async fn press(&self, user: i64, label: &str) {
        self.press_on(user, &self.panel(user), label).await;
    }

    /// Press several, one after another.
    pub async fn press_all(&self, user: i64, labels: &[&str]) {
        for label in labels {
            self.press(user, label).await;
        }
    }

    pub async fn press_on(&self, user: i64, post: &Post, label: &str) {
        let post = self.discord.post(post.id);
        let button = post.button(label);
        assert!(
            button["disabled"] != true,
            "{label} is grayed out on:\n{}",
            post.text()
        );
        self.click(user, &post, button, None).await;
    }

    /// Pick from a menu on someone's own panel, by the words shown.
    pub async fn pick(&self, user: i64, menu: &str, choices: &[&str]) {
        let post = self.panel(user);
        let part = post.menu(menu);
        let value = |choice: &&str| {
            let options = part["options"].as_array().unwrap();
            let found = options
                .iter()
                .find(|o| o["label"].as_str().unwrap().starts_with(choice));
            found.unwrap_or_else(|| panic!("{menu} has no {choice}"))["value"].clone()
        };
        let values = choices.iter().map(value).collect();
        self.click(user, &post, part, Some(values)).await;
    }

    /// Pick people or channels.
    pub async fn pick_id(&self, user: i64, menu: &str, id: i64) {
        let post = self.panel(user);
        self.click(user, &post, post.menu(menu), Some(json!([id.to_string()])))
            .await;
    }

    /// Click part of a message. `values` is what was picked, for a menu.
    pub async fn click(&self, user: i64, post: &Post, part: &Value, values: Option<Value>) {
        let mut data = json!({"custom_id": part["custom_id"], "component_type": part["type"]});
        if let Some(values) = values {
            data["values"] = values;
        }
        self.discord.close_form(user);
        self.act(user, post.channel, Kind::Button, data, Some(post.id))
            .await;
    }

    /// Fill in the form someone has open. Boxes that aren't named keep what they had.
    pub async fn fill(&self, user: i64, typed: &[(&str, &str)]) {
        let (form, post, channel) = self.discord.take_form(user).expect("an open form");
        let mut left: HashMap<&str, &str> = typed.iter().copied().collect();
        let mut boxes = Vec::new();
        for label in form["components"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["type"] == 18)
        {
            let part = &label["component"];
            let name = part["custom_id"].as_str().unwrap();
            let value = left
                .remove(name)
                .or(part["value"].as_str())
                .unwrap_or_default();
            boxes.push(
                json!({"type": 18, "component": {"type": 4, "custom_id": name, "value": value}}),
            );
        }
        assert!(left.is_empty(), "the form has no {left:?}");
        let data = json!({"custom_id": form["custom_id"], "components": boxes});
        self.act(user, channel, Kind::Form, data, post).await;
    }

    /// Drop a file in the form someone has open.
    pub async fn upload(&self, user: i64, file: &[u8]) {
        let (form, post, channel) = self.discord.take_form(user).expect("an open form");
        let part = &form["components"][0]["component"];
        assert_eq!(part["type"], 19, "the form doesn't take a file");
        let url = self.discord.keep_file(file);
        let data = json!({
            "custom_id": form["custom_id"],
            "components": [{"type": 18, "component": {"type": 19, "custom_id": part["custom_id"], "values": ["7"]}}],
            "resolved": {"attachments": {"7": {"id": "7", "filename": "sheet.yaml", "size": file.len(), "url": url}}},
        });
        self.act(user, channel, Kind::Form, data, post).await;
    }

    async fn act(&self, user: i64, channel: i64, kind: Kind, data: Value, post: Option<i64>) {
        let kind = match kind {
            Kind::Command => 2,
            Kind::Button => 3,
            Kind::Form => 5,
        };
        let event = self.discord.interaction(user, channel, kind, data, post);
        bot::handle(&self.app, &Press::read(&event).unwrap()).await;
        assert!(self.discord.answered(&event), "a click got no answer");
        self.discord.check_layouts();
    }
}

fn parent(channel: i64) -> Option<i64> {
    (channel == THREAD || channel == OTHER_THREAD).then_some(GAME)
}

pub(crate) fn channel(id: i64) -> Value {
    if let Some(parent) = parent(id) {
        return json!({"id": id.to_string(), "type": 11, "guild_id": SERVER.to_string(), "parent_id": parent.to_string()});
    }
    let allow = (1u64 << 34).to_string();
    let sg = json!({"id": SG_ROLE.to_string(), "type": 0, "allow": allow, "deny": "0"});
    let grants = if id == LOG { json!([]) } else { json!([sg]) };
    json!({"id": id.to_string(), "type": 0, "guild_id": SERVER.to_string(), "permission_overwrites": grants})
}

pub(crate) fn guild() -> Value {
    let channels = [GAME, NEW_CHANNEL, LOG].map(channel);
    json!({"id": SERVER.to_string(), "channels": channels})
}

pub(crate) fn member(user: i64) -> Value {
    let roles = if user == SG {
        vec![SG_ROLE.to_string()]
    } else {
        vec![]
    };
    let name = match user {
        SG => "Storyguide",
        ANA => "Ana P",
        BEA => "Bea P",
        _ => "Someone",
    };
    json!({"roles": roles, "nick": name, "user": {"id": user.to_string(), "username": "user"}})
}

/// Every problem Discord would refuse a message for, and a few it wouldn't but phones would show badly.
pub fn layout_problems(post: &Post) -> Vec<String> {
    let mut problems = Vec::new();
    let mut check = |ok: bool, what: &str| {
        if !ok {
            problems.push(what.to_string());
        }
    };
    let length = |v: &Value| v.as_str().map_or(0, |t| t.chars().count());
    check(post.content.chars().count() <= 2000, "too much text");
    let mut total = 0;
    for card in &post.cards {
        let fields = card["fields"].as_array().cloned().unwrap_or_default();
        check(length(&card["title"]) <= 256, "a title that's too long");
        check(
            length(&card["description"]) <= 4096,
            "a card with too much text",
        );
        check(fields.len() <= 25, "too many sections");
        total +=
            length(&card["title"]) + length(&card["description"]) + length(&card["footer"]["text"]);
        for field in &fields {
            let (name, text) = (length(&field["name"]), length(&field["value"]));
            check(
                (1..=256).contains(&name) && (1..=1024).contains(&text),
                "a section that's empty or too long",
            );
            total += name + text;
        }
    }
    check(total <= 6000, "too much on its cards");
    check(post.rows.len() <= 5, "too many rows");
    let mut ids = HashSet::new();
    for row in &post.rows {
        let buttons = row.iter().filter(|part| part["type"] == 2).count();
        // Request posts have a button for each character. Everything else keeps to three.
        let request = row.iter().all(|part| {
            part["custom_id"]
                .as_str()
                .is_some_and(|id| id.starts_with("sp:req:"))
        });
        check(
            buttons <= if request { 5 } else { 3 },
            "too many buttons in a row",
        );
        check(
            !row.is_empty() && (buttons == row.len() || row.len() == 1),
            "a menu that shares its row",
        );
        for part in row {
            check(
                (1..=100).contains(&length(&part["custom_id"])),
                "a button ID that's too long",
            );
            check(
                ids.insert(part["custom_id"].clone()),
                "two parts with the same ID",
            );
            if part["type"] == 2 {
                check(
                    (1..=80).contains(&length(&part["label"])),
                    "a button label that's empty or too long",
                );
            }
            if part["type"] == 3 {
                let options = part["options"].as_array().unwrap();
                check(
                    (1..=25).contains(&options.len()),
                    "a menu with no choices or too many",
                );
                let values: HashSet<_> = options.iter().map(|o| &o["value"]).collect();
                check(
                    values.len() == options.len(),
                    "a menu with the same choice twice",
                );
                let fits = |o: &Value| length(&o["label"]) <= 100 && length(&o["value"]) <= 100;
                check(options.iter().all(fits), "a choice that's too long");
            }
        }
    }
    problems
}
