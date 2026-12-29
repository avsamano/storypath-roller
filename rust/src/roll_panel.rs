//! The screens behind /roll: the roll panel, the pickers that lead to it, and Add Bonus.

use serde_json::Value;

use crate::db::{Character, Resources};
use crate::dice::RollSpec;
use crate::discord::{Error, Press, Result, sorry};
use crate::game::{App, Attempt, Place, facet_rating, injury_penalty, trait_label};
use crate::message::{
    Choice, DARK_TEAL, Embed, Field, Message, Style, button, button_unless, cut, form, menu,
    menu_of_many, title, with_emoji,
};
use crate::momentum;
use crate::panel::{Ids, Next, Screen};
use crate::render;
use crate::sheet::{self, Bonus, FACETS, Setup, Sheet, display, norm};

const PAGE: usize = 25; // what fits in one menu

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Main,
    Bonuses,
    Adjust,
}

/// What's been picked so far.
#[derive(Clone, Debug)]
pub struct Picks {
    pub attribute: Option<String>,
    pub skill: Option<String>,
    pub bonuses: Vec<String>,
    pub facet: Option<String>,
    pub enhancement: i64,
    pub dice: i64,
    pub momentum: i64,
    pub difficulty: Option<i64>,
    pub complication: i64,
    pub again: i64,
    pub injury: bool,
    pub note: String,
    /// Which saved setup this came from.
    pub setup: Option<usize>,
    pub request: Option<i64>,
    /// The SG set the Difficulty and Complication.
    pub locked: bool,
    pub hidden: bool,
    pub opposed: Option<(String, i64)>,
    /// Only the SG sees the result.
    pub secret: bool,
}

impl Default for Picks {
    fn default() -> Self {
        Self {
            attribute: None,
            skill: None,
            bonuses: Vec::new(),
            facet: None,
            enhancement: 0,
            dice: 0,
            momentum: 0,
            difficulty: None,
            complication: 0,
            again: 10,
            injury: false,
            note: String::new(),
            setup: None,
            request: None,
            locked: false,
            hidden: false,
            opposed: None,
            secret: false,
        }
    }
}

pub struct RollPanel {
    character: Character,
    sheet: Sheet,
    resources: Resources,
    /// The session's Momentum pool, when there's a session.
    pool: Option<i64>,
    sg: bool,
    picks: Picks,
    page: Page,
    bonus_page: usize,
    /// Shown once, after Save Roll Setup.
    saved: Option<String>,
}

/// Answer that the dice are rolling, and take the buttons away so nothing can be pressed twice.
async fn rolling(app: &App, press: &Press) -> Result<()> {
    app.discord
        .update(press, Message::new().replace_all().content("Rolling…"))
        .await
}

/// Roll, then say how it went on the panel's message.
async fn roll_and_close(
    app: &App,
    press: &Press,
    place: &Place,
    attempt: Attempt<'_>,
    done: &str,
) -> Result<bool> {
    let (message, rolled) = match app.post_roll(place, attempt).await {
        Ok(None) => (Message::text(done), true),
        Ok(Some(shown)) => (
            Message::text(format!("🔒 {}", shown.plain))
                .embed(&shown.card)
                .file(shown.picture),
            true,
        ),
        Err(Error::User(text)) => (Message::text(text), false),
        Err(e) => return Err(e),
    };
    app.discord.change(&press.token, message).await?;
    Ok(rolled)
}

impl RollPanel {
    pub fn screen(app: &App, place: &Place, character: Character, picks: Picks) -> Result<Screen> {
        let resources = app.store().resources(&character, place.session.as_ref())?;
        Ok(Screen::Roll(Box::new(Self {
            sheet: character.sheet()?,
            character,
            resources,
            pool: place.session.as_ref().map(|s| s.momentum),
            sg: place.sg,
            picks,
            page: Page::default(),
            bonus_page: 0,
            saved: None,
        })))
    }

    fn max_momentum(&self) -> i64 {
        self.pool.map_or(0, momentum::max_spend)
    }

    /// The sheet's bonuses that can apply to the Skill picked now.
    fn bonuses(&self) -> Vec<&Bonus> {
        self.sheet
            .bonuses_for(self.picks.skill.as_deref().unwrap_or_default())
    }

    fn is_picked(&self, bonus: &Bonus) -> bool {
        self.picks.bonuses.contains(&bonus.name)
    }

    /// The picked bonuses that still fit the Skill, in the order they were picked.
    fn applied(&self) -> Vec<&Bonus> {
        let skill = self.picks.skill.as_deref().unwrap_or_default();
        self.picks
            .bonuses
            .iter()
            .filter_map(|n| self.sheet.bonus(n))
            .filter(|b| b.fits(skill))
            .collect()
    }

