//! /character: a player's home panel. The SG opens the same panel for any character from /sg Players.

use chrono::NaiveDate;
use serde_json::Value;

use crate::animation::{Picture, Scene};
use crate::db::{Character, Resources, Session};
use crate::dice;
use crate::discord::{Press, Result, sorry};
use crate::game::{App, Place, injury_penalty, payload, trait_label};
use crate::message::{
    Choice, DARK_TEAL, Embed, Field, Message, Style, button, button_unless, form, menu, title,
    upload_form, with_emoji,
};
use crate::momentum;
use crate::panel::{Ids, Next, Screen, show};
use crate::render::outcome_line;
use crate::roll_panel::{Picks, RollPanel, digits};
use crate::sheet::{self, Cost, Sheet, display, norm};
use crate::spend_panel::SpendPanel;
use crate::yaml;

const TEMPLATE: &str = include_str!("../assets/character-template.yaml");
const TEMPLATE_HELP: &str = "\
**Character template**\n\
1. Download the attached file and open it in any text editor.\n\
2. Copy your sheet's numbers and names into it. Only the name, Attributes, and Skills are required.\n\
3. Run `/character` and press **Import Sheet** to upload it.\n\n\
The full guide is on the wiki: <https://github.com/avsamano/storypath-roller/wiki/Character-Template>\n\n\
**Let an AI fill it in.** Give an AI assistant your character sheet, this template, and this prompt:\n\
```\n\
Fill in this Storypath Roller character template from my character sheet. Keep the template's format exactly. \
Use only numbers and text from my sheet. Leave a field blank if my sheet doesn't say. Mark secret: true on \
anything my sheet marks as player knowledge or secret. List anything you weren't sure about at the end, \
outside the file.\n\
```\n\
Check its list of unsure items before you import.";
const LEVELS: [&str; 3] = ["bruised", "injured", "maimed"];

// Sheets, for both panels

/// Give someone the blank template and how to fill it in.
pub async fn send_template(app: &App, press: &Press) -> Result<Next> {
    let file = Picture {
        data: TEMPLATE.into(),
        name: "character-template.yaml".into(),
    };
    app.discord
        .reply(press, Message::text(TEMPLATE_HELP).file(Some(file)))
        .await?;
    Ok(Next::Stay)
}

/// Read and check an uploaded sheet. Returns it with the file's text.
pub async fn read_upload(app: &App, press: &Press) -> Result<(Sheet, String)> {
    let Some(upload) = &press.upload else {
        return sorry("Attach your sheet file.");
    };
    if upload.size > sheet::MAX_FILE_BYTES as u64 {
        return sorry("That file is too big for a character sheet.");
    }
    let data = app
        .discord
        .download(&upload.url, sheet::MAX_FILE_BYTES)
        .await?;
    let Ok(text) = std::str::from_utf8(&data) else {
        return sorry("The file needs to be plain text, like the template.");
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    match sheet::parse(text) {
        Ok(sheet) => Ok((sheet, text.into())),
        Err(e) => {
            let problems: Vec<String> = e.0.iter().take(20).map(|p| format!("• {p}")).collect();
            sorry(format!(
                "The sheet has problems to fix:\n{}",
                problems.join("\n")
            ))
        }
    }
}

fn health(res: &Resources) -> String {
    match injury_penalty(res) {
        _ if res.taken_out => "**Taken Out**".into(),
        None => "Unhurt".into(),
        Some((penalty, name)) => format!("{name} (+{penalty} Complication)"),
    }
}

pub fn status_name(status: &str) -> String {
    if status == "npc" {
        "NPC".into()
    } else {
        title(status)
    }
}

pub fn status_text(c: &Character) -> String {
    match &c.away_until {
        Some(day) if c.status == "away" => format!("Away, back {day}"),
        _ => status_name(&c.status),
    }
}

/// The injury boxes that aren't filled in.
fn open_boxes(sheet: &Sheet, res: &Resources) -> Vec<&'static str> {
    let mut open = sheet.injury_track();
    for filled in &res.injuries {
        if let Some(i) = open.iter().position(|level| level == filled) {
            open.remove(i);
        }
    }
    open
}

fn injury_lines(sheet: &Sheet, res: &Resources) -> String {
    let mut filled = res.injuries.clone();
    let mut boxes = Vec::new();
    for level in sheet.injury_track() {
        let found = filled.iter().position(|f| f == level);
        found.map(|i| filled.remove(i));
        let mark = if found.is_some() { "■" } else { "□" };
        boxes.push(format!(
            "{mark} {} +{}",
            title(level),
            sheet::injury_penalty(level)
        ));
    }
    let out = if res.taken_out { "\nTaken Out" } else { "" };
    format!("Injuries: {}{out}", boxes.join(", "))
}

fn list(value: &yaml::Value) -> &[yaml::Value] {
    if let yaml::Value::List(items) = value {
        items
    } else {
        &[]
    }
}

/// Every named item in part of the sheet, shown one way.
fn named(data: &yaml::Value, part: &str, show: impl Fn(&yaml::Value) -> String) -> String {
    let items = list(data.get(part))
        .iter()
        .filter(|item| item.get("name").truthy());
    items.map(show).collect::<Vec<_>>().join(", ")
}

