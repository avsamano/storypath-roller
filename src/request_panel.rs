//! The SG asks players to roll.

use serde_json::Value;

use crate::character_panel::status_name;
use crate::db::{Character, Request};
use crate::discord::{Press, Result, sorry};
use crate::game::{App, Place};
use crate::initiative::typed_pool;
use crate::message::{
    Choice, DARK_TEAL, Embed, Field, Message, Style, button, button_unless, form, menu,
    menu_of_many, title, with_emoji,
};
use crate::panel::{CANCEL, Ids, Next, Screen, show};
use crate::sheet::{ATTRIBUTES, SKILLS, Sheet, display, norm, parse_pool};

const PATHS: [&str; 3] = ["origin", "role", "society"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Main,
    Options,
    Opposed,
}

struct Person {
    character: Character,
    sheet: Sheet,
}

pub struct RequestPanel {
    roster: Vec<Person>,
    page: Page,
    picked: Vec<i64>,
    attribute: Option<String>,
    skill: Option<String>,
    difficulty: i64,
    complication: i64,
    hidden: bool,
    note: String,
    opposed: Option<(String, i64)>,
    npc: Option<i64>,
    npc_attribute: Option<String>,
    npc_skill: Option<String>,
}

/// The pool for one character, as text. A kind of Path means that character's own Path of that kind.
fn pool_text(sheet: &Sheet, attribute: &str, skill: &str) -> Result<String> {
    let second = match skill.strip_prefix("pathtype:") {
        None => display(skill),
        Some(kind) => match sheet.paths.iter().find(|p| p.kind == kind) {
            Some(path) => path.name.clone(),
            None => {
                return sorry(format!(
                    "{} has no {} Path on their sheet.",
                    sheet.roll_name(),
                    title(kind)
                ));
            }
        },
    };
    Ok(format!("{} + {second}", display(attribute)))
}

impl RequestPanel {
    pub fn screen(app: &App, place: &Place) -> Result<Screen> {
        let mut roster = Vec::new();
        for character in app
            .store()
            .characters(place.game.channel_id, Some(&["active", "npc"]))?
        {
            roster.push(Person {
                sheet: character.sheet()?,
                character,
            });
        }
        if roster.is_empty() {
            return sorry("There are no characters yet. Players import theirs with /character.");
        }
        let order = |p: &Person| {
            (
                p.character.status != "active",
                p.sheet.roll_name().to_string(),
            )
        };
        roster.sort_by_key(order);
        let active = roster.iter().filter(|p| p.character.status == "active");
        Ok(Screen::Request(Box::new(Self {
            picked: active.map(|p| p.character.id).take(25).collect(),
            roster,
            page: Page::default(),
            attribute: None,
            skill: None,
            difficulty: 1,
            complication: 0,
            hidden: false,
            note: String::new(),
            opposed: None,
            npc: None,
            npc_attribute: None,
            npc_skill: None,
        })))
    }

    /// Each character who'll roll, with their pool.
    fn entries(&self) -> Result<Vec<(&Person, String)>> {
        if self.picked.is_empty() {
            return sorry("Pick at least one character.");
        }
        let (Some(attribute), Some(skill)) = (&self.attribute, &self.skill) else {
            return sorry("Pick an Attribute and a Skill or Path.");
        };
        let people = self
            .picked
            .iter()
            .filter_map(|id| self.roster.iter().find(|p| p.character.id == *id));
        people
            .map(|p| Ok((p, pool_text(&p.sheet, attribute, skill)?)))
            .collect()
    }

    fn npcs(&self) -> impl Iterator<Item = &Person> {
        self.roster
            .iter()
            .filter(|p| p.character.status == "npc")
            .take(25)
    }

    fn picked_npc(&self) -> Option<&Person> {
        self.npcs().find(|p| Some(p.character.id) == self.npc)
    }

    fn npc_pool(&self) -> Option<(String, i64)> {
        let sheet = &self.picked_npc()?.sheet;
        let dots = |key: &Option<String>| sheet.trait_value(key.as_deref()?);
        Some((
            sheet.roll_name().into(),
            dots(&self.npc_attribute)? + dots(&self.npc_skill)?,
        ))
    }

