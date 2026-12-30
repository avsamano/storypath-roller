//! Lays out messages the way Discord shows them, as a web page.

use regex_lite::Regex;
use serde_json::Value;
use testkit::{ANA, BEA, GAME, Post, STRANGER};

/// How wide the chat column and the dice picture are, before doubling.
pub const WIDTH: usize = 560;
pub const DICE: usize = 400;

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The parts of Discord's markdown that the bot uses.
fn markdown(text: &str) -> String {
    let player = |id: i64, name: &str| (format!("&lt;@{id}&gt;"), format!("@{name}"));
    let mentions = [
        player(ANA, "Alex"),
        player(BEA, "Sam"),
        player(STRANGER, "Jordan"),
        (format!("&lt;#{GAME}&gt;"), "#the-campaign".into()),
    ];
    let rules = [
        (
            r"&lt;(https?://[^&]+)&gt;",
            r#"<span class="link">$1</span>"#,
        ),
        (r"`([^`]+)`", "<code>$1</code>"),
        (r"\*\*(.+?)\*\*", "<b>$1</b>"),
        (r"\*(\S.*?)\*", "<i>$1</i>"),
        (r"~~(.+?)~~", "<s>$1</s>"),
        (r"&lt;t:\d+:R&gt;", "in 23 hours"),
    ]
    .map(|(find, put)| (Regex::new(find).unwrap(), put));
    let mut out = String::new();
    let mut code: Option<Vec<&str>> = None;
    for line in text.split('\n') {
        if line.starts_with("```") {
            code = match code {
                None => Some(Vec::new()),
                Some(lines) => {
                    out += &format!(r#"<pre class="code">{}</pre>"#, escape(&lines.join("\n")));
                    None
                }
            };
            continue;
        }
        if let Some(lines) = &mut code {
            lines.push(line);
            continue;
        }
        let mut line = escape(line);
        for (find, put) in &rules {
            line = find.replace_all(&line, *put).into_owned();
        }
        for (find, name) in &mentions {
            line = line.replace(find, &format!(r#"<span class="mention">{name}</span>"#));
        }
        let kinds = [("# ", "h1"), ("## ", "h2"), ("-# ", "sub")];
        let kind = kinds
            .iter()
            .find_map(|(mark, class)| Some((class, line.strip_prefix(mark)?)));
        out += &match kind {
            Some((class, rest)) => format!(r#"<div class="{class}">{rest}</div>"#),
            None if line.is_empty() => "<div>&nbsp;</div>".into(),
            None => format!("<div>{line}</div>"),
        };
    }
    out
}

pub fn card(card: &Value) -> String {
    let mut out = format!(
        r##"<div class="embed" style="border-left-color:#{:06x}">"##,
        card["color"].as_u64().unwrap_or(0)
    );
    if let Some(title) = card["title"].as_str() {
        out += &format!(r#"<div class="etitle">{}</div>"#, escape(title));
    }
    out += &markdown(card["description"].as_str().unwrap_or_default());
    for field in card["fields"].as_array().into_iter().flatten() {
        let part = |key: &str| field[key].as_str().unwrap_or_default();
        out += &format!(
            r#"<div class="fname">{}</div><div>{}</div>"#,
            escape(part("name")),
            markdown(part("value"))
        );
    }
    if let Some(footer) = card["footer"]["text"].as_str() {
        out += &format!(r#"<div class="foot">{}</div>"#, escape(footer));
    }
    out + "</div>"
}

/// A button, or a menu showing what's picked.
fn part(part: &Value) -> String {
    if part["type"] == 2 {
        let style =
            ["", "primary", "", "success", "danger"][part["style"].as_u64().unwrap_or(0) as usize];
        let off = if part["disabled"] == true { " off" } else { "" };
        let emoji = part["emoji"]["name"]
            .as_str()
            .map_or(String::new(), |e| format!("{e} "));
        let label = escape(part["label"].as_str().unwrap_or_default());
        return format!(r#"<div class="btn {style}{off}">{emoji}{label}</div>"#);
    }
    let options = part["options"].as_array().cloned().unwrap_or_default();
    let picked: Vec<&str> = options
        .iter()
        .filter(|o| o["default"] == true)
        .filter_map(|o| o["label"].as_str())
        .collect();
    let (class, text) = if picked.is_empty() {
        (
            " ph",
            part["placeholder"].as_str().unwrap_or("Select").to_string(),
        )
    } else {
        ("", picked.join(", "))
    };
    format!(
        r#"<div class="select{class}"><span>{}</span><span>⌄</span></div>"#,
        escape(&text)
    )
}

/// One message. `dice` is the size of the dice picture that goes on it later.
pub fn message(post: &Post, dice: Option<(usize, usize)>) -> String {
    let private = post.owner.is_some();
    let class = if private { " eph" } else { "" };
    let mut out = format!(
        r#"<div class="msg{class}"><div class="av" style="background-image:url(avatar.png)"></div><div class="body">
        <span class="who">Storypath Roller</span><span class="tag">APP</span><span class="time">Today at 9:41 PM</span>"#
    );
    if !post.content.is_empty() {
        out += &format!(r#"<div class="text">{}</div>"#, markdown(&post.content));
    }
    if let Some((w, h)) = dice {
        out += &format!(
            r#"<div id="dice" class="dice" style="height:{}px"></div>"#,
            DICE * h / w
        );
    } else if let Some((name, data)) = post
        .file
        .as_ref()
        .filter(|(name, _)| name.ends_with(".yaml"))
    {
        let size = data.len() as f64 / 1024.0;
        out += &format!(
            r#"<div class="file"><div class="ic"></div><div><div class="nm">{name}</div><div class="sz">{size:.1} KB</div></div></div>"#
        );
    }
    out.extend(post.cards.iter().map(card));
    for row in &post.rows {
        out += &format!(
            r#"<div class="row">{}</div>"#,
            row.iter().map(part).collect::<String>()
        );
    }
    if private {
        out += r#"<div class="eph-note">👁 Only you can see this · <u>Dismiss message</u></div>"#;
    }
    out + "</div></div>"
}

/// The whole page. It puts the sizes of the chat and the dice in its title, for whoever takes the picture.
pub fn page(body: &str) -> String {
    let style = include_str!("discord.css")
        .replace("WIDTH", &WIDTH.to_string())
        .replace("DICE", &DICE.to_string());
    format!(
        r##"<!doctype html><html><head><meta charset="utf-8"><style>{style}</style></head><body>
        <div class="wrap">{body}</div><script>
        const box = e => {{ if (!e) return []; const r = e.getBoundingClientRect(); return [r.left, r.top, r.width, r.height]; }};
        document.title = JSON.stringify([box(document.querySelector(".wrap")), box(document.querySelector("#dice"))]);
        </script></body></html>"##
    )
}
