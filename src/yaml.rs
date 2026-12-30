//! Reads YAML the way PyYAML does, because every sheet so far was written for it.
//!
//! PyYAML follows YAML 1.1, where `yes` is true and `010` is 8. Rust libraries follow YAML 1.2, where both are
//! something else. That matters: `secret: yes` read as text could show a secret item to other players.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex_lite::Regex;
use saphyr_parser::{Event, Parser, ScalarStyle, Span, Tag};

/// Deep nesting or reused anchors could otherwise use up the stack or memory from a tiny file.
const MAX_DEPTH: usize = 40;
const MAX_NODES: usize = 200_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i128),
    Float(f64),
    /// A date, kept as written.
    Date(String),
    Str(String),
    List(Vec<Value>),
    Map(Vec<(Value, Value)>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invalid {
    pub line: Option<usize>,
}

/// Where a value sits in the file. Lines count from 1.
#[derive(Clone, Debug, Default)]
pub struct Place {
    pub first_line: usize,
    pub last_line: usize,
    pub column: usize,
    /// Written with brackets, like `[a, b]`.
    pub flow: bool,
    /// Nothing was written, like the value of `note:`.
    pub empty: bool,
    /// A list's items, or a map's keys and values in turn.
    pub parts: Vec<Place>,
}

pub static NULL: Value = Value::Null;

impl Value {
    /// The value under a key, or null when there isn't one.
    pub fn get(&self, key: &str) -> &Value {
        match self {
            Value::Map(entries) => entries
                .iter()
                .find(|(k, _)| matches!(k, Value::Str(s) if s == key))
                .map_or(&NULL, |(_, v)| v),
            _ => &NULL,
        }
    }

    pub fn truthy(&self) -> bool {
        match self {
            Value::Null => false,
            Value::Bool(b) => *b,
            Value::Int(n) => *n != 0,
            Value::Float(n) => *n != 0.0,
            Value::Date(_) => true,
            Value::Str(s) => !s.is_empty(),
            Value::List(items) => !items.is_empty(),
            Value::Map(entries) => !entries.is_empty(),
        }
    }

    /// The value as text, or nothing when it's blank, zero, or false.
    pub fn text(&self) -> String {
        if self.truthy() {
            self.show()
        } else {
            String::new()
        }
    }

    /// The value as text, always.
    pub fn show(&self) -> String {
        match self {
            Value::Str(s) => s.clone(),
            other => other.quoted(),
        }
    }

    /// The value as error messages show it, with quotes around text.
    pub fn quoted(&self) -> String {
        match self {
            Value::Null => "None".into(),
            Value::Bool(true) => "True".into(),
            Value::Bool(false) => "False".into(),
            Value::Int(n) => n.to_string(),
            Value::Float(n) => show_float(*n),
            Value::Date(s) => s.clone(),
            Value::Str(s) => quote(s),
            Value::List(items) => {
                format!(
                    "[{}]",
                    items
                        .iter()
                        .map(Value::quoted)
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
            Value::Map(entries) => {
                let one = |(k, v): &(Value, Value)| format!("{}: {}", k.quoted(), v.quoted());
                format!(
                    "{{{}}}",
                    entries.iter().map(one).collect::<Vec<_>>().join(", ")
                )
            }
        }
    }

    pub fn to_json(&self) -> serde_json::Value {
        use serde_json::Value as Json;
        match self {
            Value::Null => Json::Null,
            Value::Bool(b) => Json::Bool(*b),
            Value::Int(n) => {
                i64::try_from(*n).map_or_else(|_| Json::String(n.to_string()), Json::from)
            }
            Value::Float(n) => Json::from(*n),
            Value::Date(s) | Value::Str(s) => Json::String(s.clone()),
            Value::List(items) => Json::Array(items.iter().map(Value::to_json).collect()),
            Value::Map(entries) => Json::Object(
                entries
                    .iter()
                    .map(|(k, v)| (k.show(), v.to_json()))
                    .collect(),
            ),
        }
    }
}

fn show_float(n: f64) -> String {
    if n.is_nan() {
        return "nan".into();
    }
    if n.is_infinite() {
        return if n > 0.0 { "inf" } else { "-inf" }.into();
    }
    let text = format!("{n:?}");
    match text.split_once('e') {
        None => text,
        Some((digits, power)) => {
            let (sign, power) = power.strip_prefix('-').map_or(('+', power), |p| ('-', p));
            format!("{digits}e{sign}{power:0>2}")
        }
    }
}

/// Text in quotes, with single quotes unless the text has one.
pub fn quote(text: &str) -> String {
    let mark = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(mark);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == mark => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out.push(mark);
    out
}

macro_rules! pattern {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).unwrap());
    };
}
// PyYAML's own patterns for what an unquoted value means.
pattern!(
    FLOAT,
    r"^(?:[-+]?[0-9][0-9_]*\.[0-9_]*(?:[eE][-+][0-9]+)?|\.[0-9][0-9_]*(?:[eE][-+][0-9]+)?|[-+]?[0-9][0-9_]*(?::[0-5]?[0-9])+\.[0-9_]*|[-+]?\.(?:inf|Inf|INF)|\.(?:nan|NaN|NAN))$"
);
pattern!(
    INT,
    r"^(?:[-+]?0b[0-1_]+|[-+]?0[0-7_]+|[-+]?(?:0|[1-9][0-9_]*)|[-+]?0x[0-9a-fA-F_]+|[-+]?[1-9][0-9_]*(?::[0-5]?[0-9])+)$"
);
pattern!(
    DATE,
    r"^(?:[0-9]{4}-[0-9]{2}-[0-9]{2}|[0-9]{4}-[0-9][0-9]?-[0-9][0-9]?(?:[Tt]|[ \t]+)[0-9][0-9]?:[0-9]{2}:[0-9]{2}(?:\.[0-9]*)?(?:[ \t]*(?:Z|[-+][0-9][0-9]?(?::[0-9][0-9])?))?)$"
);