/// The whole sheet on one card.
fn sheet_card(sheet: &Sheet, owner: Option<i64>, status: &str, res: Option<&Resources>) -> Embed {
    let data = sheet.view(true);
    let mut card = Embed {
        title: sheet.name.clone(),
        description: sheet.concept.clone(),
        color: DARK_TEAL,
        thumbnail: sheet.image.clone(),
        footer: format!("Status: {status} · Target number {}", sheet.target()),
        ..Embed::default()
    };
    for (kind, three) in ["Mental", "Physical", "Social"]
        .iter()
        .zip(sheet.attributes.chunks(3))
    {
        let lines: Vec<String> = three
            .iter()
            .map(|(k, n)| format!("{} {n}", display(k)))
            .collect();
        card.column(*kind, lines.join("\n"));
    }
    let skills = sheet.skills.iter().filter(|(_, n)| *n != 0);
    let skills: Vec<String> = skills.map(|(k, n)| format!("{} {n}", display(k))).collect();
    card.section(
        "Skills",
        if skills.is_empty() {
            "None".into()
        } else {
            skills.join(", ")
        },
    );
    let name = |item: &yaml::Value| item.get("name").show();
    let parts = [
        (
            "Specialties",
            named(&data, "specialties", |s| {
                format!("{} ({})", name(s), display(&norm(&s.get("skill").show())))
            }),
        ),
        (
            "Paths",
            named(&data, "paths", |p| {
                let rating = p.get("rating");
                let rating = if matches!(rating, yaml::Value::Null) {
                    "1".into()
                } else {
                    rating.show()
                };
                format!("{} {rating}", name(p))
            }),
        ),
        (
            "Edges",
            named(&data, "edges", |e| {
                let dots = e.get("dots");
                let dots = if matches!(dots, yaml::Value::Null) {
                    String::new()
                } else {
                    dots.show()
                };
                format!("{} {dots}", name(e)).trim().to_string()
            }),
        ),
        ("Gifts", named(&data, "gifts", name)),
    ];
    for (heading, text) in parts {
        if !text.is_empty() {
            card.section(heading, text);
        }
    }
    let facets: Vec<String> = sheet
        .facets
        .iter()
        .map(|(k, n)| format!("{} {n}", title(k)))
        .collect();
    card.section("Facets", facets.join(", "));
    if let Some(res) = res {
        let text = format!(
            "Inspiration {}/{}\n{}",
            res.inspiration,
            sheet.inspiration,
            injury_lines(sheet, res)
        );
        card.section("Current", text);
    }
    let aspirations = list(data.get("aspirations"))
        .iter()
        .map(|a| a.get("text"))
        .filter(|t| t.truthy());
    let aspirations: Vec<String> = aspirations.map(|t| format!("• {}", t.show())).collect();
    if !aspirations.is_empty() {
        card.section("Aspirations", aspirations.join("\n"));
    }
    card.column("Player", owner.map_or("NPC".into(), |o| format!("<@{o}>")));
    card
}

// Changes to a character

/// A character as the database has them now, since a panel's copy may be out of date.
struct Current {
    character: Character,
    sheet: Sheet,
    res: Resources,
}

impl Current {
    fn name(&self) -> &str {
        self.sheet.roll_name()
    }
}

/// Change a character's Inspiration or injuries. Returns them afterward, with whatever `change` returned.
fn change<T>(
    app: &App,
    place: &Place,
    id: i64,
    change: impl FnOnce(&mut Current) -> Result<T>,
) -> Result<(Current, T)> {
    let store = app.store();
    let Some(character) = store.character(id)? else {
        return sorry("That character is gone.");
    };
    let res = store.resources(&character, place.session.as_ref())?;
    let mut now = Current {
        sheet: character.sheet()?,
        character,
        res,
    };
    let result = change(&mut now)?;
    store.save_resources(&now.res)?;
    Ok((now, result))
}

fn practice_tag(place: &Place) -> &'static str {
    if place.session.as_ref().is_none_or(Session::practice) {
        " [practice]"
    } else {
        ""
    }
}

async fn log(app: &App, place: &Place, id: i64, text: &str) -> Result<i64> {
    app.record(&place.game, place.channel, Some(id), text, None)
        .await
}

async fn spend_inspiration(
    app: &App,
    place: &Place,
    id: i64,
    amount: i64,
    reason: &str,
) -> Result<String> {
    let (c, ()) = change(app, place, id, |c| {
        if c.res.inspiration < amount {
            return sorry(format!(
                "{} has {} Inspiration.",
                c.name(),
                c.res.inspiration
            ));
        }
        c.res.inspiration -= amount;
        Ok(())
    })?;
    let rest = format!(
        "{amount} Inspiration: {reason}. {} left.{}",
        c.res.inspiration,
        practice_tag(place)
    );
    app.tell_everyone(place, Message::text(format!("{} spends {rest}", c.name())))
        .await;
    log(
        app,
        place,
        id,
        &format!("{} spent {rest}", c.character.name),
    )
    .await?;
    Ok(format!("Spent {amount} Inspiration."))
}

