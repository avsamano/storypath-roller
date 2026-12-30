//! The server the bot talks to instead of Discord.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::convert::Infallible;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use tokio::net::TcpListener;

use crate::{ANA, GAME, channel, guild, layout_problems, member};

const APP: &str = "900";

/// A message as it looks now.
#[derive(Clone, Debug, Default)]
pub struct Post {
    pub id: i64,
    pub channel: i64,
    /// Who can see it, when it's private.
    pub owner: Option<i64>,
    pub content: String,
    pub cards: Vec<Value>,
    pub rows: Vec<Vec<Value>>,
    /// The attached file's name and contents.
    pub file: Option<(String, Vec<u8>)>,
    /// How many times it's been posted or changed.
    pub changes: usize,
    /// When it last changed, compared with the others.
    pub changed: usize,
    pub pinned: bool,
    /// What the bot let Discord notify people about.
    pub notifies: Vec<String>,
}

impl Post {
    /// All the words on it.
    pub fn text(&self) -> String {
        let mut out = vec![self.content.clone()];
        for card in &self.cards {
            for part in [
                &card["title"],
                &card["description"],
                &card["footer"]["text"],
            ] {
                out.extend(part.as_str().map(String::from));
            }
            for field in card["fields"].as_array().into_iter().flatten() {
                out.extend(["name", "value"].map(|k| field[k].as_str().unwrap().to_string()));
            }
        }
        out.retain(|text| !text.is_empty());
        out.join("\n")
    }

    /// The words on its buttons.
    pub fn labels(&self) -> Vec<&str> {
        self.rows
            .iter()
            .flatten()
            .filter_map(|part| part["label"].as_str())
            .collect()
    }

    /// A button, by the start of what it says. A check mark in front doesn't matter.
    pub fn button(&self, label: &str) -> &Value {
        let says = |part: &&Value| {
            part["label"]
                .as_str()
                .is_some_and(|l| l.trim_start_matches("✓ ").starts_with(label))
        };
        let found = self.rows.iter().flatten().find(says);
        found.unwrap_or_else(|| {
            panic!(
                "no {label} button in {:?} on:\n{}",
                self.labels(),
                self.text()
            )
        })
    }

    pub fn menu(&self, placeholder: &str) -> &Value {
        let found = self
            .rows
            .iter()
            .flatten()
            .find(|part| part["placeholder"] == placeholder);
        found.unwrap_or_else(|| panic!("no {placeholder} menu on:\n{}", self.text()))
    }

    /// The choices in a menu.
    pub fn choices(&self, placeholder: &str) -> Vec<String> {
        let options = self.menu(placeholder)["options"].as_array().unwrap();
        options
            .iter()
            .map(|o| o["label"].as_str().unwrap().to_string())
            .collect()
    }

    /// Change the parts that were sent. One that's null or empty is cleared.
    fn apply(&mut self, body: &Value, file: Option<(String, Vec<u8>)>) {
        let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
        if let Some(text) = body.get("content") {
            self.content = text.as_str().unwrap_or_default().into();
        }
        if let Some(cards) = body.get("embeds") {
            self.cards = list(cards);
        }
        if let Some(rows) = body.get("components") {
            self.rows = list(rows)
                .iter()
                .map(|row| list(&row["components"]))
                .collect();
        }
        if body.get("attachments").is_some() {
            self.file = file;
        }
        self.changes += 1;
        static CLOCK: AtomicUsize = AtomicUsize::new(1);
        self.changed = CLOCK.fetch_add(1, Ordering::Relaxed);
    }
}

/// Someone's click, until the bot is done with it.
struct Click {
    user: i64,
    channel: i64,
    /// The message it was on, or the private answer to it.
    message: Option<i64>,
    answered: bool,
}

#[derive(Default)]
struct State {
    posts: BTreeMap<i64, Post>,
    clicks: HashMap<String, Click>,
    /// The form each person has open, with the message and channel it came from.
    forms: HashMap<i64, (Value, Option<i64>, i64)>,
    files: Vec<Vec<u8>>,
    commands: Vec<String>,
    archived: Vec<i64>,
    checked: HashMap<i64, usize>,
    /// Channels the bot can't post in.
    closed: HashSet<i64>,
    next: i64,
}

#[derive(Clone)]
pub struct Server {
    pub address: String,
    state: Arc<Mutex<State>>,
}