    // What it shows

    fn card(&self) -> Embed {
        let mut lines = Vec::new();
        let pools = self.entries().and_then(|entries| {
            let line = |(p, pool): (&Person, String)| {
                let dice = parse_pool(&pool, Some(&p.sheet))?.dice;
                Ok(format!("**{}**: {pool}, {dice} dice", p.sheet.roll_name()))
            };
            entries.into_iter().map(line).collect::<Result<Vec<_>>>()
        });
        match pools {
            Ok(pools) => lines.extend(pools),
            Err(e) => lines.push(e.to_string()),
        }
        lines.push(match &self.opposed {
            Some((name, pool)) => {
                format!(
                    "Opposed by **{name}** with {pool} dice. Their successes set the Difficulty."
                )
            }
            None => {
                format!(
                    "Difficulty {}{}",
                    self.difficulty,
                    if self.hidden {
                        ", hidden from players"
                    } else {
                        ""
                    }
                )
            }
        });
        if self.complication != 0 {
            lines.push(format!("Complication +{}", self.complication));
        }
        if !self.note.is_empty() {
            lines.push(format!("*{}*", self.note));
        }
        if self.page == Page::Opposed {
            lines.push("\n**Opposition**: pick an NPC and their pool, or add a one-off.".into());
            lines.extend(
                self.npc_pool()
                    .map(|(name, pool)| format!("{name} rolls {pool} dice.")),
            );
        }
        Embed {
            title: "Roll request".into(),
            description: lines.join("\n"),
            color: DARK_TEAL,
            ..Embed::default()
        }
    }

    pub fn render(&self, ids: &Ids<'_>) -> Message {
        let rows = match self.page {
            Page::Main => self.main_page(ids),
            Page::Options => self.options_page(ids),
            Page::Opposed => self.opposed_page(ids),
        };
        show(&self.card(), rows)
    }

    fn main_page(&self, ids: &Ids<'_>) -> Vec<Vec<Value>> {
        let person = |p: &Person| {
            let c = &p.character;
            Choice::new(
                p.sheet.roll_name(),
                c.id.to_string(),
                self.picked.contains(&c.id),
            )
            .about(status_name(&c.status))
        };
        let people: Vec<Choice> = self.roster.iter().take(25).map(person).collect();
        let mut who = menu_of_many(ids.of("who"), "Who rolls", &people);
        who["min_values"] = 1.into();
        let choice = |key: &str, picked: &Option<String>| {
            Choice::new(display(key), key, picked.as_deref() == Some(key))
        };
        let attributes: Vec<Choice> = ATTRIBUTES
            .iter()
            .map(|a| choice(a, &self.attribute))
            .collect();
        let mut skills: Vec<Choice> = SKILLS.iter().map(|s| choice(s, &self.skill)).collect();
        for kind in PATHS {
            let value = format!("pathtype:{kind}");
            let picked = self.skill.as_ref() == Some(&value);
            skills.push(Choice::new(
                format!("{} Path (each their own)", title(kind)),
                value,
                picked,
            ));
        }
        vec![
            vec![who],
            vec![menu(ids.of("attribute"), "Attribute", &attributes)],
            vec![menu(ids.of("skill"), "Skill or Path", &skills)],
            vec![
                button(ids.of("send"), "Send", Style::Success),
                button(ids.of("options"), "Options ▸", Style::Primary),
                ids.leave(),
            ],
        ]
    }

    fn options_page(&self, ids: &Ids<'_>) -> Vec<Vec<Value>> {
        let locked = self.opposed.is_some();
        let step = |action: &str, label: &str| {
            button_unless(locked, ids.of(action), label, Style::Secondary)
        };
        let (mark, style) = if self.hidden {
            ("✓ ", Style::Primary)
        } else {
            ("", Style::Secondary)
        };
        let opposed = if locked {
            "Opposition ▸"
        } else {
            "Opposed ▸"
        };
        vec![
            vec![
                step("difficulty-", "Diff −"),
                step("difficulty+", "Diff +"),
                button_unless(locked, ids.of("hidden"), format!("{mark}Hidden"), style),
            ],
            vec![
                ids.button("complication-", "Comp −"),
                ids.button("complication+", "Comp +"),
                ids.button("note", "Note"),
            ],
            vec![ids.button("opposed", opposed)],
            vec![
                button(ids.of("send"), "Send", Style::Success),
                button(ids.of("main"), "◂ Back", Style::Primary),
            ],
        ]
    }