async fn use_gift(app: &App, place: &Place, id: i64, name: &str) -> Result<String> {
    let (c, gift): (Current, Cost) = change(app, place, id, |c| {
        let Some(gift) = c.sheet.gift(name).cloned() else {
            return sorry(format!("{name} isn't one of {}'s Gifts.", c.name()));
        };
        if c.res.inspiration < gift.cost {
            return sorry(format!(
                "{} costs {} Inspiration, and {} has {}.",
                gift.name,
                gift.cost,
                c.name(),
                c.res.inspiration
            ));
        }
        c.res.inspiration -= gift.cost;
        Ok(gift)
    })?;
    let cost = match gift.cost {
        0 => String::new(),
        cost => format!(" ({cost} Inspiration, {} left)", c.res.inspiration),
    };
    let shown = if gift.secret {
        "a secret Gift"
    } else {
        &gift.name
    };
    let mut text = format!("✨ {} uses {shown}{cost}.", c.name());
    if !gift.secret && !gift.effect.is_empty() {
        text += &format!("\n> {}", gift.effect);
    }
    let secret = if gift.secret { " (secret)" } else { "" };
    let event = log(
        app,
        place,
        id,
        &format!("{} used {}{secret}{cost}.", c.character.name, gift.name),
    )
    .await?;
    let mut post = Message::text(text);
    if gift.secret {
        let lock = with_emoji(
            button(format!("sp:sgnote:{event}"), "SG", Style::Secondary),
            "🔒",
        );
        post = post.rows(vec![vec![lock]]);
    }
    app.tell_everyone(place, post).await;
    Ok(format!("Used {}.", gift.name))
}

/// "an Injured", or "a Maimed"
fn condition(level: &str) -> String {
    let article = if level.starts_with('i') { "an" } else { "a" };
    format!("{article} {}", title(level))
}

async fn take_injury(app: &App, place: &Place, id: i64, level: &str) -> Result<String> {
    let (c, out) = change(app, place, id, |c| {
        let open = open_boxes(&c.sheet, &c.res);
        if level == "taken_out" || open.is_empty() {
            if c.res.taken_out {
                return sorry(format!("{} is already Taken Out.", c.name()));
            }
            c.res.taken_out = true;
            return Ok(true);
        }
        if !open.contains(&level) {
            let mut left: Vec<String> = open.iter().map(|b| title(b)).collect();
            left.sort();
            left.dedup();
            return sorry(format!(
                "{} has no open {} box. Open boxes: {}.",
                c.name(),
                title(level),
                left.join(", ")
            ));
        }
        c.res.injuries.push(level.into());
        Ok(false)
    })?;
    let (name, full_name) = (c.name(), &c.character.name);
    if out {
        let mut post = Message::new();
        let mut text = format!("💥 {name} is **Taken Out**.");
        if let Some(session) = &place.session {
            let gain = momentum::TAKEN_OUT;
            let reason = format!("{name} Taken Out");
            let change = app
                .add_momentum(&place.game, session, gain, &reason, None)
                .await?;
            text += &format!(" The group gains {gain} Momentum (now {}).", change.pool);
            if let Some(entry) = change.log {
                let undo = button(format!("sp:undo:{entry}"), "Undo (SG)", Style::Secondary);
                post = post.rows(vec![vec![undo]]);
            }
        }
        app.tell_everyone(place, post.content(text)).await;
        log(app, place, id, &format!("{full_name} was Taken Out.")).await?;
        return Ok(format!("{name} is Taken Out."));
    }
    let (level, penalty) = (condition(level), sheet::injury_penalty(level));
    let text =
        format!("🩸 {name} takes {level} Condition (+{penalty} Complication on related actions).");
    app.tell_everyone(place, Message::text(text)).await;
    log(
        app,
        place,
        id,
        &format!("{full_name} took {level} Condition."),
    )
    .await?;
    Ok(format!("Took {level} Condition."))
}

async fn heal_injury(app: &App, place: &Place, id: i64, level: &str) -> Result<String> {
    let (c, did) = change(app, place, id, |c| {
        if level == "taken_out" {
            if !c.res.taken_out {
                return sorry(format!("{} isn't Taken Out.", c.name()));
            }
            c.res.taken_out = false;
            return Ok("recovers from being Taken Out".to_string());
        }
        let Some(i) = c.res.injuries.iter().position(|l| l == level) else {
            return sorry(format!("{} has no {} Condition.", c.name(), title(level)));
        };
        c.res.injuries.remove(i);
        c.res.taken_out = false;
        Ok(format!("heals {} Condition", condition(level)))
    })?;
    let text = format!("{} {did}.", c.name());
    app.tell_everyone(place, Message::text(&text)).await;
    log(app, place, id, &format!("{} {did}.", c.character.name)).await?;
    Ok(text)
}

/// The lower of Athletics + Cunning or Empathy + Dexterity (p. 101).
pub struct Initiative {
    pub ticks: i64,
    pub pool: i64,
    pub detail: String,
    pub dice: Vec<dice::Chain>,
}

