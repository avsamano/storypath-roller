//! Private panels: a message only one person sees, whose buttons and menus change what it shows.
//!
//! A panel lives in memory for 14 minutes after its last click. Discord stops letting the bot edit a private message
//! after 15, so panels close a little sooner and say so.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::character_panel::CharacterPanel;
use crate::discord::{Press, Result};
use crate::game::App;
use crate::initiative::InitiativePanel;
use crate::message::{Embed, Message, Style, button};
use crate::request_panel::RequestPanel;
use crate::roll_panel::{BonusPanel, RollPanel, SgPicker, WhoPicker};
use crate::sg_panel::SgPanel;
use crate::spend_panel::SpendPanel;

const TIMEOUT: Duration = Duration::from_secs(14 * 60);
const EXPIRED: &str =
    "This panel closed after 14 minutes without a click. Run the command again for a fresh one.";
const GONE: &str = "This panel has closed. Run the command again for a fresh one.";

/// What a panel is showing.
pub enum Screen {
    Roll(Box<RollPanel>),
    SgPicker(SgPicker),
    Who(WhoPicker),
    Bonus(BonusPanel),
    Character(Box<CharacterPanel>),
    Sg(Box<SgPanel>),
    Request(Box<RequestPanel>),
    Initiative(Box<InitiativePanel>),
    Spend(Box<SpendPanel>),
}

/// What happens after a click on a panel.
pub enum Next {
    /// Show the same screen again, with what changed.
    Show,
    /// Leave the message alone. The click was already answered.
    Stay,
    /// Switch to another screen. Its Back button goes where this one's did.
    Open(Screen),
    /// Switch to another screen whose Back button comes back here.
    Push(Screen),
    /// Go back with a note about what happened. With nothing to go back to, close and say `text`.
    Leave {
        note: Option<String>,
        text: &'static str,
    },
    /// The panel is finished, and its message was already changed.
    Close,
}

/// What a Back or Cancel button does.
pub const CANCEL: Next = Next::Leave {
    note: None,
    text: "Cancelled.",
};

impl Next {
    /// Finish with the same words either way.
    pub fn done(text: &'static str) -> Self {
        Next::Leave {
            note: Some(text.into()),
            text,
        }
    }
}

/// Makes the ID for each button on a panel.
pub struct Ids<'a> {
    key: &'a str,
    /// There's a screen to go back to.
    back: bool,
}

impl Ids<'_> {
    pub fn of(&self, action: &str) -> String {
        format!("p:{}:{action}", self.key)
    }

    /// A plain button.
    pub fn button(&self, action: &str, label: impl Into<String>) -> Value {
        button(self.of(action), label, Style::Secondary)
    }

    /// Back when this screen came from another one, or Cancel when it's the first.
    pub fn leave(&self) -> Value {
        if self.back {
            button(self.of("cancel"), "◂ Back", Style::Primary)
        } else {
            button(self.of("cancel"), "Cancel", Style::Danger)
        }
    }
}

/// A screen's message: a card and its buttons.
pub fn show(card: &Embed, rows: Vec<Vec<Value>>) -> Message {
    Message::new().replace_all().embed(card).rows(rows)
}

impl Screen {
    fn render(&mut self, ids: &Ids<'_>) -> Message {
        match self {
            Screen::Roll(s) => s.render(ids),
            Screen::SgPicker(s) => s.render(ids),
            Screen::Who(s) => s.render(ids),
            Screen::Bonus(s) => s.render(ids),
            Screen::Character(s) => s.render(ids),
            Screen::Sg(s) => s.render(ids),
            Screen::Request(s) => s.render(ids),
            Screen::Initiative(s) => s.render(ids),
            Screen::Spend(s) => s.render(ids),
        }
    }

    async fn press(
        &mut self,
        app: &App,
        press: &Press,
        action: &str,
        ids: &Ids<'_>,
    ) -> Result<Next> {
        match self {
            Screen::Roll(s) => s.press(app, press, action, ids).await,
            Screen::SgPicker(s) => s.press(app, press, action, ids).await,
            Screen::Who(s) => s.press(app, press, action).await,
            Screen::Bonus(s) => s.press(app, press, action, ids).await,
            Screen::Character(s) => s.press(app, press, action, ids).await,
            Screen::Sg(s) => s.press(app, press, action, ids).await,
            Screen::Request(s) => s.press(app, press, action, ids).await,
            Screen::Initiative(s) => s.press(app, press, action, ids).await,
            Screen::Spend(s) => s.press(app, press, action, ids).await,
        }
    }

    /// Someone came back to this screen.
    async fn returned(&mut self, app: &App, press: &Press, note: Option<String>) -> Result<()> {
        match self {
            Screen::Character(s) => s.returned(app, press, note).await,
            Screen::Sg(s) => s.returned(app, press, note).await,
            _ => Ok(()),
        }
    }
}

struct Panel {
    owner: i64,
    /// From the latest click. It's what lets the bot change the message later.
    token: String,
    clicked: Instant,
    /// None once the panel has closed.
    screen: Option<Screen>,
    /// The screens that Back goes to, most recent last.
    back: Vec<Screen>,
}

#[derive(Default)]
pub struct Panels(Mutex<HashMap<String, Arc<tokio::sync::Mutex<Panel>>>>);