    fn spec(&self) -> Result<RollSpec> {
        let p = &self.picks;
        let (pool, label) = match (&p.attribute, &p.skill) {
            // A plain pool, for a roll that isn't built from the sheet.
            (None, None) if p.dice > 0 => (p.dice, format!("{} dice", p.dice)),
            (Some(attribute), Some(skill)) => {
                let dots = |key: &str| self.sheet.trait_value(key).unwrap_or(0);
                let mut label = format!(
                    "{} + {}",
                    trait_label(attribute, &self.sheet),
                    trait_label(skill, &self.sheet)
                );
                if p.dice != 0 {
                    label += &format!(" {} {}", if p.dice > 0 { '+' } else { '−' }, p.dice.abs());
                }
                (dots(attribute) + dots(skill) + p.dice, label)
            }
            _ => {
                return sorry(
                    "Pick an Attribute and a Skill first. For plain dice, use Dice + on the Adjust page.",
                );
            }
        };
        let mut spec = RollSpec {
            label,
            pool: pool.max(0),
            target: self.sheet.target(),
            again: p.again,
            enhancement: p.enhancement,
            difficulty: p.difficulty.unwrap_or(1),
            difficulty_hidden: p.hidden,
            momentum: p.momentum,
            note: p.note.clone(),
            skill: p.skill.clone().unwrap_or_default(),
            ..RollSpec::default()
        };
        if p.enhancement != 0 {
            spec.enhancement_notes.push(format!("{:+}", p.enhancement));
        }
        for bonus in self.applied() {
            spec.enhancement += bonus.value;
            spec.enhancement_notes.push(bonus.label());
        }
        if p.complication != 0 {
            spec.complications.push(p.complication);
            spec.complication_notes
                .push(format!("+{} set", p.complication));
        }
        if let (true, Some((penalty, name))) = (p.injury, injury_penalty(&self.resources)) {
            spec.complications.push(penalty);
            spec.complication_notes.push(name);
        }
        Ok(spec)
    }

    fn card(&mut self) -> Embed {
        let p = &self.picks;
        let mut lines = Vec::new();
        if let Some(saved) = self.saved.take() {
            lines.push(format!("✓ {saved}\n"));
        }
        if let Ok(spec) = self.spec() {
            let mut first = format!("**{}**: {} dice", spec.label, spec.pool);
            if p.momentum != 0 {
                first += &format!(" + {} Momentum dice", p.momentum);
            }
            lines.push(first);
            let facet = p
                .facet
                .as_deref()
                .map_or(0, |f| facet_rating(&self.sheet, f));
            if spec.enhancement != 0 || facet != 0 {
                let mut line = format!("Enhancement +{}", spec.enhancement + facet);
                if let (Some(name), true) = (&p.facet, facet != 0) {
                    line += &format!(" (includes {} Facet, costs 1 Inspiration)", title(name));
                }
                lines.push(line);
            }
            lines.push(match (p.hidden, p.difficulty) {
                (true, _) => "Difficulty set by the SG".into(),
                (_, Some(difficulty)) => format!("Difficulty {difficulty}"),
                (_, None) => format!("Difficulty {} (not set)", spec.difficulty),
            });
            if !spec.complications.is_empty() {
                let each: Vec<String> =
                    spec.complications.iter().map(|c| format!("+{c}")).collect();
                lines.push(format!("Complications {}", each.join(", ")));
            }
            if p.again != 10 {
                lines.push(format!("{}-again", p.again));
            }
            if let Some((name, _)) = &p.opposed {
                lines.push(format!("Opposed by {name}"));
            }
            if !p.note.is_empty() {
                lines.push(format!("*{}*", p.note));
            }
            if p.secret {
                lines.push("**Secret**: only you see the result".into());
            }
        } else {
            lines.push("Pick an Attribute and a Skill, or a saved roll setup.".into());
            lines.push(
                "For plain dice that aren't on your sheet, press Adjust and use Dice +.".into(),
            );
        }
        let momentum = self
            .pool
            .map_or("No session here, so no Momentum".into(), |pool| {
                format!("Momentum pool {pool}, spend up to {}", self.max_momentum())
            });
        Embed {
            title: format!("Roll for {}", self.sheet.roll_name()),
            description: lines.join("\n"),
            color: DARK_TEAL,
            footer: format!("Inspiration {} · {momentum}", self.resources.inspiration),
            ..Embed::default()
        }
    }

