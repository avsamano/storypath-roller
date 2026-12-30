//! Messages, buttons, menus, and forms, as the JSON Discord expects.

use serde_json::{Map, Value, json};

use crate::animation::Picture;

pub const GREEN: u32 = 0x2ECC71;
pub const RED: u32 = 0xE74C3C;
pub const GOLD: u32 = 0xF1C40F;
pub const BLURPLE: u32 = 0x5865F2;
pub const DARK_TEAL: u32 = 0x11806A;
pub const DARK_GOLD: u32 = 0xC27C0E;

/// Only the person who clicked sees it.
const PRIVATE: u64 = 64;

/// The first characters of some text, for places where Discord limits the length.
pub fn cut(text: &str, length: usize) -> String {
    text.chars().take(length).collect()
}

/// `reflective` to `Reflective`.
pub fn title(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or(String::new(), |c| {
        c.to_uppercase()
            .chain(chars.flat_map(char::to_lowercase))
            .collect()
    })
}

/// A titled part of a card.
#[derive(Clone, Debug)]
pub struct Section {
    pub name: String,
    pub text: String,
    /// Sits beside its neighbors instead of taking the whole width.
    pub narrow: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Embed {
    pub title: String,
    pub description: String,
    pub color: u32,
    pub fields: Vec<Section>,
    pub footer: String,
    pub thumbnail: String,
}

/// The most text Discord allows in one section.
const SECTION: usize = 1024;

impl Embed {
    pub fn section(&mut self, name: impl Into<String>, text: impl AsRef<str>) {
        let (name, text) = (name.into(), cut(text.as_ref(), SECTION));
        self.fields.push(Section {
            name,
            text,
            narrow: false,
        });
    }

    pub fn column(&mut self, name: impl Into<String>, text: impl AsRef<str>) {
        self.section(name, text);
        self.fields.last_mut().expect("just added").narrow = true;
    }

    pub fn json(&self) -> Value {
        let mut out = json!({"title": self.title, "color": self.color});
        if !self.description.is_empty() {
            out["description"] = json!(self.description);
        }
        if !self.fields.is_empty() {
            let field = |s: &Section| json!({"name": s.name, "value": s.text, "inline": s.narrow});
            out["fields"] = self.fields.iter().map(field).collect();
        }
        if !self.footer.is_empty() {
            out["footer"] = json!({"text": self.footer});
        }
        if !self.thumbnail.is_empty() {
            out["thumbnail"] = json!({"url": self.thumbnail});
        }
        out
    }
}

/// A message to post, or changes to one. In an edit, parts that aren't mentioned stay as they were.
#[derive(Clone, Debug, Default)]
pub struct Message {
    pub body: Map<String, Value>,
    pub file: Option<Picture>,
}

impl Message {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn text(text: impl Into<String>) -> Self {
        Self::new().content(text)
    }

    fn set(mut self, key: &str, value: Value) -> Self {
        self.body.insert(key.into(), value);
        self
    }

    pub fn content(self, text: impl Into<String>) -> Self {
        self.set("content", Value::String(text.into()))
    }

    pub fn embed(self, embed: &Embed) -> Self {
        self.set("embeds", json!([embed.json()]))
    }

    /// Buttons and menus, one list per row.
    pub fn rows(self, rows: Vec<Vec<Value>>) -> Self {
        let rows = rows.into_iter().filter(|row| !row.is_empty());
        let rows = rows.map(|row| json!({"type": 1, "components": row}));
        self.set("components", rows.collect())
    }

    /// Take the text, card, buttons, and files off, so only what's added after this is left.
    pub fn replace_all(self) -> Self {
        self.no_text()
            .set("embeds", json!([]))
            .set("components", json!([]))
            .set("attachments", json!([]))
    }

    pub fn no_text(self) -> Self {
        self.set("content", Value::Null)
    }

    /// Show names in the message without notifying anyone.
    pub fn quiet(self) -> Self {
        self.set("allowed_mentions", json!({"parse": []}))
    }

    /// Notify the people and roles it names.
    pub fn loud(self) -> Self {
        self.set("allowed_mentions", json!({"parse": ["users", "roles"]}))
    }

    pub fn private(self) -> Self {
        self.set("flags", json!(PRIVATE))
    }

    pub fn reply_to(self, message: i64) -> Self {
        self.set(
            "message_reference",
            json!({"message_id": message.to_string(), "fail_if_not_exists": false}),
        )
        .set(
            "allowed_mentions",
            json!({"parse": ["users"], "replied_user": false}),
        )
    }