    fn opposed_page(&self, ids: &Ids<'_>) -> Vec<Vec<Value>> {
        let mut rows = Vec::new();
        if self.npcs().next().is_some() {
            let npc = |p: &Person| {
                let id = p.character.id;
                Choice::new(p.sheet.roll_name(), id.to_string(), self.npc == Some(id))
            };
            let npcs: Vec<Choice> = self.npcs().map(npc).collect();
            rows.push(vec![menu(ids.of("npc"), "NPC from the roster", &npcs)]);
            // Once an NPC is picked, show their dots.
            let sheet = self.picked_npc().map(|p| &p.sheet);
            let choice = |key: &str, picked: &Option<String>| {
                let dots = sheet
                    .and_then(|s| s.trait_value(key))
                    .map_or(String::new(), |n| format!(" {n}"));
                Choice::new(
                    format!("{}{dots}", display(key)),
                    key,
                    picked.as_deref() == Some(key),
                )
            };
            let attributes: Vec<Choice> = ATTRIBUTES
                .iter()
                .map(|a| choice(a, &self.npc_attribute))
                .collect();
            let mut skills: Vec<Choice> =
                SKILLS.iter().map(|s| choice(s, &self.npc_skill)).collect();
            for path in sheet.map_or(&[][..], |s| &s.paths) {
                let value = format!("path:{}", norm(&path.name));
                let picked = self.npc_skill.as_ref() == Some(&value);
                skills.push(Choice::new(
                    format!("Path: {} {}", path.name, path.rating),
                    value,
                    picked,
                ));
            }
            rows.push(vec![menu(
                ids.of("npc_attribute"),
                "Their Attribute",
                &attributes,
            )]);
            rows.push(vec![menu(
                ids.of("npc_skill"),
                "Their Skill or Path",
                &skills,
            )]);
        }
        rows.push(vec![
            button_unless(
                self.npc_pool().is_none(),
                ids.of("use"),
                "Use this NPC",
                Style::Primary,
            ),
            ids.button("one-off", "One-off NPC"),
            button_unless(
                self.opposed.is_none(),
                ids.of("clear"),
                "No opposition",
                Style::Secondary,
            ),
        ]);
        rows.push(vec![button(ids.of("options"), "◂ Back", Style::Primary)]);
        rows
    }

    // Clicks