    /// The Bonuses button says how many the sheet has, so they're hard to forget.
    fn bonus_label(&self) -> String {
        let all = self.bonuses();
        match (all.len(), all.iter().filter(|b| self.is_picked(b)).count()) {
            (0, _) => "Bonuses ▸".into(),
            (total, 0) => format!("Bonuses ({total}) ▸"),
            (total, picked) => format!("Bonuses {picked} of {total} ▸"),
        }
    }

    // At most three buttons a row, so they're easy to tap on a phone.

    pub fn render(&mut self, ids: &Ids<'_>) -> Message {
        let rows = match self.page {
            Page::Main => self.main_page(ids),
            Page::Bonuses => self.bonus_rows(ids),
            Page::Adjust => self.adjust_page(ids),
        };
        Message::new().no_text().embed(&self.card()).rows(rows)
    }

    fn main_page(&self, ids: &Ids<'_>) -> Vec<Vec<Value>> {
        let (p, sheet) = (&self.picks, &self.sheet);
        let mut rows = Vec::new();
        if !sheet.setups.is_empty() {
            let setup = |(i, s): (usize, &Setup)| {
                Choice::new(&s.name, i.to_string(), p.setup == Some(i)).about(format!(
                    "{} + {}",
                    display(&s.attribute),
                    trait_label(&s.skill, sheet)
                ))
            };
            let setups: Vec<Choice> = sheet.setups.iter().enumerate().map(setup).collect();
            rows.push(vec![menu(ids.of("setup"), "Saved roll setups", &setups)]);
        }
        let dots = |list: &[(&'static str, i64)], picked: &Option<String>| -> Vec<Choice> {
            let choice = |(key, n): &(&'static str, i64)| {
                Choice::new(
                    format!("{} {n}", display(key)),
                    *key,
                    picked.as_deref() == Some(key),
                )
            };
            list.iter().map(choice).collect()
        };
        rows.push(vec![menu(
            ids.of("attribute"),
            "Attribute",
            &dots(&sheet.attributes, &p.attribute),
        )]);
        let mut skills = dots(&sheet.skills, &p.skill);
        for path in &sheet.paths {
            let value = format!("path:{}", norm(&path.name));
            let picked = p.skill.as_ref() == Some(&value);
            skills.push(Choice::new(
                format!("Path: {} {}", path.name, path.rating),
                value,
                picked,
            ));
        }
        rows.push(vec![menu(ids.of("skill"), "Skill or Path", &skills)]);
        rows.push(vec![
            self.roll_button(ids),
            button(ids.of("page:bonuses"), self.bonus_label(), Style::Primary),
            button(ids.of("page:adjust"), "Adjust ▸", Style::Primary),
        ]);
        rows.push(vec![
            button(ids.of("note"), "Note", Style::Secondary),
            button_unless(
                p.attribute.is_none() || p.skill.is_none(),
                ids.of("save"),
                "Save Roll Setup",
                Style::Secondary,
            ),
            button(ids.of("cancel"), "Cancel", Style::Danger),
        ]);
        rows
    }

    fn roll_button(&self, ids: &Ids<'_>) -> Value {
        with_emoji(button(ids.of("roll"), "Roll", Style::Success), "🎲")
    }

    /// The bonuses on the menu page showing now.
    fn shown_bonuses(&self) -> Vec<&Bonus> {
        self.bonuses()
            .into_iter()
            .skip(self.bonus_page * PAGE)
            .take(PAGE)
            .collect()
    }

    fn bonus_pages(&self) -> usize {
        self.bonuses().len().div_ceil(PAGE).max(1)
    }

    fn bonus_rows(&self, ids: &Ids<'_>) -> Vec<Vec<Value>> {
        let mut rows = Vec::new();
        let shown = self.shown_bonuses();
        if !shown.is_empty() {
            let choices: Vec<Choice> = shown
                .iter()
                .map(|b| bonus_choice(b, self.is_picked(b)))
                .collect();
            rows.push(vec![menu_of_many(
                ids.of("bonuses"),
                "Bonuses that apply",
                &choices,
            )]);
        }
        let mut facets = vec![Choice::new("No Facet", "none", self.picks.facet.is_none())];
        for name in FACETS {
            let rating = facet_rating(&self.sheet, name);
            if rating != 0 {
                let picked = self.picks.facet.as_deref() == Some(name);
                let choice = Choice::new(format!("{} Facet +{rating}", title(name)), name, picked);
                facets.push(choice.about("Costs 1 Inspiration"));
            }
        }
        let mut facet = menu(ids.of("facet"), "Spend Inspiration on a Facet", &facets);
        facet["disabled"] = (facets.len() == 1 || self.resources.inspiration < 1).into();
        rows.push(vec![facet]);
        let mut steps = vec![
            button(ids.of("enhancement-"), "Enh −", Style::Secondary),
            button(ids.of("enhancement+"), "Enh +", Style::Secondary),
        ];
        let pages = self.bonus_pages();
        if pages > 1 {
            let label = format!("Bonuses {}/{pages}", self.bonus_page + 1);
            steps.push(button(ids.of("more"), label, Style::Secondary));
        }
        rows.push(steps);
        rows.push(vec![
            self.roll_button(ids),
            button(ids.of("note"), "Note", Style::Secondary),
            button(ids.of("page:main"), "◂ Back", Style::Primary),
        ]);
        rows
    }

    fn adjust_page(&self, ids: &Ids<'_>) -> Vec<Vec<Value>> {
        let p = &self.picks;
        let steps = |name: &str, label: &str, off: bool| {
            vec![
                button_unless(
                    off,
                    ids.of(&format!("{name}-")),
                    format!("{label} −"),
                    Style::Secondary,
                ),
                button_unless(
                    off,
                    ids.of(&format!("{name}+")),
                    format!("{label} +"),
                    Style::Secondary,
                ),
            ]
        };
        let toggle = |on: bool, action: &str, label: &str, style: Style| {
            let (mark, style) = if on {
                ("✓ ", style)
            } else {
                ("", Style::Secondary)
            };
            button(ids.of(action), format!("{mark}{label}"), style)
        };
        let mut momentum = steps("momentum", "Mom", self.pool.is_none() || p.secret);
        momentum.push(button(
            ids.of("again"),
            format!("{}-again", p.again),
            Style::Secondary,
        ));
        let mut dice = steps("dice", "Dice", false);
        if let Some((penalty, name)) = injury_penalty(&self.resources) {
            dice.push(toggle(
                p.injury,
                "injury",
                &format!("{name} +{penalty}"),
                Style::Danger,
            ));
        }
        let mut difficulty = steps("difficulty", "Diff", p.locked);
        if self.sg && p.request.is_none() {
            difficulty.push(toggle(p.secret, "secret", "Secret", Style::Primary));
        }
        let complication = steps("complication", "Comp", p.locked);
        let last = vec![
            self.roll_button(ids),
            button(ids.of("page:main"), "◂ Back", Style::Primary),
        ];
        vec![momentum, dice, difficulty, complication, last]
    }

    // Clicks

    pub async fn press(
        &mut self,
        app: &App,
        press: &Press,
        action: &str,
        ids: &Ids<'_>,
    ) -> Result<Next> {
        let limit = self.max_momentum();
        let p = &mut self.picks;
        let picked = || Some(press.value().to_string());
        match action {
            "attribute" => (p.attribute, p.setup) = (picked(), None),
            "skill" => (p.skill, p.setup, self.bonus_page) = (picked(), None, 0),
            "facet" => p.facet = picked().filter(|f| f != "none"),
            "setup" => self.use_setup(press.value()),
            "bonuses" => {
                let shown: Vec<String> = self
                    .shown_bonuses()
                    .iter()
                    .map(|b| b.name.clone())
                    .collect();
                self.picks.bonuses.retain(|name| !shown.contains(name));
                self.picks.bonuses.extend(press.values.iter().cloned());
            }
            "again" => p.again = if p.again == 8 { 10 } else { p.again - 1 },
            "injury" => p.injury = !p.injury,
            "secret" => {
                p.secret = !p.secret;
                if p.secret {
                    p.momentum = 0;
                }
            }
            "more" => self.bonus_page = (self.bonus_page + 1) % self.bonus_pages(),
            "page:main" => self.page = Page::Main,
            "page:bonuses" => self.page = Page::Bonuses,
            "page:adjust" => self.page = Page::Adjust,
            "note" if press.form => p.note = press.field("note").into(),
            "note" => {
                let field = Field::new("note", "Note", 200).optional().value(&p.note);
                app.discord
                    .ask(
                        press,
                        form(ids.of("note"), "What are you attempting?", "", &[field]),
                    )
                    .await?;
                return Ok(Next::Stay);
            }
            "save" if press.form => self.save_setup(app, press.field("name"))?,
            "save" => {
                app.discord.ask(press, self.save_form(ids)).await?;
                return Ok(Next::Stay);
            }
            "cancel" => {
                app.discord
                    .update(
                        press,
                        Message::new().replace_all().content("Roll cancelled."),
                    )
                    .await?;
                return Ok(Next::Close);
            }
            "roll" => return self.roll(app, press).await,
            _ => {
                let (what, by) = match action.split_at_checked(action.len().saturating_sub(1)) {
                    Some((what, "+")) => (what, 1),
                    Some((what, "-")) => (what, -1),
                    _ => ("", 0),
                };
                let step = |n: i64, low: i64, high: i64| (n + by).min(high).max(low);
                match what {
                    "enhancement" => p.enhancement = step(p.enhancement, -10, 20),
                    "dice" => p.dice = step(p.dice, -20, 20),
                    "momentum" => p.momentum = step(p.momentum, 0, limit),
                    "difficulty" => p.difficulty = Some(step(p.difficulty.unwrap_or(1), 0, 20)),
                    "complication" => p.complication = step(p.complication, 0, 10),
                    _ => {}
                }
            }
        }
        Ok(Next::Show)
    }

    fn use_setup(&mut self, value: &str) {
        let Some((i, setup)) = value
            .parse()
            .ok()
            .and_then(|i: usize| Some((i, self.sheet.setups.get(i)?)))
        else {
            return;
        };
        let p = &mut self.picks;
        (p.setup, p.attribute, p.skill) = (
            Some(i),
            Some(setup.attribute.clone()),
            Some(setup.skill.clone()),
        );
        let bonuses = setup
            .bonuses
            .iter()
            .filter_map(|n| self.sheet.bonus(n))
            .filter(|b| b.fits(&setup.skill));
        p.bonuses = bonuses.map(|b| b.name.clone()).collect();
        if p.note.is_empty() {
            p.note.clone_from(&setup.note);
        }
        self.bonus_page = 0;
    }

    fn save_form(&self, ids: &Ids<'_>) -> Value {
        let p = &self.picks;
        let name =
            |key: &Option<String>| trait_label(key.as_deref().unwrap_or_default(), &self.sheet);
        let pool = format!("{} + {}", name(&p.attribute), name(&p.skill));
        let mut parts = vec![format!("**{pool}**")];
        let bonuses: Vec<String> = self.applied().iter().map(|b| b.label()).collect();
        if !bonuses.is_empty() {
            parts.push(bonuses.join(", "));
        }
        if !p.note.is_empty() {
            parts.push("your note".into());
        }
        let saves = match parts.split_last() {
            Some((last, [first])) => format!("{first} and {last}"),
            Some((last, rest)) if !rest.is_empty() => format!("{}, and {last}", rest.join(", ")),
            _ => parts.concat(),
        };
        let intro = format!(
            "Saves {saves}, so you can pick them again from Saved roll setups. \
             It doesn't save this roll's result: the dice are rolled fresh every time."
        );
        let current = p
            .setup
            .and_then(|i| self.sheet.setups.get(i))
            .map(|s| s.name.clone());
        let mut field = Field::new("name", "Name", 60).value(cut(&current.unwrap_or(pool), 60));
        field.about = "Using an existing name replaces that setup.";
        form(ids.of("save"), "Save Roll Setup", &intro, &[field])
    }

    /// Save the Attribute, Skill, bonuses, and note for next time. Never the dice.
    fn save_setup(&mut self, app: &App, name: &str) -> Result<()> {
        let (Some(attribute), Some(skill)) =
            (self.picks.attribute.clone(), self.picks.skill.clone())
        else {
            return sorry("Pick an Attribute and a Skill first.");
        };
        let store = app.store();
        // The sheet may have changed since the panel opened.
        let Some(fresh) = store.character(self.character.id)? else {
            return sorry("That character is gone.");
        };
        self.sheet = fresh.sheet()?;
        let bonuses = self.applied().iter().map(|b| b.name.clone()).collect();
        let setup = Setup {
            name: name.into(),
            attribute,
            skill,
            bonuses,
            note: self.picks.note.clone(),
        };
        let (text, sheet, replaced) = sheet::save_setup(&fresh.sheet_yaml, &self.sheet, &setup)?;
        store.update_sheet(fresh.id, &text, None)?;
        self.sheet = sheet;
        self.character = store.character(fresh.id)?.unwrap_or(fresh);
        let place = self
            .sheet
            .setups
            .iter()
            .position(|s| norm(&s.name) == norm(name));
        self.picks.setup = place.filter(|i| *i < PAGE);
        let word = if replaced { "Updated" } else { "Saved" };
        self.saved = Some(format!(
            "{word} roll setup: {name}. The dice are rolled fresh every time."
        ));
        Ok(())
    }

    async fn roll(&mut self, app: &App, press: &Press) -> Result<Next> {
        let spec = self.spec()?;
        rolling(app, press).await?;
        let place = app.place(press).await?; // fresh session numbers
        let p = &self.picks;
        if let Some(id) = p.request {
            let used = app.store().request(id)?.is_some_and(|r| r.used);
            if used {
                let text = Message::text("That roll request was already used.");
                app.discord.change(&press.token, text).await?;
                return Ok(Next::Close);
            }
        }
        let attempt = Attempt {
            character: Some(&self.character),
            actor: self.sheet.roll_name(),
            spec,
            facet: p.facet.as_deref(),
            secret: p.secret,
            request: p.request,
            opposed: p.opposed.clone(),
        };
        let done = "Rolled. Run /roll again for another.";
        if roll_and_close(app, press, &place, attempt, done).await?
            && let Some(id) = p.request
        {
            app.store().use_request(id)?;
        }
        Ok(Next::Close)
    }
}

fn bonus_choice(bonus: &Bonus, picked: bool) -> Choice {
    let about = if bonus.applies_to.is_empty() {
        bonus.kind.name()
    } else {
        &bonus.applies_to
    };
    Choice::new(bonus.label(), &bonus.name, picked).about(about)
}

async fn cancelled(app: &App, press: &Press) -> Result<Next> {
    app.discord
        .update(press, Message::new().replace_all().content("Cancelled."))
        .await?;
    Ok(Next::Close)
}

/// The SG picks any character, or rolls for a one-off NPC.
#[derive(Default)]
pub struct SgPicker {
    roster: Vec<(i64, String)>,
    secret: bool,
}

impl SgPicker {
    pub fn screen(app: &App, place: &Place) -> Result<Screen> {
        let mut roster = Vec::new();
        for c in app
            .store()
            .characters(place.game.channel_id, Some(&["npc", "active"]))?
        {
            roster.push((c.status != "npc", c.sheet()?.roll_name().to_string(), c.id));
        }
        // NPCs first, each by name.
        roster.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        let named = |(player, name, id): (bool, String, i64)| {
            (
                id,
                format!("{name} ({})", if player { "active" } else { "NPC" }),
            )
        };
        Ok(Screen::SgPicker(Self {
            roster: roster.into_iter().map(named).collect(),
            secret: false,
        }))
    }