pub fn roll_initiative(app: &App, sheet: &Sheet) -> Initiative {
    let sum = |a, b| sheet.trait_value(a).unwrap_or(0) + sheet.trait_value(b).unwrap_or(0);
    let (a, b) = (sum("athletics", "cunning"), sum("empathy", "dexterity"));
    let (pool, label) = if a <= b {
        (a, "Athletics + Cunning")
    } else {
        (b, "Empathy + Dexterity")
    };
    let dice = app.roll_dice(|faces| dice::roll_pool(pool, 10, faces));
    let detail = format!("{label} {}", dice::format_chains(&dice));
    Initiative {
        ticks: dice::count_successes(&dice, sheet.target()),
        pool,
        detail,
        dice,
    }
}

// The panel

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Home,
    Inspiration,
    Injuries,
    Sheet,
    View,
    Preview,
    Setups,
    More,
    History,
}

impl Page {
    fn named(name: &str) -> Self {
        match name {
            "inspiration" => Page::Inspiration,
            "injuries" => Page::Injuries,
            "sheet" => Page::Sheet,
            "view" => Page::View,
            "more" => Page::More,
            _ => Page::Home,
        }
    }
}

pub struct CharacterPanel {
    /// The player's characters, for the menu that switches between them.
    mine: Vec<(i64, String)>,
    now: Option<Current>,
    session: Option<Session>,
    /// Opened by the SG from /sg Players.
    by_sg: bool,
    page: Page,
    note: Option<String>,
    /// An uploaded sheet waiting for Confirm Replace.
    preview: Option<(Sheet, String)>,
    /// A saved roll setup picked for removal.
    setup: Option<String>,
    history: Vec<String>,
}

impl CharacterPanel {
    /// The panel an SG opens for one character.
    pub fn for_sg(app: &App, place: &Place, id: i64) -> Result<Screen> {
        let mut panel = Self {
            mine: Vec::new(),
            now: None,
            session: None,
            by_sg: true,
            page: Page::default(),
            note: None,
            preview: None,
            setup: None,
            history: Vec::new(),
        };
        panel.load(app, place, Some(id))?;
        Ok(Screen::Character(Box::new(panel)))
    }

    fn load(&mut self, app: &App, place: &Place, id: Option<i64>) -> Result<()> {
        self.session.clone_from(&place.session);
        self.now = None;
        if let Some(id) = id {
            let store = app.store();
            let Some(character) = store.character(id)? else {
                return sorry("That character is gone.");
            };
            let res = store.resources(&character, place.session.as_ref())?;
            self.now = Some(Current {
                sheet: character.sheet()?,
                character,
                res,
            });
        }
        Ok(())
    }

    /// The player's characters who can still play, active ones first.
    fn load_mine(&mut self, app: &App, place: &Place, user: i64) -> Result<()> {
        let mut mine = Vec::new();
        for c in app.store().owned(place.game.channel_id, user)? {
            if !matches!(c.status.as_str(), "dead" | "retired") {
                mine.push((
                    c.status != "active",
                    c.sheet()?.roll_name().to_string(),
                    c.id,
                ));
            }
        }
        mine.sort();
        self.mine = mine.into_iter().map(|(_, name, id)| (id, name)).collect();
        Ok(())
    }

    fn id(&self) -> Option<i64> {
        self.now.as_ref().map(|c| c.character.id)
    }

    // What it shows

    pub fn render(&mut self, ids: &Ids<'_>) -> Message {
        let Some(now) = &self.now else {
            return self.welcome(ids);
        };
        let (character, sheet) = (&now.character, &now.sheet);
        let mut card = match (self.page, &self.preview) {
            (Page::View, _) => {
                let mut card =
                    sheet_card(sheet, character.owner_id, &character.status, Some(&now.res));
                if let Some(note) = &self.note {
                    card.description = format!("✓ {note}\n\n{}", card.description);
                }
                card
            }
            (Page::Preview, Some((new, _))) => {
                let mut card = sheet_card(new, character.owner_id, &character.status, None);
                let mut lines = vec![format!(
                    "This replaces {}'s sheet. Current Inspiration, injuries, and roll history stay.",
                    character.name
                )];
                lines.extend(new.warnings.iter().map(|w| format!("Note: {w}")));
                card.description = lines.join("\n");
                card
            }
            _ => Embed {
                title: sheet.name.clone(),
                description: self.summary(now),
                color: DARK_TEAL,
                thumbnail: sheet.image.clone(),
                ..Embed::default()
            },
        };
        card.color = DARK_TEAL;
        let rows = match self.page {
            Page::Home => self.home_rows(ids),
            Page::Inspiration => self.inspiration_rows(ids, sheet),
            Page::Injuries => injury_rows(ids, now),
            Page::Sheet => vec![
                vec![
                    ids.button("go:view", "View Full Sheet"),
                    ids.button("download", "Download"),
                    ids.button("template", "Get Template"),
                ],
                vec![
                    ids.button("replace", "Replace Sheet"),
                    ids.button("setups", "Roll Setups"),
                    back(ids, "home"),
                ],
            ],
            Page::View => vec![vec![back(ids, "sheet")]],
            Page::Preview => {
                vec![vec![
                    button(ids.of("confirm"), "Confirm Replace", Style::Success),
                    back(ids, "sheet"),
                ]]
            }
            Page::Setups => self.setup_rows(ids, sheet),
            Page::More => {
                let away = if character.status == "away" {
                    ids.button("return", "I'm Back")
                } else {
                    let off = character.status != "active";
                    button_unless(off, ids.of("away"), "Going Away", Style::Secondary)
                };
                vec![
                    vec![
                        ids.button("initiative", "Initiative"),
                        ids.button("history", "Roll History"),
                        away,
                    ],
                    vec![back(ids, "home")],
                ]
            }
            Page::History => vec![vec![back(ids, "more")]],
        };
        show(&card, rows)
    }