impl Panels {
    fn all(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<tokio::sync::Mutex<Panel>>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Take out panels nobody has clicked for a while. Returns the token to change each one's message with.
    fn expired(&self, now: Instant) -> Vec<String> {
        let mut tokens = Vec::new();
        self.all().retain(|_, panel| {
            // One that's locked is in use.
            let Ok(mut panel) = panel.try_lock() else {
                return true;
            };
            if now.duration_since(panel.clicked) < TIMEOUT {
                return true;
            }
            panel.screen = None;
            tokens.push(std::mem::take(&mut panel.token));
            false
        });
        tokens
    }
}

/// A new panel's ID. It can't match one from before a restart.
fn new_key() -> String {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).expect("the system's random source isn't available");
    format!("{:016x}", u64::from_le_bytes(bytes))
}

impl App {
    /// Answer a command or button with a new panel.
    pub async fn open_panel(&self, press: &Press, mut screen: Screen) -> Result<()> {
        let key = new_key();
        let message = screen.render(&Ids {
            key: &key,
            back: false,
        });
        let panel = Panel {
            owner: press.user,
            token: press.token.clone(),
            clicked: Instant::now(),
            screen: Some(screen),
            back: Vec::new(),
        };
        self.panels
            .all()
            .insert(key.clone(), Arc::new(tokio::sync::Mutex::new(panel)));
        let sent = self.discord.reply(press, message).await;
        if sent.is_err() {
            self.panels.all().remove(&key);
        }
        sent
    }

    /// A click on a panel, or a form it opened. `id` is what follows `p:`.
    pub async fn press_panel(&self, press: &Press, id: &str) -> Result<()> {
        let (key, action) = id.split_once(':').unwrap_or((id, ""));
        let found = self.panels.all().get(key).cloned();
        let Some(panel) = found else {
            // It expired, or the bot restarted since.
            return self
                .discord
                .update(press, Message::new().replace_all().content(GONE))
                .await;
        };
        let mut panel = panel.lock().await;
        if panel.owner != press.user {
            let text = "This panel belongs to someone else. Run the command to open your own.";
            return self.discord.say(press, text).await;
        }
        let Some(mut screen) = panel.screen.take() else {
            // A second quick click on a button that closed the panel.
            return self.discord.ignore(press).await;
        };
        panel.token.clone_from(&press.token);
        panel.clicked = Instant::now();
        let ids = Ids {
            key,
            back: !panel.back.is_empty(),
        };
        let next = screen.press(self, press, action, &ids).await;
        let mut show = false;
        match next {
            Ok(Next::Close) => {
                self.panels.all().remove(key);
                return Ok(());
            }
            Ok(Next::Open(other)) => (screen, show) = (other, true),
            Ok(Next::Push(other)) => {
                panel.back.push(std::mem::replace(&mut screen, other));
                show = true;
            }
            Ok(Next::Leave { note, text }) => {
                let Some(before) = panel.back.pop() else {
                    self.panels.all().remove(key);
                    let message = Message::new().replace_all().content(text);
                    return self.change_panel(press, message).await;
                };
                screen = before;
                if let Err(e) = screen.returned(self, press, note).await {
                    panel.screen = Some(screen);
                    return Err(e);
                }
                show = true;
            }
            Ok(Next::Show) => show = true,
            Ok(Next::Stay) => {}
            Err(e) => {
                panel.screen = Some(screen);
                return Err(e);
            }
        }
        let ids = Ids {
            key,
            back: !panel.back.is_empty(),
        };
        let message = show.then(|| screen.render(&ids));
        panel.screen = Some(screen);
        match message {
            Some(message) => self.change_panel(press, message).await,
            None => Ok(()),
        }
    }

    /// Change the panel's message, whether or not this click has been answered yet.
    async fn change_panel(&self, press: &Press, message: Message) -> Result<()> {
        if press.answered() {
            self.discord.change(&press.token, message).await
        } else {
            self.discord.update(press, message).await
        }
    }

    /// Close panels nobody has clicked for a while, and say so on each.
    pub async fn close_old_panels(&self) {
        for token in self.panels.expired(Instant::now()) {
            // The person may have dismissed the message, so a failure here means nothing.
            let _ = self
                .discord
                .change(&token, Message::new().replace_all().content(EXPIRED))
                .await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels_expire_after_the_last_click() {
        let panels = Panels::default();
        let screen = || Some(Screen::SgPicker(SgPicker::default()));
        let now = Instant::now();
        for (key, clicked) in [
            ("old", now),
            ("new", now + Duration::from_secs(60)),
            ("busy", now),
        ] {
            let panel = Panel {
                owner: 1,
                token: key.into(),
                clicked,
                screen: screen(),
                back: Vec::new(),
            };
            panels
                .all()
                .insert(key.into(), Arc::new(tokio::sync::Mutex::new(panel)));
        }
        let busy = panels.all()["busy"].clone();
        let _held = busy.try_lock().unwrap();
        assert!(
            panels
                .expired(now + TIMEOUT - Duration::from_secs(1))
                .is_empty()
        );
        assert_eq!(panels.expired(now + TIMEOUT), ["old"]);
        assert_eq!(panels.all().len(), 2);
    }
}