    pub fn render(&self, ids: &Ids<'_>) -> Message {
        let mut text =
            "Pick a character to open their roll panel, or roll for a one-off NPC.".to_string();
        if self.secret {
            text += "\nOne-off NPC rolls are **secret**: only you see the result.";
        }
        let (mark, style) = if self.secret {
            ("✓ ", Style::Primary)
        } else {
            ("", Style::Secondary)
        };
        let buttons = vec![
            button(ids.of("npc"), "One-off NPC", Style::Primary),
            button(ids.of("secret"), format!("{mark}Secret"), style),
            button(ids.of("cancel"), "Cancel", Style::Danger),
        ];
        let card = Embed {
            title: "SG roll".into(),
            description: text,
            color: DARK_TEAL,
            ..Embed::default()
        };
        let rows = vec![character_menu(ids, &self.roster), buttons];
        Message::new().no_text().embed(&card).rows(rows)
    }

    pub async fn press(
        &mut self,
        app: &App,
        press: &Press,
        action: &str,
        ids: &Ids<'_>,
    ) -> Result<Next> {
        match action {
            "secret" => self.secret = !self.secret,
            "cancel" => return cancelled(app, press).await,
            "character" => {
                let picks = Picks {
                    secret: self.secret,
                    ..Picks::default()
                };
                return open_picked(app, press, picks).await;
            }
            "npc" if press.form => return self.roll_npc(app, press).await,
            "npc" => {
                let fields = [
                    Field::new("name", "Name", 60),
                    Field::new("pool", "Dice pool", 2),
                    Field::new("difficulty", "Difficulty (blank for 1)", 2).optional(),
                    Field::new("note", "Note", 200).optional(),
                ];
                app.discord
                    .ask(press, form(ids.of("npc"), "One-off NPC roll", "", &fields))
                    .await?;
                return Ok(Next::Stay);
            }
            _ => {}
        }
        Ok(Next::Show)
    }