    /// For someone with no character in this game yet.
    fn welcome(&self, ids: &Ids<'_>) -> Message {
        let mut text = "You don't have a character in this game yet.\n\n\
                        **1.** Press **Get Template** for the blank file and instructions.\n\
                        **2.** Fill it in from your sheet, by hand or with an AI.\n\
                        **3.** Press **Import Sheet** and upload it."
            .to_string();
        if let Some(note) = &self.note {
            text = format!("✓ {note}\n\n{text}");
        }
        let card = Embed {
            title: "No character yet".into(),
            description: text,
            color: DARK_TEAL,
            ..Embed::default()
        };
        let import = button(ids.of("import"), "Import Sheet", Style::Success);
        show(
            &card,
            vec![vec![import, ids.button("template", "Get Template")]],
        )
    }

    fn summary(&self, now: &Current) -> String {
        let sheet = &now.sheet;
        let mut lines = Vec::new();
        if let Some(note) = &self.note {
            lines.extend([format!("✓ {note}"), String::new()]);
        }
        lines.extend([
            format!("**Status**: {}", status_text(&now.character)),
            format!(
                "**Inspiration**: {} of {}",
                now.res.inspiration, sheet.inspiration
            ),
            format!("**Health**: {}", health(&now.res)),
            match &self.session {
                Some(session) => {
                    format!("**Momentum**: {} in this session's pool", session.momentum)
                }
                None => "**Momentum**: no session in this thread".into(),
            },
        ]);
        match self.page {
            Page::Inspiration => {
                let gift = |g: &Cost| match g.cost {
                    0 => format!("{} (free)", g.name),
                    cost => format!("{} ({cost} Inspiration)", g.name),
                };
                let gifts: Vec<String> = sheet.gifts.iter().map(gift).collect();
                let gifts = if gifts.is_empty() {
                    "none".into()
                } else {
                    gifts.join(", ")
                };
                lines.extend([String::new(), format!("**Gifts**: {gifts}")]);
                lines.push(
                    "Spend covers Dramatic Editing, Talented Defense, and anything else.".into(),
                );
            }
            Page::Injuries => lines.extend([String::new(), injury_lines(sheet, &now.res)]),
            Page::History => {
                lines.extend([String::new(), "**Recent rolls**".into()]);
                lines.extend(self.history.iter().cloned());
                if self.history.is_empty() {
                    lines.push("No rolls yet.".into());
                }
            }
            Page::Setups => {
                lines.extend([String::new(), "**Saved roll setups**".into()]);
                for s in &sheet.setups {
                    let mut line = format!(
                        "• **{}**: {} + {}",
                        s.name,
                        display(&s.attribute),
                        trait_label(&s.skill, sheet)
                    );
                    line.extend(s.bonuses.iter().map(|b| format!(", +{b}")));
                    if !s.note.is_empty() {
                        line += &format!(". *{}*", s.note);
                    }
                    lines.push(line);
                }
                if sheet.setups.is_empty() {
                    lines.push("None yet.".into());
                }
                lines.push(String::new());
                lines.push(
                    "To add one, open **Roll**, pick the Attribute, Skill, bonuses, and note, then press \
                     **Save Roll Setup**. The dice are rolled fresh every time."
                        .into(),
                );
            }
            _ => {}
        }
        lines.join("\n")
    }

    fn home_rows(&self, ids: &Ids<'_>) -> Vec<Vec<Value>> {
        let mut rows = Vec::new();
        if self.mine.len() > 1 {
            let choice = |(id, name): &(i64, String)| {
                Choice::new(name, id.to_string(), self.id() == Some(*id))
            };
            let choices: Vec<Choice> = self.mine.iter().map(choice).collect();
            rows.push(vec![menu(ids.of("switch"), "Switch character", &choices)]);
        }
        rows.push(vec![
            button(ids.of("roll"), "🎲 Roll", Style::Success),
            ids.button("go:inspiration", "Inspiration"),
            ids.button("go:injuries", "Injuries"),
        ]);
        let sheet = ids.button("go:sheet", "Sheet");
        rows.push(if self.by_sg {
            vec![sheet, ids.leave()]
        } else {
            let off = self.session.is_none();
            let momentum = button_unless(off, ids.of("momentum"), "Momentum", Style::Secondary);
            vec![momentum, sheet, ids.button("go:more", "More")]
        });
        rows
    }

