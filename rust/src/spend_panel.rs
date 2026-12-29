//! Spending Momentum on something other than dice, with a vote.

use crate::db::Session;
use crate::discord::{Press, Result};
use crate::game::App;
use crate::message::{Choice, DARK_TEAL, Embed, Field, Message, Style, button_unless, form, menu};
use crate::momentum;
use crate::panel::{CANCEL, Ids, Next, Screen, show};
use crate::sheet::{Cost, Sheet};

pub struct SpendPanel {
    pool: i64,
    /// Whose Skill Tricks these are.
    name: String,
    tricks: Vec<Cost>,
    trick: Option<usize>,
    amount: i64,
    reason: String,
}

impl SpendPanel {
    pub fn screen(session: &Session, sheet: Option<&Sheet>) -> Screen {
        Screen::Spend(Box::new(Self {
            pool: session.momentum,
            name: sheet.map_or(String::new(), |s| s.roll_name().into()),
            tricks: sheet.map_or(Vec::new(), |s| {
                s.skill_tricks.iter().take(25).cloned().collect()
            }),
            trick: None,
            amount: 1,
            reason: String::new(),
        }))
    }

    fn limit(&self) -> i64 {
        momentum::max_spend(self.pool)
    }

    /// What was typed, or the Skill Trick.
    fn why(&self) -> String {
        match self.trick {
            Some(i) if self.reason.is_empty() => {
                format!("{}'s Skill Trick {}", self.name, self.tricks[i].name)
            }
            _ => self.reason.clone(),
        }
    }

    pub fn render(&self, ids: &Ids<'_>) -> Message {
        let why = self.why();
        let mut first = format!("**{} Momentum**", self.amount);
        if !why.is_empty() {
            first += &format!(": {why}");
        }
        let mut lines = vec![
            first,
            format!("The pool has {}, so one spend can be up to {}.", self.pool, self.limit()),
            "Starting the vote takes the Momentum out right away. It comes back if the table rejects it.".into(),
        ];
        if why.is_empty() {
            lines.push("Pick a Skill Trick or add a reason.".into());
        }
        let card = Embed {
            title: "Spend Momentum".into(),
            description: lines.join("\n"),
            color: DARK_TEAL,
            ..Embed::default()
        };
        let mut rows = Vec::new();
        if !self.tricks.is_empty() {
            let choice = |(i, t): (usize, &Cost)| {
                Choice::new(
                    format!("{} ({} Momentum)", t.name, t.cost),
                    i.to_string(),
                    self.trick == Some(i),
                )
            };
            let tricks: Vec<Choice> = self.tricks.iter().enumerate().map(choice).collect();
            rows.push(vec![menu(ids.of("trick"), "Skill Trick", &tricks)]);
        }
        rows.push(vec![
            button_unless(self.amount <= 1, ids.of("less"), "−", Style::Secondary),
            button_unless(
                self.amount >= self.limit(),
                ids.of("more"),
                "+",
                Style::Secondary,
            ),
            ids.button("reason", "Reason"),
        ]);
        let start = button_unless(
            why.is_empty() || self.limit() < 1,
            ids.of("start"),
            "Start vote",
            Style::Success,
        );
        rows.push(vec![start, ids.leave()]);
        show(&card, rows)
    }

    pub async fn press(
        &mut self,
        app: &App,
        press: &Press,
        action: &str,
        ids: &Ids<'_>,
    ) -> Result<Next> {
        let limit = self.limit();
        let within = |n: i64| n.min(limit).max(1);
        match action {
            "cancel" => return Ok(CANCEL),
            "trick" => {
                self.trick = press
                    .value()
                    .parse()
                    .ok()
                    .filter(|i| *i < self.tricks.len());
                if let Some(i) = self.trick {
                    self.amount = within(self.tricks[i].cost);
                }
            }
            "less" => self.amount = within(self.amount - 1),
            "more" => self.amount = within(self.amount + 1),
            "reason" if press.form => self.reason = press.field("reason").into(),
            "reason" => {
                let field = Field::new("reason", "Reason", 150)
                    .optional()
                    .value(&self.reason);
                app.discord
                    .ask(
                        press,
                        form(ids.of("reason"), "What's the Momentum for?", "", &[field]),
                    )
                    .await?;
                return Ok(Next::Stay);
            }
            "start" => {
                let place = app.place(press).await?;
                app.ask_to_spend(press, &place, self.amount, &self.why())
                    .await?;
                return Ok(Next::done("Vote started."));
            }
            _ => {}
        }
        Ok(Next::Show)
    }
}