    async fn roll_npc(&self, app: &App, press: &Press) -> Result<Next> {
        let place = app.place(press).await?;
        let Some(pool) = digits(press.field("pool")).filter(|n| (1..=40).contains(n)) else {
            return sorry("The NPC needs a number of dice from 1 to 40.");
        };
        let difficulty = match press.field("difficulty") {
            "" => 1,
            text => match digits(text) {
                Some(n) => n,
                None => return sorry("Difficulty needs to be a number."),
            },
        };
        let label = format!("{pool} dice");
        let spec = RollSpec {
            label,
            pool,
            difficulty,
            note: press.field("note").into(),
            ..RollSpec::default()
        };
        rolling(app, press).await?;
        let name = press.field("name");
        let attempt = Attempt {
            character: None,
            actor: if name.is_empty() { "NPC" } else { name },
            spec,
            facet: None,
            secret: self.secret,
            request: None,
            opposed: None,
        };
        roll_and_close(
            app,
            press,
            &place,
            attempt,
            "Rolled. Run the command again for another.",
        )
        .await?;
        Ok(Next::Close)
    }
}

/// A whole number typed with only digits.
fn digits(text: &str) -> Option<i64> {
    text.parse()
        .ok()
        .filter(|_| text.bytes().all(|b| b.is_ascii_digit()))
}

fn character_menu(ids: &Ids<'_>, roster: &[(i64, String)]) -> Vec<Value> {
    let choices: Vec<Choice> = roster
        .iter()
        .map(|(id, name)| Choice::new(name, id.to_string(), false))
        .collect();
    if choices.is_empty() {
        vec![]
    } else {
        vec![menu(ids.of("character"), "Character", &choices)]
    }
}

/// Open the roll panel for the character picked in a menu.
async fn open_picked(app: &App, press: &Press, picks: Picks) -> Result<Next> {
    let place = app.place(press).await?;
    let id = press.value().parse().unwrap_or_default();
    let found = app
        .store()
        .character(id)?
        .filter(|c| c.game_channel_id == place.game.channel_id);
    let Some(character) = found else {
        return sorry("That character is gone.");
    };
    Ok(Next::Open(RollPanel::screen(
        app, &place, character, picks,
    )?))
}

/// For a player with more than one character: pick who rolls.
pub struct WhoPicker {
    mine: Vec<(i64, String)>,
}

impl WhoPicker {
    pub fn render(&self, ids: &Ids<'_>) -> Message {
        let card = Embed {
            title: "Who's rolling?".into(),
            color: DARK_TEAL,
            ..Embed::default()
        };
        let cancel = button(ids.of("cancel"), "Cancel", Style::Danger);
        Message::new()
            .no_text()
            .embed(&card)
            .rows(vec![character_menu(ids, &self.mine), vec![cancel]])
    }