/// What an unquoted value means. None when it looks like a number but isn't one.
fn plain(text: &str) -> Option<Value> {
    Some(match text {
        "" | "~" | "null" | "Null" | "NULL" => Value::Null,
        "yes" | "Yes" | "YES" | "true" | "True" | "TRUE" | "on" | "On" | "ON" => Value::Bool(true),
        "no" | "No" | "NO" | "false" | "False" | "FALSE" | "off" | "Off" | "OFF" => {
            Value::Bool(false)
        }
        _ if INT.is_match(text) => Value::Int(read_int(text)?),
        _ if FLOAT.is_match(text) => Value::Float(read_float(text)?),
        _ if DATE.is_match(text) => Value::Date(text.into()),
        _ => Value::Str(text.into()),
    })
}

fn sign(text: &str) -> (i128, &str) {
    match text.as_bytes().first() {
        Some(b'-') => (-1, &text[1..]),
        Some(b'+') => (1, &text[1..]),
        _ => (1, text),
    }
}

fn read_int(text: &str) -> Option<i128> {
    let clean = text.replace('_', "");
    let (sign, digits) = sign(&clean);
    let value = if digits == "0" {
        0
    } else if let Some(bits) = digits.strip_prefix("0b") {
        i128::from_str_radix(bits, 2).ok()?
    } else if let Some(hex) = digits.strip_prefix("0x") {
        i128::from_str_radix(hex, 16).ok()?
    } else if digits.starts_with('0') {
        i128::from_str_radix(digits, 8).ok()?
    } else if digits.contains(':') {
        // 1:30 is ninety in YAML 1.1.
        digits.split(':').try_fold(0i128, |all, part| {
            all.checked_mul(60)?.checked_add(part.parse().ok()?)
        })?
    } else {
        digits.parse().ok()?
    };
    Some(sign * value)
}

fn read_float(text: &str) -> Option<f64> {
    let clean = text.replace('_', "").to_lowercase();
    let (sign, digits) = sign(&clean);
    let value = match digits {
        ".inf" => f64::INFINITY,
        ".nan" => f64::NAN,
        _ if digits.contains(':') => digits.split(':').try_fold(0.0, |all, part| {
            Some(all * 60.0 + part.parse::<f64>().ok()?)
        })?,
        _ => digits.parse().ok()?,
    };
    Some(sign as f64 * value)
}

/// A read file: its value, and where each part of it sits.
pub struct Document {
    pub value: Value,
    pub place: Place,
}