impl Server {
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let server = Self {
            address,
            state: Arc::default(),
        };
        let handler = server.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let handler = handler.clone();
                let service =
                    hyper::service::service_fn(move |request| handler.clone().handle(request));
                let connection = hyper::server::conn::http1::Builder::new();
                tokio::spawn(connection.serve_connection(TokioIo::new(stream), service));
            }
        });
        server
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    // For tests

    pub fn post(&self, id: i64) -> Post {
        self.state().posts[&id].clone()
    }

    pub fn posts(&self) -> Vec<Post> {
        self.state().posts.values().cloned().collect()
    }

    /// The last few messages someone could press something on, most recently changed last.
    pub fn in_reach(&self, user: i64, most: usize) -> Vec<Post> {
        let state = self.state();
        let open = |p: &&Post| !p.rows.is_empty() && p.owner.is_none_or(|o| o == user);
        let mut posts: Vec<&Post> = state.posts.values().filter(open).collect();
        posts.sort_by_key(|p| p.changed);
        posts[posts.len().saturating_sub(most)..]
            .iter()
            .map(|p| (*p).clone())
            .collect()
    }

    pub fn last(&self, matches: impl Fn(&Post) -> bool) -> Option<Post> {
        self.state()
            .posts
            .values()
            .rev()
            .find(|p| matches(p))
            .cloned()
    }

    /// The message only one person sees that changed most recently.
    pub fn private(&self, user: i64, matches: impl Fn(&Post) -> bool) -> Option<Post> {
        let state = self.state();
        let theirs = state
            .posts
            .values()
            .filter(|p| p.owner == Some(user) && matches(p));
        theirs.max_by_key(|p| p.changed).cloned()
    }

    /// The form someone has open.
    pub fn form(&self, user: i64) -> Option<Value> {
        self.state().forms.get(&user).map(|(form, ..)| form.clone())
    }

    pub fn commands(&self) -> Vec<String> {
        self.state().commands.clone()
    }

    pub fn archived(&self) -> Vec<i64> {
        self.state().archived.clone()
    }

    /// Take a message away, the way someone deleting it would.
    pub fn delete(&self, id: i64) {
        self.state().posts.remove(&id);
    }

    /// Stop the bot from posting in a channel.
    pub fn close_channel(&self, id: i64) {
        self.state().closed.insert(id);
    }

    // For World

    pub(crate) fn take_form(&self, user: i64) -> Option<(Value, Option<i64>, i64)> {
        self.state().forms.remove(&user)
    }

    /// A form covers the screen, so clicking anything else means it was closed.
    pub(crate) fn close_form(&self, user: i64) {
        self.state().forms.remove(&user);
    }

    pub(crate) fn keep_file(&self, file: &[u8]) -> String {
        let mut state = self.state();
        state.files.push(file.to_vec());
        format!("http://{}/files/{}", self.address, state.files.len() - 1)
    }

    pub(crate) fn interaction(
        &self,
        user: i64,
        from: i64,
        kind: u8,
        data: Value,
        message: Option<i64>,
    ) -> Value {
        let mut state = self.state();
        state.next += 1;
        let (id, token) = (state.next.to_string(), format!("token{}", state.next));
        state.clicks.insert(
            token.clone(),
            Click {
                user,
                channel: from,
                message,
                answered: false,
            },
        );
        let content = message
            .and_then(|m| state.posts.get(&m))
            .map_or("", |p| &p.content);
        json!({"id": id, "type": kind, "token": token, "guild_id": crate::SERVER.to_string(), "channel": channel(from),
            "channel_id": from.to_string(), "member": member(user), "data": data, "message": {"content": content}})
    }

    pub(crate) fn answered(&self, event: &Value) -> bool {
        self.state().clicks[event["token"].as_str().unwrap()].answered
    }

    /// Check every message that changed since the last time.
    pub(crate) fn check_layouts(&self) {
        let mut state = self.state();
        let State { posts, checked, .. } = &mut *state;
        for post in posts
            .values()
            .filter(|p| checked.get(&p.id) != Some(&p.changes))
        {
            let problems = layout_problems(post);
            assert!(
                problems.is_empty(),
                "{problems:?} on:\n{}\n{:?}",
                post.text(),
                post.rows
            );
        }
        *checked = posts.values().map(|p| (p.id, p.changes)).collect();
    }

    // What the bot sees

    async fn handle(self, request: Request<Incoming>) -> Result<Response<Full<Bytes>>, Infallible> {
        let method = request.method().to_string();
        let path = request
            .uri()
            .path()
            .trim_start_matches("/api/v10")
            .to_string();
        let boundary = request
            .headers()
            .get("content-type")
            .and_then(|t| t.to_str().ok());
        let boundary = boundary
            .and_then(|t| t.split_once("boundary="))
            .map(|(_, b)| b.trim_matches('"').to_string());
        let body = request
            .into_body()
            .collect()
            .await
            .map(|b| b.to_bytes())
            .unwrap_or_default();
        let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
        if let ["files", n] = parts[..] {
            let file = self.state().files[n.parse::<usize>().unwrap()].clone();
            return Ok(Response::new(Full::new(file.into())));
        }
        let (body, file) = match boundary {
            Some(boundary) => read_parts(&body, &boundary),
            None => (serde_json::from_slice(&body).unwrap_or_default(), None),
        };
        let mut response = Response::new(Full::default());
        match self.route(&method, &parts, &body, file) {
            Ok(Value::Null) => *response.status_mut() = StatusCode::NO_CONTENT,
            Ok(reply) => *response.body_mut() = Full::new(reply.to_string().into()),
            Err(status) => {
                *response.status_mut() = status;
                *response.body_mut() =
                    Full::new(json!({"code": 0, "message": "refused"}).to_string().into());
            }
        }
        response
            .headers_mut()
            .insert("content-type", "application/json".parse().unwrap());
        Ok(response)
    }

    fn route(
        &self,
        method: &str,
        path: &[&str],
        body: &Value,
        file: Option<(String, Vec<u8>)>,
    ) -> Result<Value, StatusCode> {
        let mut state = self.state();
        let id = |text: &str| text.parse::<i64>().unwrap();
        match (method, path) {
            ("GET", ["applications", "@me"]) => Ok(json!({"id": APP})),
            ("PUT", ["applications", APP, "commands"]) => {
                let names = body
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|c| c["name"].as_str().unwrap().into());
                state.commands = names.collect();
                Ok(json!([]))
            }
            ("GET", ["channels", c]) => Ok(channel(id(c))),
            ("PATCH", ["channels", c]) => {
                assert_eq!(body, &json!({"archived": true}));
                state.archived.push(id(c));
                Ok(channel(id(c)))
            }
            ("POST", ["channels", c, "messages"]) => {
                if state.closed.contains(&id(c)) {
                    return Err(StatusCode::FORBIDDEN);
                }
                let sent = state.add(id(c), None, body, file);
                Ok(json!({"id": sent.to_string()}))
            }
            ("PATCH", ["channels", _, "messages", m]) => {
                state
                    .posts
                    .get_mut(&id(m))
                    .ok_or(StatusCode::NOT_FOUND)?
                    .apply(body, file);
                Ok(json!({}))
            }
            ("PUT", ["channels", _, "pins", m] | ["channels", _, "messages", "pins", m]) => {
                state
                    .posts
                    .get_mut(&id(m))
                    .ok_or(StatusCode::NOT_FOUND)?
                    .pinned = true;
                Ok(Value::Null)
            }
            ("POST", ["interactions", _, token, "callback"]) => {
                state.answer(token, body, file);
                Ok(Value::Null)
            }
            ("PATCH", ["webhooks", APP, token, "messages", "@original"]) => {
                let message = state.clicks[*token].message.expect("something to change");
                state
                    .posts
                    .get_mut(&message)
                    .ok_or(StatusCode::NOT_FOUND)?
                    .apply(body, file);
                Ok(json!({}))
            }
            ("POST", ["webhooks", APP, token]) => {
                assert_eq!(body["flags"], 64, "this should be private");
                let (user, from) = (state.clicks[*token].user, state.clicks[*token].channel);
                state.add(from, Some(user), body, file);
                Ok(json!({}))
            }
            _ => panic!("the bot asked for something new: {method} {path:?}"),
        }
    }
}