    pub async fn press(&mut self, app: &App, press: &Press, action: &str) -> Result<Next> {
        match action {
            "character" => open_picked(app, press, Picks::default()).await,
            "cancel" => cancelled(app, press).await,
            _ => Ok(Next::Show),
        }
    }
}

/// /roll
pub async fn open(app: &App, press: &Press) -> Result<()> {
    let place = app.place(press).await?;
    let screen = if place.sg {
        SgPicker::screen(app, &place)?
    } else {
        let mut mine = app.store().owned(place.game.channel_id, press.user)?;
        mine.retain(|c| c.status == "active");
        match mine.len() {
            0 => {
                return sorry(
                    "You don't have an active character in this game. Run /character to import one.",
                );
            }
            1 => RollPanel::screen(app, &place, mine.remove(0), Picks::default())?,
            _ => {
                let mut names = Vec::new();
                for c in mine {
                    names.push((c.id, c.sheet()?.roll_name().to_string()));
                }
                Screen::Who(WhoPicker { mine: names })
            }
        }
    };
    app.open_panel(press, screen).await
}

/// Add a forgotten bonus after the roll.
pub struct BonusPanel {
    roll: i64,
    actor: String,
    sg: bool,
    hidden: bool,
    opponent: Option<String>,
    options: Vec<Bonus>,
    picked: Vec<String>,
}

impl BonusPanel {
    pub async fn open(app: &App, press: &Press, id: i64) -> Result<()> {
        let place = app.place(press).await?;
        let panel = {
            let store = app.store();
            let Some(roll) = store.roll(id)? else {
                return sorry("That roll is gone.");
            };
            let character = roll
                .character_id
                .map(|c| store.character(c))
                .transpose()?
                .flatten();
            let owner = character
                .as_ref()
                .is_some_and(|c| c.owner_id == Some(press.user));
            if !(place.sg || owner || roll.user_id == press.user) {
                return sorry("Only the player who rolled or the SG can add a bonus to this roll.");
            }
            let session = roll
                .session_id
                .map(|s| store.session(s))
                .transpose()?
                .flatten();
            if session.is_some_and(|s| !s.active) {
                return sorry("This roll's session has ended.");
            }
            let payload = crate::game::payload(&roll)?;
            let spec = &payload.result.spec;
            let mut options = Vec::new();
            if let Some(c) = character {
                let used = |b: &Bonus| {
                    spec.enhancement_notes
                        .iter()
                        .any(|note| note.starts_with(&b.label()))
                };
                let sheet = c.sheet()?;
                let fits = sheet.bonuses_for(&spec.skill).into_iter();
                options = fits
                    .filter(|b| !used(b) && (owner || !b.secret))
                    .take(PAGE)
                    .cloned()
                    .collect();
            }
            Self {
                roll: id,
                actor: roll.actor,
                sg: place.sg,
                hidden: spec.difficulty_hidden,
                opponent: payload.opposed.filter(|_| place.sg).map(|o| o.name),
                options,
                picked: Vec::new(),
            }
        };
        app.open_panel(press, Screen::Bonus(panel)).await
    }