pub fn read(text: &str) -> Result<Document, Invalid> {
    let odd = |c: char| {
        !matches!(c, '\t' | '\n' | '\r' | ' '..='~' | '\u{85}' | '\u{a0}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}'
            | '\u{10000}'..)
    };
    if text.contains(odd) {
        return Err(Invalid { line: None });
    }
    let mut events = Vec::new();
    for event in Parser::new_from_str(text) {
        match event {
            Ok(pair) => events.push(pair),
            Err(error) => {
                return Err(Invalid {
                    line: Some(error.marker().line()),
                });
            }
        }
    }
    let chars: Vec<char> = text.chars().collect();
    let mut reader = Reader {
        events: events.into_iter(),
        chars,
        anchors: HashMap::new(),
        nodes: 0,
    };
    let mut document = None;
    while let Some((event, span)) = reader.events.next() {
        match event {
            Event::Nothing
            | Event::StreamStart
            | Event::StreamEnd
            | Event::DocumentStart(_)
            | Event::DocumentEnd => {}
            _ if document.is_some() => {
                return Err(Invalid {
                    line: Some(span.start.line()),
                });
            }
            event => {
                let (value, place) = reader.node(event, span, 0)?;
                document = Some(Document { value, place });
            }
        }
    }
    Ok(document.unwrap_or(Document {
        value: Value::Null,
        place: Place {
            empty: true,
            ..Place::default()
        },
    }))
}

struct Reader<'a> {
    events: std::vec::IntoIter<(Event<'a>, Span)>,
    chars: Vec<char>,
    anchors: HashMap<usize, (Value, usize)>,
    nodes: usize,
}

impl Reader<'_> {
    fn next(&mut self) -> Result<(Event<'static>, Span), Invalid> {
        // Taking the text out of the event keeps the borrow of the file short.
        let (event, span) = self.events.next().ok_or(Invalid { line: None })?;
        Ok((own(event), span))
    }

    fn node(
        &mut self,
        event: Event<'_>,
        span: Span,
        depth: usize,
    ) -> Result<(Value, Place), Invalid> {
        let bad = Invalid {
            line: Some(span.start.line()),
        };
        let before = self.nodes;
        self.nodes += 1;
        if depth > MAX_DEPTH || self.nodes > MAX_NODES {
            return Err(bad);
        }
        let mut place = Place {
            first_line: span.start.line(),
            last_line: last_line(&span),
            column: span.start.col(),
            ..Place::default()
        };
        let (value, anchor) = match event {
            Event::Alias(id) => {
                let (value, size) = self.anchors.get(&id).cloned().ok_or(bad.clone())?;
                self.nodes += size;
                return if self.nodes > MAX_NODES {
                    Err(bad)
                } else {
                    Ok((value, place))
                };
            }
            Event::Scalar(text, style, anchor, tag) => {
                place.empty = text.is_empty() && style == ScalarStyle::Plain;
                (scalar(&text, style, tag.as_deref()).ok_or(bad)?, anchor)
            }
            Event::SequenceStart(anchor, tag) => {
                known(tag.as_deref(), "seq").ok_or(bad)?;
                place.flow = self.chars.get(span.start.index()) == Some(&'[');
                let mut items = Vec::new();
                loop {
                    let (event, span) = self.next()?;
                    if event == Event::SequenceEnd {
                        self.close(&mut place, &span);
                        break;
                    }
                    let (item, at) = self.node(event, span, depth + 1)?;
                    items.push(item);
                    place.parts.push(at);
                }
                (Value::List(items), anchor)
            }
            Event::MappingStart(anchor, tag) => {
                known(tag.as_deref(), "map").ok_or(bad)?;
                place.flow = self.chars.get(span.start.index()) == Some(&'{');
                let mut own: Vec<(Value, Value)> = Vec::new();
                let mut merged: Vec<(Value, Value)> = Vec::new();
                loop {
                    let (event, span) = self.next()?;
                    if event == Event::MappingEnd {
                        self.close(&mut place, &span);
                        break;
                    }
                    let line = Some(span.start.line());
                    let merge = matches!(&event, Event::Scalar(t, ScalarStyle::Plain, _, None) if t == "<<");
                    let (key, key_at) = self.node(event, span, depth + 1)?;
                    if matches!(key, Value::List(_) | Value::Map(_)) {
                        return Err(Invalid { line });
                    }
                    let (event, span) = self.next()?;
                    let (value, value_at) = self.node(event, span, depth + 1)?;
                    place.parts.extend([key_at, value_at]);
                    if merge {
                        let sources = if let Value::List(all) = value {
                            all
                        } else {
                            vec![value]
                        };
                        for source in sources {
                            let Value::Map(entries) = source else {
                                return Err(Invalid { line });
                            };
                            for (k, v) in entries {
                                if !merged.iter().any(|(have, _)| *have == k) {
                                    merged.push((k, v));
                                }
                            }
                        }
                    } else if let Some(entry) = own.iter_mut().find(|(have, _)| *have == key) {
                        entry.1 = value; // a repeated key keeps its last value
                    } else {
                        own.push((key, value));
                    }
                }
                merged.retain(|(k, _)| !own.iter().any(|(have, _)| have == k));
                merged.extend(own);
                (Value::Map(merged), anchor)
            }
            _ => return Err(bad),
        };
        if anchor > 0 {
            self.anchors
                .insert(anchor, (value.clone(), self.nodes - before));
        }
        Ok((value, place))
    }

    /// Work out where a list or map ends. A block one ends with its last written part.
    fn close(&self, place: &mut Place, end: &Span) {
        place.last_line = if place.flow {
            last_line(end)
        } else {
            place
                .parts
                .iter()
                .filter(|p| !p.empty)
                .map(|p| p.last_line)
                .fold(place.first_line, usize::max)
        };
    }
}

