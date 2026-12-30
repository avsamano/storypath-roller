//! Rolling initiative for a whole session.

use std::cmp::Reverse;

use crate::animation::{Entrant, Scene};
use crate::character_panel::roll_initiative;
use crate::db::Character;
use crate::dice::{count_successes, format_chains, roll_pool};
use crate::discord::{Press, Result, sorry};
use crate::game::{App, Place};
use crate::message::{
    Choice, DARK_TEAL, Embed, Field, Message, Style, button, button_unless, form, menu_of_many,
};
use crate::panel::{CANCEL, Ids, Next, Screen, show};
use crate::roll_panel::digits;
use crate::sheet::Sheet;

pub struct InitiativePanel {
    cast: Vec<Sheet>,
    /// The game's NPCs who aren't in the session's cast.
    npcs: Vec<(i64, Sheet)>,
    picked: Vec<i64>,
    one_offs: Vec<(String, i64)>,
}

/// A number of dice typed in a form.
pub fn typed_pool(text: &str, whose: &str) -> Result<i64> {
    match digits(text).filter(|n| (1..=40).contains(n)) {
        Some(n) => Ok(n),
        None => sorry(format!("{whose} needs a number of dice from 1 to 40.")),
    }
}

impl InitiativePanel {
    pub fn screen(app: &App, place: &Place) -> Result<Screen> {
        let Some(session) = &place.session else {
            return sorry("Initiative needs a session in this thread.");
        };
        let store = app.store();
        let mut cast = Vec::new();
        for c in store
            .cast(session)?
            .iter()
            .filter(|c| matches!(c.status.as_str(), "active" | "npc"))
        {
            cast.push(c.sheet()?);
        }
        let outside = |c: &Character| !session.cast_ids.contains(&c.id);
        let mut npcs = Vec::new();
        for c in store
            .characters(place.game.channel_id, Some(&["npc"]))?
            .iter()
            .filter(|c| outside(c))
            .take(25)
        {
            npcs.push((c.id, c.sheet()?));
        }
        let (picked, one_offs) = (Vec::new(), Vec::new());
        Ok(Screen::Initiative(Box::new(Self {
            cast,
            npcs,
            picked,
            one_offs,
        })))
    }

    fn picked_npcs(&self) -> impl Iterator<Item = &Sheet> {
        self.npcs
            .iter()
            .filter(|(id, _)| self.picked.contains(id))
            .map(|(_, sheet)| sheet)
    }

    pub fn render(&self, ids: &Ids<'_>) -> Message {
        let names = |list: Vec<String>, none: &str| {
            if list.is_empty() {
                none.into()
            } else {
                list.join(", ")
            }
        };
        let cast = self.cast.iter().map(|s| s.roll_name().into()).collect();
        let mut npcs: Vec<String> = self.picked_npcs().map(|s| s.roll_name().into()).collect();
        npcs.extend(
            self.one_offs
                .iter()
                .map(|(name, pool)| format!("{name} ({pool} dice)")),
        );
        let text = format!(
            "**Rolling for**: {}\n**NPCs**: {}",
            names(cast, "nobody in the cast yet"),
            names(npcs, "none")
        );
        let card = Embed {
            title: "Initiative".into(),
            description: text,
            color: DARK_TEAL,
            ..Embed::default()
        };
        let mut rows = Vec::new();
        if !self.npcs.is_empty() {
            let choice = |(id, s): &(i64, Sheet)| {
                Choice::new(s.roll_name(), id.to_string(), self.picked.contains(id))
            };
            let choices: Vec<Choice> = self.npcs.iter().map(choice).collect();
            rows.push(vec![menu_of_many(
                ids.of("npcs"),
                "NPCs from the roster",
                &choices,
            )]);
        }
        rows.push(vec![
            ids.button("add", "Add NPC"),
            button_unless(
                self.one_offs.is_empty(),
                ids.of("clear"),
                "Clear NPCs",
                Style::Secondary,
            ),
        ]);
        rows.push(vec![
            button(ids.of("roll"), "Roll", Style::Success),
            ids.leave(),
        ]);
        show(&card, rows)
    }

    pub async fn press(
        &mut self,
        app: &App,
        press: &Press,
        action: &str,
        ids: &Ids<'_>,
    ) -> Result<Next> {
        match action {
            "cancel" => return Ok(CANCEL),
            "npcs" => self.picked = press.values.iter().filter_map(|v| v.parse().ok()).collect(),
            "clear" => self.one_offs.clear(),
            "add" if press.form => {
                let pool = typed_pool(press.field("pool"), "The NPC")?;
                let name = Some(press.field("name"))
                    .filter(|n| !n.is_empty())
                    .unwrap_or("NPC");
                self.one_offs.push((name.into(), pool));
            }
            "add" => {
                let fields = [
                    Field::new("name", "Name", 60),
                    Field::new("pool", "Initiative pool", 2),
                ];
                app.discord
                    .ask(press, form(ids.of("add"), "One-off NPC", "", &fields))
                    .await?;
                return Ok(Next::Stay);
            }
            "roll" => return self.roll(app, press).await,
            _ => {}
        }
        Ok(Next::Show)
    }

    async fn roll(&self, app: &App, press: &Press) -> Result<Next> {
        if self.cast.is_empty() && self.picked_npcs().next().is_none() && self.one_offs.is_empty() {
            return sorry("Nobody to roll for. Add NPCs, or start a session with a cast.");
        }
        let place = app.place(press).await?;
        let (mut results, mut drawn) = (Vec::new(), Vec::new());
        let mut add = |ticks, pool, name: &str, detail, dice, target| {
            results.push((ticks, pool, name.to_string(), detail));
            drawn.push(Entrant {
                name: name.into(),
                dice,
                target,
            });
        };
        for sheet in self.cast.iter().chain(self.picked_npcs()) {
            let rolled = roll_initiative(app, sheet);
            add(
                rolled.ticks,
                rolled.pool,
                sheet.roll_name(),
                rolled.detail,
                rolled.dice,
                sheet.target(),
            );
        }
        for (name, pool) in &self.one_offs {
            let dice = app.roll_dice(|faces| roll_pool(*pool, 10, faces));
            add(
                count_successes(&dice, 8),
                *pool,
                name,
                format_chains(&dice),
                dice,
                8,
            );
        }
        results.sort_by_key(|(ticks, pool, ..)| Reverse((*ticks, *pool))); // ties go to the bigger pool (p. 101)
        let mut text = "## Initiative".to_string();
        for (ticks, _, name, _) in &results {
            text += &format!("\n**{ticks}** · {name}");
        }
        text += "\n-# Ties go to the bigger pool.";

        app.discord
            .update(
                press,
                Message::new().replace_all().content("Rolling initiative…"),
            )
            .await?;
        let picture = app.draw(&place.game, Scene::initiative(&drawn)).await;
        if picture.is_none() {
            // The animation shows everyone's dice. Without it, list them.
            for (_, _, name, detail) in &results {
                text += &format!("\n-# {name}: {detail}");
            }
        }
        app.discord
            .send(place.channel, Message::text(text).quiet().file(picture))
            .await?;
        Ok(Next::done("Initiative rolled."))
    }
}