    pub async fn press(
        &mut self,
        app: &App,
        press: &Press,
        action: &str,
        ids: &Ids<'_>,
    ) -> Result<Next> {
        let picked = || Some(press.value().to_string());
        match action {
            "cancel" => return Ok(CANCEL),
            "who" => self.picked = press.values.iter().filter_map(|v| v.parse().ok()).collect(),
            "attribute" => self.attribute = picked(),
            "skill" => self.skill = picked(),
            "npc" => self.npc = press.value().parse().ok(),
            "npc_attribute" => self.npc_attribute = picked(),
            "npc_skill" => self.npc_skill = picked(),
            "main" => self.page = Page::Main,
            "options" => self.page = Page::Options,
            "opposed" => self.page = Page::Opposed,
            "difficulty-" => self.difficulty = (self.difficulty - 1).max(0),
            "difficulty+" => self.difficulty = (self.difficulty + 1).min(20),
            "complication-" => self.complication = (self.complication - 1).max(0),
            "complication+" => self.complication = (self.complication + 1).min(10),
            "hidden" => self.hidden = !self.hidden,
            "clear" => self.opposed = None,
            "use" => {
                let Some(pool) = self.npc_pool() else {
                    return sorry("Pick an NPC, an Attribute, and a Skill.");
                };
                (self.opposed, self.page) = (Some(pool), Page::Options);
            }
            "one-off" if press.form => {
                let pool = typed_pool(press.field("pool"), "The opposition")?;
                let name = Some(press.field("name"))
                    .filter(|n| !n.is_empty())
                    .unwrap_or("Opposition");
                (self.opposed, self.page) = (Some((name.into(), pool)), Page::Options);
            }
            "one-off" => {
                let (name, pool) = self
                    .opposed
                    .clone()
                    .map_or_else(Default::default, |(n, p)| (n, p.to_string()));
                let fields = [
                    Field::new("name", "Name", 60).value(name),
                    Field::new("pool", "Dice pool", 2).value(pool),
                ];
                app.discord
                    .ask(
                        press,
                        form(ids.of("one-off"), "One-off opposition", "", &fields),
                    )
                    .await?;
                return Ok(Next::Stay);
            }
            "note" if press.form => self.note = press.field("note").into(),
            "note" => {
                let field = Field::new("note", "Note", 200).optional().value(&self.note);
                app.discord
                    .ask(
                        press,
                        form(ids.of("note"), "What's at stake?", "", &[field]),
                    )
                    .await?;
                return Ok(Next::Stay);
            }
            "send" => {
                let place = app.place(press).await?;
                self.send(app, &place).await?;
                return Ok(Next::done("Request sent."));
            }
            _ => {}
        }
        Ok(Next::Show)
    }

    /// Post the request, with a Roll button for each character.
    async fn send(&self, app: &App, place: &Place) -> Result<()> {
        let entries = self.entries()?;
        for (person, pool) in &entries {
            let pool = parse_pool(pool, Some(&person.sheet))?;
            if pool.attribute.is_none() || pool.skill.is_none() {
                return sorry(
                    "A request's pool needs an Attribute and a Skill or Path, like Presence + Persuasion.",
                );
            }
        }
        let mut buttons = Vec::new();
        for (person, pool) in &entries {
            let id = app.store().create_request(&Request {
                id: 0,
                game_channel_id: place.game.channel_id,
                channel_id: place.channel,
                character_id: person.character.id,
                pool: pool.clone(),
                difficulty: self.difficulty,
                complication: self.complication,
                hidden: self.hidden,
                note: self.note.clone(),
                opposed_name: self.opposed.as_ref().map(|(name, _)| name.clone()),
                opposed_pool: self.opposed.as_ref().map(|(_, pool)| *pool),
                used: false,
            })?;
            let label = format!("Roll for {}", person.sheet.roll_name());
            buttons.push(with_emoji(
                button(format!("sp:req:{id}"), label, Style::Success),
                "🎲",
            ));
        }
        let first = entries.first().map_or("", |(_, pool)| pool);
        let mut lines = Vec::new();
        if entries.iter().all(|(_, pool)| pool == first) {
            lines.push(format!("## 🎲 Roll {first}"));
        } else {
            lines.push("## 🎲 Roll request".into());
            lines.extend(
                entries
                    .iter()
                    .map(|(p, pool)| format!("{}: {pool}", p.sheet.roll_name())),
            );
        }
        let mut terms = match &self.opposed {
            Some((name, _)) => format!("Opposed by {name}"),
            None if self.hidden => "Difficulty hidden".into(),
            None => format!("Difficulty {}", self.difficulty),
        };
        if self.complication != 0 {
            terms += &format!(" · Complication +{}", self.complication);
        }
        lines.push(terms);
        if !self.note.is_empty() {
            lines.push(format!("*{}*", self.note));
        }
        let who = |(p, _): &(&Person, String)| match p.character.owner_id {
            Some(owner) => format!("<@{owner}>"),
            None => p.sheet.roll_name().into(),
        };
        lines.push(entries.iter().map(who).collect::<Vec<_>>().join(" "));
        let rows = buttons.chunks(5).map(<[Value]>::to_vec).collect();
        app.discord
            .send(place.channel, Message::text(lines.join("\n")).rows(rows))
            .await?;
        Ok(())
    }
}