fn own(event: Event<'_>) -> Event<'static> {
    let tag =
        |t: Option<std::borrow::Cow<'_, Tag>>| t.map(|t| std::borrow::Cow::Owned(t.into_owned()));
    match event {
        Event::Nothing => Event::Nothing,
        Event::StreamStart => Event::StreamStart,
        Event::StreamEnd => Event::StreamEnd,
        Event::DocumentStart(b) => Event::DocumentStart(b),
        Event::DocumentEnd => Event::DocumentEnd,
        Event::Alias(id) => Event::Alias(id),
        Event::Scalar(text, style, id, t) => {
            Event::Scalar(text.into_owned().into(), style, id, tag(t))
        }
        Event::SequenceStart(id, t) => Event::SequenceStart(id, tag(t)),
        Event::SequenceEnd => Event::SequenceEnd,
        Event::MappingStart(id, t) => Event::MappingStart(id, tag(t)),
        Event::MappingEnd => Event::MappingEnd,
    }
}

fn last_line(span: &Span) -> usize {
    let (first, last) = (span.start.line(), span.end.line());
    if last > first && span.end.col() == 0 {
        last - 1
    } else {
        last.max(first)
    }
}

/// Only plain YAML's own tags are allowed, and only where they fit.
fn known(tag: Option<&Tag>, kind: &str) -> Option<()> {
    tag.is_none_or(|t| t.is_yaml_core_schema() && t.suffix == kind)
        .then_some(())
}

fn scalar(text: &str, style: ScalarStyle, tag: Option<&Tag>) -> Option<Value> {
    let Some(tag) = tag else {
        return if style == ScalarStyle::Plain {
            plain(text)
        } else {
            Some(Value::Str(text.into()))
        };
    };
    if tag.handle.is_empty() && tag.suffix == "!" || tag.handle == "!" && tag.suffix.is_empty() {
        return Some(Value::Str(text.into()));
    }
    if !tag.is_yaml_core_schema() {
        return None;
    }
    let value = plain(text)?;
    match (tag.suffix.as_str(), &value) {
        ("str", _) => Some(Value::Str(text.into())),
        ("int", Value::Int(_))
        | ("float", Value::Float(_))
        | ("bool", Value::Bool(_))
        | ("null", _) => Some(value),
        _ => None,
    }
}

/// Write one value on one line, so it reads back as the same thing.
pub fn write_scalar(value: &Value, in_brackets: bool) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Float(n) if n.is_nan() => ".nan".into(),
        Value::Float(n) if n.is_infinite() => if *n > 0.0 { ".inf" } else { "-.inf" }.into(),
        Value::Str(s) => {
            let safe = |c: char| {
                c.is_alphanumeric()
                    || matches!(
                        c,
                        ' ' | '.' | '\'' | '(' | ')' | '/' | '+' | '!' | '-' | '_' | '?'
                    )
                    || (c == ',' && !in_brackets)
            };
            let easy =
                s.starts_with(char::is_alphabetic) && !s.ends_with(' ') && s.chars().all(safe);
            if easy && plain(s).as_ref() == Some(value) {
                s.clone()
            } else {
                serde_json::to_string(s).expect("text always turns into JSON") // JSON text is also valid YAML
            }
        }
        Value::List(items) => {
            format!(
                "[{}]",
                items
                    .iter()
                    .map(|v| write_scalar(v, true))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
        Value::Map(entries) => {
            let one = |(k, v): &(Value, Value)| {
                format!("{}: {}", write_scalar(k, true), write_scalar(v, true))
            };
            format!(
                "{{{}}}",
                entries.iter().map(one).collect::<Vec<_>>().join(", ")
            )
        }
        other => other.show(),
    }
}
