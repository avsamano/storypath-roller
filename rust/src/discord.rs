//! Talking to Discord: sending requests, and reading what it sends back.
//!
//! twilight handles the connection and the rate limits. Messages are built and read as JSON, so a new kind of field
//! from Discord never stops the bot from reading the rest.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use http_body_util::{BodyExt, Empty, Limited};
use hyper::body::Bytes;
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use serde_json::{Value, json};
use twilight_http::Client;
use twilight_http::error::ErrorType;
use twilight_http::request::{Form, Request};
use twilight_http::response::marker::EmptyBody;
use twilight_http::routing::Route;

use crate::message::Message;
use crate::permissions::Grant;

#[derive(Debug)]
pub enum Error {
    /// Something the person can fix. The message is shown to them privately.
    User(String),
    /// Discord refused a request or couldn't be reached.
    Discord(String),
    Database(crate::db::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::User(text) => f.write_str(text),
            Error::Discord(text) => write!(f, "Discord request failed: {text}"),
            Error::Database(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<crate::db::Error> for Error {
    fn from(error: crate::db::Error) -> Self {
        Error::Database(error)
    }
}

impl From<crate::sheet::SheetError> for Error {
    fn from(error: crate::sheet::SheetError) -> Self {
        Error::User(error.0.join(" "))
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Stop with a message for the person who clicked.
pub fn sorry<T>(text: impl Into<String>) -> Result<T> {
    Err(Error::User(text.into()))
}

/// Discord sends IDs as text.
pub fn id(value: &Value) -> Option<i64> {
    value.as_str()?.parse().ok()
}

/// A campaign channel, with the settings that decide who its SG is.
#[derive(Clone, Debug)]
pub struct Channel {
    pub id: i64,
    pub guild: i64,
    pub grants: Vec<Grant>,
}

fn is_thread(channel: &Value) -> bool {
    matches!(channel["type"].as_u64(), Some(10..=12))
}

/// A file someone gave the bot.
#[derive(Clone, Debug, Default)]
pub struct Upload {
    pub url: String,
    pub size: u64,
}

/// The parts of a click, a command, or a submitted form that the bot uses.
#[derive(Debug, Default)]
pub struct Press {
    pub id: i64,
    pub token: String,
    pub user: i64,
    /// The person's name in this server.
    pub name: String,
    pub roles: Vec<i64>,
    pub guild: Option<i64>,
    pub channel: i64,
    /// Set when it came from a thread: the channel the thread is in.
    pub parent: Option<i64>,
    /// The slash command, when it was one.
    pub command: String,
    /// The button, menu, or form.
    pub action: String,
    pub form: bool,
    /// What was picked in a menu.
    pub values: Vec<String>,
    /// What was typed in a form.
    pub fields: HashMap<String, String>,
    /// The text of the message the button is on.
    pub message: String,
    /// What was dropped in a form.
    pub upload: Option<Upload>,
    answered: AtomicBool,
}

impl Press {
    pub fn read(data: &Value) -> Option<Self> {
        let kind = data["type"].as_u64()?;
        let member = &data["member"];
        let user = if member.is_object() {
            &member["user"]
        } else {
            &data["user"]
        };
        let channel = &data["channel"];
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let name = [&member["nick"], &user["global_name"], &user["username"]];
        let mut press = Self {
            id: id(&data["id"])?,
            token: text(&data["token"]),
            user: id(&user["id"])?,
            name: name
                .iter()
                .find_map(|v| v.as_str())
                .unwrap_or("Someone")
                .into(),
            roles: member["roles"]
                .as_array()
                .map_or(Vec::new(), |r| r.iter().filter_map(id).collect()),
            guild: id(&data["guild_id"]),
            channel: id(&channel["id"]).or_else(|| id(&data["channel_id"]))?,
            parent: is_thread(channel)
                .then(|| id(&channel["parent_id"]))
                .flatten(),
            form: kind == 5,
            message: text(&data["message"]["content"]),
            ..Self::default()
        };
        let sent = &data["data"];
        match kind {
            2 => press.command = text(&sent["name"]),
            3 | 5 => {
                press.action = text(&sent["custom_id"]);
                if let Some(values) = sent["values"].as_array() {
                    press.values = values.iter().map(text).collect();
                }
                read_fields(&sent["components"], &mut press.fields);
                let files = sent["resolved"]["attachments"].as_object();
                press.upload = files.and_then(|f| f.values().next()).map(|file| Upload {
                    url: text(&file["url"]),
                    size: file["size"].as_u64().unwrap_or(0),
                });
            }
            _ => return None,
        }
        Some(press)
    }

    pub fn value(&self) -> &str {
        self.values.first().map_or("", String::as_str)
    }

    /// What was typed in one box of a form.
    pub fn field(&self, id: &str) -> &str {
        self.fields.get(id).map_or("", |text| text.trim())
    }

    pub fn answered(&self) -> bool {
        self.answered.load(Ordering::Relaxed)
    }
}

/// Text boxes sit inside rows or labels, so look all the way down.
fn read_fields(value: &Value, out: &mut HashMap<String, String>) {
    match value {
        Value::Array(items) => items.iter().for_each(|item| read_fields(item, out)),
        Value::Object(item) => {
            if let (Some(id), Some(text)) = (
                item.get("custom_id").and_then(Value::as_str),
                item.get("value").and_then(Value::as_str),
            ) {
                out.insert(id.into(), text.into());
            }
            for inner in ["component", "components"] {
                item.get(inner).inspect(|v| read_fields(v, out));
            }
        }
        _ => {}
    }
}

type Downloads = hyper_util::client::legacy::Client<HttpsConnector<HttpConnector>, Empty<Bytes>>;

pub struct Discord {
    http: Client,
    downloads: Downloads,
    /// The bot's own application ID, known once it logs in.
    app: OnceLock<u64>,
    channels: Mutex<HashMap<i64, Arc<Channel>>>,
}

impl Discord {
    /// `server` replaces discord.com, for tests.
    pub fn new(token: &str, server: Option<&str>) -> Self {
        // The encryption library won't start until a provider is picked. An error here only means one already was.
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let secure = HttpsConnectorBuilder::new()
            .with_provider_and_platform_verifier(rustls::crypto::aws_lc_rs::default_provider())
            .expect("the system's certificates load")
            .https_or_http()
            .enable_http1()
            .build();
        let mut http = Client::builder()
            .token(token.into())
            .timeout(Duration::from_secs(30));
        if let Some(server) = server {
            http = http.proxy(server.into(), true).ratelimiter(None);
        }
        Self {
            http: http.build(),
            downloads: hyper_util::client::legacy::Client::builder(TokioExecutor::new())
                .build(secure),
            app: OnceLock::new(),
            channels: Mutex::default(),
        }
    }

    async fn call(
        &self,
        route: Route<'_>,
        body: Option<Value>,
        message: Option<&Message>,
    ) -> Result<Value> {
        let failed = |e: &dyn std::fmt::Display| Error::Discord(e.to_string());
        let signed = !matches!(
            route,
            Route::InteractionCallback { .. }
                | Route::UpdateInteractionOriginal { .. }
                | Route::ExecuteWebhook { .. }
        );
        let mut request = Request::builder(&route).use_authorization_token(signed);
        if let Some(body) = body {
            request = match message.and_then(|m| m.file.as_ref()) {
                Some(file) => request.form(
                    Form::new()
                        .json_part(b"payload_json", body.to_string().as_bytes())
                        .file_part(b"files[0]", file.name.as_bytes(), &file.data),
                ),
                None => request.json(&body),
            };
        }
        let request = request.build().map_err(|e| failed(&e))?;
        let response = self.http.request::<EmptyBody>(request).await.map_err(|e| {
            let refused = match e.kind() {
                ErrorType::Unauthorized => true,
                ErrorType::Response { status, .. } => status.get() == 401,
                _ => false,
            };
            // The other requests use a click's own token, which only lasts 15 minutes.
            if refused && signed {
                failed(&"it didn't accept the bot token. Check DISCORD_TOKEN.")
            } else {
                failed(&e)
            }
        })?;
        let bytes = response.bytes().await.map_err(|e| failed(&e))?;
        if bytes.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&bytes).map_err(|e| failed(&e))
    }

    /// Fetch an uploaded file, up to a size.
    pub async fn download(&self, url: &str, limit: usize) -> Result<Bytes> {
        let failed = |e: &dyn std::fmt::Display| Error::Discord(e.to_string());
        let url = url.parse().map_err(|e| failed(&e))?;
        let fetch = async {
            let response = self.downloads.get(url).await.map_err(|e| failed(&e))?;
            if !response.status().is_success() {
                return Err(failed(&response.status()));
            }
            let body = Limited::new(response.into_body(), limit).collect().await;
            Ok(body.map_err(|e| failed(&e))?.to_bytes())
        };
        let slow = Duration::from_secs(10);
        tokio::time::timeout(slow, fetch)
            .await
            .map_err(|e| failed(&e))?
    }

    /// Check the token, and find out which application this is.
    pub async fn log_in(&self) -> Result<()> {
        let me = self
            .call(Route::GetCurrentUserApplicationInfo, None, None)
            .await?;
        let app = id(&me["id"]).ok_or_else(|| Error::Discord("no application ID".into()))?;
        let _ = self.app.set(app as u64);
        Ok(())
    }

    fn app(&self) -> u64 {
        self.app.get().copied().unwrap_or_default()
    }

    /// Set the slash commands, everywhere or only in a test server, where changes show at once.
    pub async fn set_commands(&self, commands: Value, guild: Option<u64>) -> Result<()> {
        let application_id = self.app();
        let route = match guild {
            Some(guild_id) => Route::SetGuildCommands {
                application_id,
                guild_id,
            },
            None => Route::SetGlobalCommands { application_id },
        };
        self.call(route, Some(commands), None).await.map(drop)
    }

    // Channels

    /// Keep track of channels as Discord reports them.
    pub fn observe(&self, kind: &str, data: &Value) {
        let mut channels = self.channels.lock().unwrap();
        match kind {
            "GUILD_CREATE" => {
                let guild = id(&data["id"]).unwrap_or_default();
                channels.retain(|_, c| c.guild != guild);
                let all = data["channels"].as_array().into_iter().flatten();
                channels.extend(
                    all.filter_map(|c| read_channel(c, Some(guild)))
                        .map(|c| (c.id, c)),
                );
            }
            "CHANNEL_CREATE" | "CHANNEL_UPDATE" => {
                channels.extend(read_channel(data, None).map(|c| (c.id, c)));
            }
            "CHANNEL_DELETE" => {
                id(&data["id"]).and_then(|id| channels.remove(&id));
            }
            // Discord also says this when a server is only down for a while.
            "GUILD_DELETE" if data["unavailable"] != true => {
                let guild = id(&data["id"]).unwrap_or_default();
                channels.retain(|_, c| c.guild != guild);
            }
            _ => {}
        }
    }

    /// A campaign channel's settings. Returns None when it's gone or the bot can't see it.
    pub async fn channel(&self, id: i64) -> Option<Arc<Channel>> {
        if let Some(known) = self.channels.lock().unwrap().get(&id) {
            return Some(known.clone());
        }
        let found = self
            .call(
                Route::GetChannel {
                    channel_id: id as u64,
                },
                None,
                None,
            )
            .await
            .ok()?;
        let channel = read_channel(&found, None)?;
        self.channels.lock().unwrap().insert(id, channel.clone());
        Some(channel)
    }

    pub async fn archive(&self, thread: i64) -> Result<()> {
        let route = Route::UpdateChannel {
            channel_id: thread as u64,
        };
        self.call(route, Some(json!({"archived": true})), None)
            .await
            .map(drop)
    }

    // Messages

    /// Post a message, and return its ID.
    pub async fn send(&self, channel: i64, message: Message) -> Result<i64> {
        let mut body = json!(message.body);
        // Names notify the person unless the message says otherwise. Roles and @everyone never do.
        if body["allowed_mentions"].is_null() {
            body["allowed_mentions"] = json!({"parse": ["users"]});
        }
        let route = Route::CreateMessage {
            channel_id: channel as u64,
        };
        let sent = self.call(route, Some(body), Some(&message)).await?;
        id(&sent["id"]).ok_or_else(|| Error::Discord("no message ID".into()))
    }

    pub async fn edit(&self, channel: i64, id: i64, message: Message) -> Result<()> {
        let route = Route::UpdateMessage {
            channel_id: channel as u64,
            message_id: id as u64,
        };
        self.call(route, Some(json!(message.body)), Some(&message))
            .await
            .map(drop)
    }

    pub async fn pin(&self, channel: i64, id: i64) -> Result<()> {
        let route = Route::PinMessage {
            channel_id: channel as u64,
            message_id: id as u64,
        };
        self.call(route, None, None).await.map(drop)
    }

    // Answers to a click

    async fn answer(
        &self,
        press: &Press,
        kind: u8,
        data: Value,
        message: Option<&Message>,
    ) -> Result<()> {
        press.answered.store(true, Ordering::Relaxed);
        let route = Route::InteractionCallback {
            interaction_id: press.id as u64,
            interaction_token: &press.token,
            with_response: false,
        };
        self.call(route, Some(json!({"type": kind, "data": data})), message)
            .await
            .map(drop)
    }

    /// Answer with a new private message.
    pub async fn reply(&self, press: &Press, message: Message) -> Result<()> {
        let message = message.private();
        self.answer(press, 4, json!(message.body), Some(&message))
            .await
    }

    /// Answer by changing the message the button is on.
    pub async fn update(&self, press: &Press, message: Message) -> Result<()> {
        self.answer(press, 7, json!(message.body), Some(&message))
            .await
    }

    /// Answer by doing nothing anyone can see.
    pub async fn ignore(&self, press: &Press) -> Result<()> {
        self.answer(press, 6, Value::Null, None).await
    }

    /// Answer with a pop-up form.
    pub async fn ask(&self, press: &Press, form: Value) -> Result<()> {
        self.answer(press, 9, form, None).await
    }

    /// Change the message again after answering. This works for 15 minutes after the click.
    pub async fn change(&self, token: &str, message: Message) -> Result<()> {
        let route = Route::UpdateInteractionOriginal {
            application_id: self.app(),
            interaction_token: token,
        };
        self.call(route, Some(json!(message.body)), Some(&message))
            .await
            .map(drop)
    }

    /// Tell the person something privately, whether or not their click was already answered.
    pub async fn say(&self, press: &Press, text: &str) -> Result<()> {
        let message = Message::text(text);
        if !press.answered() {
            return self.reply(press, message).await;
        }
        let route = Route::ExecuteWebhook {
            webhook_id: self.app(),
            token: &press.token,
            thread_id: None,
            wait: Some(true),
            with_components: None,
        };
        self.call(route, Some(json!(message.private().body)), None)
            .await
            .map(drop)
    }
}

fn read_channel(data: &Value, guild: Option<i64>) -> Option<Arc<Channel>> {
    if is_thread(data) {
        return None;
    }
    Some(Arc::new(Channel {
        id: id(&data["id"])?,
        guild: guild.or_else(|| id(&data["guild_id"]))?,
        grants: Grant::list(&data["permission_overwrites"]),
    }))
}