    pub fn render(&self, ids: &Ids<'_>) -> Message {
        let mut rows = Vec::new();
        if !self.options.is_empty() {
            let choice = |b: &Bonus| bonus_choice(b, self.picked.contains(&b.name));
            let choices: Vec<Choice> = self.options.iter().map(choice).collect();
            rows.push(vec![menu_of_many(
                ids.of("bonuses"),
                "Bonuses from the sheet",
                &choices,
            )]);
        }
        let mut buttons = vec![
            button_unless(
                self.picked.is_empty(),
                ids.of("add"),
                "Add to Roll",
                Style::Success,
            ),
            button(ids.of("other"), "Other Bonus", Style::Secondary),
        ];
        if let Some(name) = &self.opponent {
            buttons.push(button(
                ids.of("opponent"),
                format!("Add to {name}"),
                Style::Secondary,
            ));
        }
        rows.push(buttons);
        let text = format!(
            "Add a bonus to {}'s roll. Enhancement doesn't change the dice, so this gives the same result as \
             picking it before rolling.",
            self.actor
        );
        Message::text(text).rows(rows).quiet()
    }

    pub async fn press(
        &mut self,
        app: &App,
        press: &Press,
        action: &str,
        ids: &Ids<'_>,
    ) -> Result<Next> {
        match action {
            "bonuses" => {
                self.picked.clone_from(&press.values);
                Ok(Next::Show)
            }
            "add" => {
                let named = |n: &String| self.options.iter().find(|b| b.name == *n);
                let items = self
                    .picked
                    .iter()
                    .filter_map(named)
                    .map(|b| (b.name.clone(), b.value))
                    .collect();
                self.apply(app, press, items, false).await
            }
            "other" | "opponent" if press.form => {
                let Ok(value) = press.field("amount").trim_start_matches('+').parse::<i64>() else {
                    return sorry("Enhancement should be a number, like 1 or 2.");
                };
                if !(1..=10).contains(&value) {
                    return sorry("Enhancement should be from 1 to 10.");
                }
                let name = press.field("name");
                if name.is_empty() {
                    return sorry("Name the bonus, like Keen Sense or Good Lighting.");
                }
                self.apply(app, press, vec![(name.into(), value)], action == "opponent")
                    .await
            }
            "other" | "opponent" => {
                let mut name = Field::new("name", "What's the bonus?", 60);
                name.placeholder = "Keen Sense (Sight)";
                let fields = [name, Field::new("amount", "Enhancement", 2).value("1")];
                let title = match &self.opponent {
                    Some(opponent) if action == "opponent" => format!("Add a Bonus to {opponent}"),
                    _ => "Add a Bonus".into(),
                };
                app.discord
                    .ask(press, form(ids.of(action), &title, "", &fields))
                    .await?;
                Ok(Next::Stay)
            }
            _ => Ok(Next::Show),
        }
    }

    async fn apply(
        &self,
        app: &App,
        press: &Press,
        items: Vec<(String, i64)>,
        opponent: bool,
    ) -> Result<Next> {
        if items.is_empty() {
            return sorry("Pick a bonus first.");
        }
        let payload = app
            .add_bonus(self.roll, &items, &press.name, opponent)
            .await?;
        let added: Vec<String> = items
            .iter()
            .map(|(name, value)| format!("{name} +{value}"))
            .collect();
        let added = added.join(", ");
        let text = if self.hidden && !self.sg {
            format!("Added {added}. The SG has the new result.")
        } else {
            format!(
                "Added {added}. Now: {}",
                render::sg_outcome_line(&self.actor, &payload)
            )
        };
        app.discord
            .update(press, Message::text(text).rows(vec![]).quiet())
            .await?;
        Ok(Next::Close)
    }
}