    fn inspiration_rows(&self, ids: &Ids<'_>, sheet: &Sheet) -> Vec<Vec<Value>> {
        let mut rows = Vec::new();
        if !sheet.gifts.is_empty() {
            let gift = |g: &Cost| {
                let cost = if g.cost == 0 {
                    "free".into()
                } else {
                    format!("{} Inspiration", g.cost)
                };
                Choice::new(format!("{} · {cost}", g.name), &g.name, false)
            };
            let gifts: Vec<Choice> = sheet.gifts.iter().map(gift).collect();
            rows.push(vec![menu(ids.of("gift"), "Use a Gift", &gifts)]);
        }
        let mut buttons = vec![ids.button("spend", "Spend")];
        if self.by_sg {
            buttons.push(ids.button("set", "Set"));
        }
        buttons.push(back(ids, "home"));
        rows.push(buttons);
        rows
    }

    fn setup_rows(&self, ids: &Ids<'_>, sheet: &Sheet) -> Vec<Vec<Value>> {
        if sheet.setups.is_empty() {
            return vec![vec![back(ids, "sheet")]];
        }
        let picked = |name: &String| self.setup.as_ref() == Some(name);
        let choices = sheet
            .setups
            .iter()
            .map(|s| Choice::new(&s.name, &s.name, picked(&s.name)));
        let choices: Vec<Choice> = choices.collect();
        let remove = button_unless(
            self.setup.is_none(),
            ids.of("remove"),
            "Remove Setup",
            Style::Danger,
        );
        vec![
            vec![menu(ids.of("setup"), "Pick a setup to remove", &choices)],
            vec![remove, back(ids, "sheet")],
        ]
    }

    // Clicks

    pub async fn returned(&mut self, app: &App, press: &Press, note: Option<String>) -> Result<()> {
        (self.page, self.note) = (Page::Home, note);
        let place = app.place(press).await?;
        self.load(app, &place, self.id())
    }

    pub async fn press(
        &mut self,
        app: &App,
        press: &Press,
        action: &str,
        ids: &Ids<'_>,
    ) -> Result<Next> {
        if action == "cancel" {
            return Ok(crate::panel::CANCEL);
        }
        if action == "template" {
            return send_template(app, press).await;
        }
        if action == "import" && !press.form {
            app.discord
                .ask(
                    press,
                    upload_form(ids.of("import"), "Import your character"),
                )
                .await?;
            return Ok(Next::Stay);
        }
        let place = app.place(press).await?;
        let Some(id) = self.id() else {
            if action == "import" {
                self.import(app, press, &place).await?;
            }
            return Ok(Next::Show);
        };
        if let Some(form) = self.form(ids, press, action) {
            app.discord.ask(press, form).await?;
            return Ok(Next::Stay);
        }
        // The character may have changed since this panel was last shown.
        self.load(app, &place, Some(id))?;
        // Each action says what it did, and which page to show next.
        let mut page = self.page;
        let mut note = None;
        let mut show = id;
        match action {
            "switch" => (show, page) = (press.value().parse().unwrap_or(id), Page::Home),
            "roll" => return self.open_roll(app, &place, id),
            "momentum" => return self.open_spend(&place),
            "gift" => note = Some(use_gift(app, &place, id, press.value()).await?),
            "take" => note = Some(take_injury(app, &place, id, press.value()).await?),
            "heal" => note = Some(heal_injury(app, &place, id, press.value()).await?),
            "spend" => {
                let Some(amount) = digits(press.field("amount")).filter(|n| (1..=10).contains(n))
                else {
                    return sorry("Spend 1 to 10 Inspiration.");
                };
                let reason = Some(press.field("reason"))
                    .filter(|r| !r.is_empty())
                    .unwrap_or("Inspiration");
                note = Some(spend_inspiration(app, &place, id, amount, reason).await?);
            }
            "set" => note = Some(self.set_inspiration(app, press, &place, id).await?),
            "download" => return self.download(app, press).await,
            "replace" => {
                (self.preview, page) = (Some(read_upload(app, press).await?), Page::Preview)
            }
            "confirm" => (note, page) = (self.replace(app, press, &place, id).await?, Page::Home),
            "setups" => (self.setup, page) = (None, Page::Setups),
            "setup" => {
                self.setup = Some(press.value().into());
                note = self.note.take(); // still about the last thing that changed
            }
            "remove" => note = self.remove_setup(app, id)?,
            "initiative" => note = Some(self.initiative(app, press, &place).await?),
            "history" => {
                self.history = history(app, &place, id)?;
                page = Page::History;
            }
            "away" => {
                (note, page) = (
                    Some(self.go_away(app, press, &place, id).await?),
                    Page::Home,
                )
            }
            "return" => note = Some(self.come_back(app, &place, id).await?),
            _ => page = Page::named(action.strip_prefix("go:").unwrap_or_default()),
        }
        (self.page, self.note) = (page, note);
        let place = app.place(press).await?; // the action may have changed the pool
        self.load(app, &place, Some(show))?;
        Ok(Next::Show)
    }