    pub fn file(mut self, file: Option<Picture>) -> Self {
        if let Some(file) = &file {
            self = self.set("attachments", json!([{"id": 0, "filename": file.name}]));
        }
        self.file = file;
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Primary = 1,
    Secondary = 2,
    Success = 3,
    Danger = 4,
}

pub fn button(id: impl Into<String>, label: impl Into<String>, style: Style) -> Value {
    let (id, label): (String, String) = (id.into(), label.into());
    json!({"type": 2, "custom_id": id, "label": cut(&label, 80), "style": style as u8})
}

/// A button that stays gray and can't be pressed while `off`.
pub fn button_unless(
    off: bool,
    id: impl Into<String>,
    label: impl Into<String>,
    style: Style,
) -> Value {
    let mut button = button(id, label, style);
    button["disabled"] = json!(off);
    button
}

pub fn with_emoji(mut button: Value, emoji: &str) -> Value {
    button["emoji"] = json!({"name": emoji});
    button
}

#[derive(Clone, Debug, Default)]
pub struct Choice {
    pub label: String,
    pub value: String,
    pub description: String,
    pub picked: bool,
}

impl Choice {
    pub fn new(label: impl Into<String>, value: impl Into<String>, picked: bool) -> Self {
        let (label, value) = (label.into(), value.into());
        Self {
            label,
            value,
            picked,
            ..Self::default()
        }
    }

    pub fn about(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }
}

/// A menu to pick one thing from. Discord shows at most 25.
pub fn menu(id: impl Into<String>, placeholder: &str, choices: &[Choice]) -> Value {
    let option = |c: &Choice| {
        let mut out = json!({"label": cut(&c.label, 100), "value": c.value, "default": c.picked});
        if !c.description.is_empty() {
            out["description"] = json!(cut(&c.description, 100));
        }
        out
    };
    let options: Vec<Value> = choices.iter().take(25).map(option).collect();
    json!({"type": 3, "custom_id": id.into(), "placeholder": placeholder, "options": options})
}

/// A menu to pick any number of things from.
pub fn menu_of_many(id: impl Into<String>, placeholder: &str, choices: &[Choice]) -> Value {
    let mut menu = menu(id, placeholder, choices);
    menu["min_values"] = json!(0);
    menu["max_values"] = json!(choices.len().min(25));
    menu
}

/// One text box in a form.
#[derive(Clone, Debug)]
pub struct Field {
    pub id: &'static str,
    pub label: String,
    pub value: String,
    pub required: bool,
    pub max: u16,
    pub placeholder: &'static str,
    /// A line under the label.
    pub about: &'static str,
}

impl Field {
    pub fn new(id: &'static str, label: impl Into<String>, max: u16) -> Self {
        Self {
            id,
            label: label.into(),
            max,
            value: String::new(),
            required: true,
            placeholder: "",
            about: "",
        }
    }

    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }

    pub fn optional(mut self) -> Self {
        self.required = false;
        self
    }
}

/// A pop-up form. `intro` is a paragraph above the boxes.
pub fn form(id: impl Into<String>, title: &str, intro: &str, fields: &[Field]) -> Value {
    let mut parts = Vec::new();
    if !intro.is_empty() {
        parts.push(json!({"type": 10, "content": intro}));
    }
    for field in fields {
        let mut input = json!({"type": 4, "custom_id": field.id, "style": 1, "required": field.required,
            "max_length": field.max});
        if !field.value.is_empty() {
            input["value"] = json!(field.value);
        }
        if !field.placeholder.is_empty() {
            input["placeholder"] = json!(field.placeholder);
        }
        let mut label = json!({"type": 18, "label": field.label, "component": input});
        if !field.about.is_empty() {
            label["description"] = json!(field.about);
        }
        parts.push(label);
    }
    json!({"custom_id": id.into(), "title": cut(title, 45), "components": parts})
}

/// A pop-up form with a place to drop one file.
pub fn upload_form(id: impl Into<String>, title: &str) -> Value {
    let drop = json!({"type": 19, "custom_id": "file", "min_values": 1, "max_values": 1, "required": true});
    let label = json!({"type": 18, "label": "Character sheet (.yaml or .txt)", "description": "Your filled-in template",
        "component": drop});
    json!({"custom_id": id.into(), "title": cut(title, 45), "components": [label]})
}

/// A menu of everyone in the server, or of its text channels. Discord fills it in.
pub fn people_menu(id: impl Into<String>, placeholder: &str, optional: bool) -> Value {
    json!({"type": 5, "custom_id": id.into(), "placeholder": placeholder, "min_values": u8::from(!optional),
        "max_values": 1})
}

pub fn channel_menu(id: impl Into<String>, placeholder: &str) -> Value {
    json!({"type": 8, "custom_id": id.into(), "placeholder": placeholder, "channel_types": [0], "min_values": 1,
        "max_values": 1})
}