impl State {
    fn add(
        &mut self,
        channel: i64,
        owner: Option<i64>,
        body: &Value,
        file: Option<(String, Vec<u8>)>,
    ) -> i64 {
        self.next += 1;
        let parse = body["allowed_mentions"]["parse"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let notifies = parse
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        let mut post = Post {
            id: self.next,
            channel,
            owner,
            notifies,
            ..Post::default()
        };
        post.apply(body, file);
        self.posts.insert(self.next, post);
        self.next
    }

    fn answer(&mut self, token: &str, body: &Value, file: Option<(String, Vec<u8>)>) {
        let click = self.clicks.get_mut(token).unwrap();
        assert!(
            !std::mem::replace(&mut click.answered, true),
            "a click was answered twice"
        );
        let (user, channel, message, data) =
            (click.user, click.channel, click.message, &body["data"]);
        match body["type"].as_u64().unwrap() {
            4 => {
                assert_eq!(data["flags"], 64, "direct answers should be private");
                let sent = self.add(channel, Some(user), data, file);
                self.clicks.get_mut(token).unwrap().message = Some(sent);
            }
            6 => {}
            7 => self
                .posts
                .get_mut(&message.unwrap())
                .unwrap()
                .apply(data, file),
            9 => {
                check_form(data);
                self.forms.insert(user, (data.clone(), message, channel));
            }
            other => panic!("answered with {other}"),
        }
    }
}

/// The limits Discord sets on forms.
fn check_form(form: &Value) {
    let length = |v: &Value| v.as_str().map_or(0, |t| t.chars().count());
    let parts = form["components"].as_array().unwrap();
    assert!(
        (1..=45).contains(&length(&form["title"])) && (1..=5).contains(&parts.len()),
        "{form}"
    );
    for part in parts.iter().filter(|p| p["type"] == 18) {
        let input = &part["component"];
        assert!((1..=45).contains(&length(&part["label"])), "{part}");
        assert!(length(&part["description"]) <= 100, "{part}");
        assert!(length(&input["placeholder"]) <= 100, "{part}");
        assert!(
            length(&input["value"]) <= input["max_length"].as_u64().unwrap_or(4000) as usize,
            "{part}"
        );
    }
}

/// Read a message sent with a file.
fn read_parts(body: &[u8], boundary: &str) -> (Value, Option<(String, Vec<u8>)>) {
    let find = |text: &[u8], what: &[u8]| text.windows(what.len()).position(|w| w == what);
    let mark = format!("--{boundary}");
    let (mut message, mut file) = (Value::Null, None);
    let mut rest = body;
    while let Some(start) = find(rest, mark.as_bytes()) {
        rest = &rest[start + mark.len()..];
        let Some(end) = find(rest, mark.as_bytes()) else {
            break;
        };
        let part = &rest[..end];
        let split = find(part, b"\r\n\r\n").expect("a part's headers");
        let headers = String::from_utf8_lossy(&part[..split]);
        let data = part[split + 4..].strip_suffix(b"\r\n").unwrap();
        if headers.contains("payload_json") {
            message = serde_json::from_slice(data).unwrap();
        } else {
            let name = headers
                .split("filename=\"")
                .nth(1)
                .and_then(|n| n.split('"').next())
                .unwrap();
            file = Some((name.to_string(), data.to_vec()));
        }
        rest = &rest[end..];
    }
    // The bot has to name the file it's attaching.
    let named = file.as_ref().map(|(name, _)| name.as_str());
    let data = if message["data"].is_object() {
        &message["data"]
    } else {
        &message
    };
    assert_eq!(data["attachments"][0]["filename"].as_str(), named);
    (message, file)
}

/// Accept one gateway connection: log the bot in, send one /help from Ana, and wait. Returns the address to connect to.
pub async fn gateway(server: &Server) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("ws://{}", listener.local_addr().unwrap());
    let help = server.interaction(
        ANA,
        GAME,
        2,
        json!({"id": "1", "name": "help", "type": 1}),
        None,
    );
    let ready = json!({"v": 10, "user": {"id": APP, "username": "bot"}, "guilds": [{"id": "1"}], "session_id": "x",
        "resume_gateway_url": address, "application": {"id": APP, "flags": 0}});
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let (_, mut socket) = tokio_websockets::ServerBuilder::new()
            .accept(stream)
            .await
            .unwrap();
        let text = |v: Value| tokio_websockets::Message::text(v.to_string());
        let hello = json!({"op": 10, "s": null, "t": null, "d": {"heartbeat_interval": 40_000}});
        socket.send(text(hello)).await.unwrap();
        while let Some(Ok(packet)) = socket.next().await {
            let Some(packet) = packet.as_text() else {
                continue;
            };
            let packet: Value = serde_json::from_str(packet).unwrap();
            if packet["op"] == 2 {
                let events = [
                    ("READY", &ready),
                    ("GUILD_CREATE", &guild()),
                    ("INTERACTION_CREATE", &help),
                ];
                for (n, (name, data)) in events.into_iter().enumerate() {
                    let event = json!({"op": 0, "s": n + 1, "t": name, "d": data});
                    socket.send(text(event)).await.unwrap();
                }
            }
        }
    });
    address
}