    /// The form a button opens, if it opens one.
    fn form(&self, ids: &Ids<'_>, press: &Press, action: &str) -> Option<Value> {
        let now = self.now.as_ref().filter(|_| !press.form)?;
        let id = ids.of(action);
        Some(match action {
            "spend" => form(
                id,
                "Spend Inspiration",
                "",
                &[
                    Field::new("amount", "Amount", 2).value("1"),
                    Field::new("reason", "What it's for", 150),
                ],
            ),
            "set" => {
                let label = format!("Current Inspiration (max {})", now.sheet.inspiration);
                let field = Field::new("value", label, 2).value(now.res.inspiration.to_string());
                form(id, "Set Inspiration", "", &[field])
            }
            "away" => {
                let field =
                    Field::new("until", "Back on (optional, like 2026-12-28)", 10).optional();
                form(id, "Going away", "", &[field])
            }
            "replace" => upload_form(id, &format!("Replace {}'s sheet", now.character.name)),
            _ => return None,
        })
    }

    fn open_roll(&self, app: &App, place: &Place, id: i64) -> Result<Next> {
        let found = app.store().character(id)?;
        let Some(c) = found else {
            return sorry("That character is gone.");
        };
        if !self.by_sg && c.status != "active" {
            return sorry(format!(
                "{} is {} and can't roll.",
                c.sheet()?.roll_name(),
                c.status
            ));
        }
        Ok(Next::Push(RollPanel::screen(
            app,
            place,
            c,
            Picks::default(),
        )?))
    }

    fn open_spend(&self, place: &Place) -> Result<Next> {
        let Some(session) = &place.session else {
            return sorry("Momentum only exists in a session thread.");
        };
        if momentum::max_spend(session.momentum) < 1 {
            return sorry(format!(
                "The pool has {} Momentum, which is too little to spend.",
                session.momentum
            ));
        }
        Ok(Next::Push(SpendPanel::screen(
            session,
            self.now.as_ref().map(|c| &c.sheet),
        )))
    }

    async fn set_inspiration(
        &self,
        app: &App,
        press: &Press,
        place: &Place,
        id: i64,
    ) -> Result<String> {
        let Some(value) = digits(press.field("value")) else {
            return sorry("Inspiration needs to be a number.");
        };
        let (c, old) = change(app, place, id, |c| {
            Ok(std::mem::replace(
                &mut c.res.inspiration,
                value.min(c.sheet.inspiration),
            ))
        })?;
        let new = c.res.inspiration;
        let text = format!(
            "{} set {}'s Inspiration to {new} (was {old}).",
            press.name, c.character.name
        );
        log(app, place, id, &text).await?;
        Ok(format!("Inspiration is now {new}."))
    }

    async fn download(&self, app: &App, press: &Press) -> Result<Next> {
        let found = self.id().map(|id| app.store().character(id));
        let Some(c) = found.transpose()?.flatten() else {
            return sorry("That character is gone.");
        };
        let file = Picture {
            data: c.sheet_yaml.into(),
            name: format!("{}.yaml", norm(&c.name)),
        };
        let text = format!(
            "{}'s current sheet. Edit it and upload it with Replace Sheet.",
            c.name
        );
        app.discord
            .reply(press, Message::text(text).file(Some(file)))
            .await?;
        Ok(Next::Stay)
    }

    async fn import(&mut self, app: &App, press: &Press, place: &Place) -> Result<()> {
        let (sheet, text) = read_upload(app, press).await?;
        let saved =
            app.store()
                .save_character(place.game.channel_id, Some(press.user), &sheet, &text)?;
        let (c, replaced) = saved;
        let verb = if replaced { "updated" } else { "imported" };
        let did = format!("<@{}> {verb} {}'s sheet.", press.user, c.name);
        app.tell_everyone(place, Message::text(format!("📄 {did}")))
            .await;
        log(app, place, c.id, &did).await?;
        let mut note = format!("Imported {}.", c.name);
        if !sheet.warnings.is_empty() {
            note += &format!(" Note: {}", sheet.warnings.join(" "));
        }
        (self.page, self.note) = (Page::Home, Some(note));
        self.load_mine(app, place, press.user)?;
        self.load(app, place, Some(c.id))
    }

    async fn replace(
        &mut self,
        app: &App,
        press: &Press,
        place: &Place,
        id: i64,
    ) -> Result<Option<String>> {
        let Some((sheet, text)) = self.preview.take() else {
            return Ok(None);
        };
        app.store().update_sheet(id, &text, Some(&sheet.name))?;
        let did = format!("<@{}> replaced {}'s sheet.", press.user, sheet.name);
        app.tell_everyone(place, Message::text(format!("📄 {did}")))
            .await;
        log(app, place, id, &did).await?;
        Ok(Some("Sheet replaced.".into()))
    }

    fn remove_setup(&mut self, app: &App, id: i64) -> Result<Option<String>> {
        let Some(name) = &self.setup else {
            return Ok(None);
        };
        let store = app.store();
        let Some(c) = store.character(id)? else {
            return sorry("That character is gone.");
        };
        let (text, _) = sheet::remove_setups(&c.sheet_yaml, std::slice::from_ref(name))?;
        store.update_sheet(id, &text, None)?;
        let note = format!("Removed roll setup: {name}.");
        self.setup = None;
        Ok(Some(note))
    }

    async fn initiative(&self, app: &App, press: &Press, place: &Place) -> Result<String> {
        let Some(now) = &self.now else {
            return Ok(String::new());
        };
        let rolled = roll_initiative(app, &now.sheet);
        app.discord
            .update(
                press,
                Message::new().replace_all().content("Rolling initiative…"),
            )
            .await?;
        let picture = app
            .draw(
                &place.game,
                Scene::roll(&rolled.dice, &[], now.sheet.target()),
            )
            .await;
        let text = format!(
            "🎲 {} initiative: **{}** ({})",
            now.name(),
            rolled.ticks,
            rolled.detail
        );
        app.tell_everyone(place, Message::text(text).file(picture))
            .await;
        Ok(format!("Initiative {}.", rolled.ticks))
    }

    async fn go_away(&self, app: &App, press: &Press, place: &Place, id: i64) -> Result<String> {
        let day = Some(press.field("until")).filter(|day| !day.is_empty());
        if day.is_some_and(|d| d.len() != 10 || NaiveDate::parse_from_str(d, "%Y-%m-%d").is_err()) {
            return sorry("Write the date as year-month-day, like 2026-12-28.");
        }
        app.store().set_status(id, "away", day)?;
        let name = self.now.as_ref().map_or("", |c| &c.character.name);
        let text = format!(
            "{name} is away{}.",
            day.map_or(String::new(), |d| format!(" until {d}"))
        );
        app.tell_everyone(place, Message::text(format!("📋 {text}")))
            .await;
        log(app, place, id, &text).await?;
        Ok(text)
    }

    async fn come_back(&self, app: &App, place: &Place, id: i64) -> Result<String> {
        app.store().set_status(id, "active", None)?;
        let name = self.now.as_ref().map_or("", |c| &c.character.name);
        app.tell_everyone(
            place,
            Message::text(format!("📋 {name} is back and active.")),
        )
        .await;
        log(app, place, id, &format!("{name} is back.")).await?;
        Ok("Welcome back.".into())
    }
}

fn back(ids: &Ids<'_>, page: &str) -> Value {
    button(ids.of(&format!("go:{page}")), "◂ Back", Style::Primary)
}

fn injury_rows(ids: &Ids<'_>, now: &Current) -> Vec<Vec<Value>> {
    let open = open_boxes(&now.sheet, &now.res);
    let choice = |level: &str, label: String| Choice::new(label, level, false);
    let mut take: Vec<Choice> = LEVELS
        .iter()
        .filter(|l| open.contains(l))
        .map(|l| choice(l, format!("{} (+{})", title(l), sheet::injury_penalty(l))))
        .collect();
    let mut heal: Vec<Choice> = LEVELS
        .iter()
        .filter(|l| now.res.injuries.iter().any(|i| i == *l))
        .map(|l| choice(l, title(l)))
        .collect();
    if now.res.taken_out {
        heal.push(choice("taken_out", "Recover from Taken Out".into()));
    } else {
        take.push(choice("taken_out", "Taken Out".into()));
    }
    let mut rows = Vec::new();
    if !take.is_empty() {
        rows.push(vec![menu(ids.of("take"), "Take a Condition", &take)]);
    }
    if !heal.is_empty() {
        rows.push(vec![menu(ids.of("heal"), "Heal a Condition", &heal)]);
    }
    rows.push(vec![back(ids, "home")]);
    rows
}

/// The character's last ten rolls, one line each.
fn history(app: &App, place: &Place, id: i64) -> Result<Vec<String>> {
    let rolls = app.store().roll_history(id, true, 10)?;
    let mut lines = Vec::new();
    for roll in rolls {
        let payload = payload(&roll)?;
        let spec = &payload.result.spec;
        let out = outcome_line(&payload.outcome(), spec.difficulty_hidden && !place.sg);
        let tag = if roll.practice { " [practice]" } else { "" };
        let mut line = format!(
            "<t:{}:d>{tag} {}: {out}",
            roll.created_at as i64, spec.label
        );
        if let Some(message) = roll.message_id {
            let server = place.game.guild_id;
            line += &format!(
                " [link](https://discord.com/channels/{server}/{}/{message})",
                roll.channel_id
            );
        }
        lines.push(line);
    }
    Ok(lines)
}

/// /character
pub async fn open(app: &App, press: &Press) -> Result<()> {
    let place = app.place(press).await?;
    let mut panel = CharacterPanel {
        mine: Vec::new(),
        now: None,
        session: None,
        by_sg: false,
        page: Page::default(),
        note: None,
        preview: None,
        setup: None,
        history: Vec::new(),
    };
    panel.load_mine(app, &place, press.user)?;
    let first = panel.mine.first().map(|(id, _)| *id);
    panel.load(app, &place, first)?;
    app.open_panel(press, Screen::Character(Box::new(panel)))
        .await
}
