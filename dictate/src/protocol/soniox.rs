//! Real-time transcription of Soniox.

use super::{Event, Protocol, Query, Request, Utterance, endpoint, header, json, string};
use crate::config::Session;
use serde_json::{Value, json};
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

pub struct Soniox {
    start: Value,
    locked: Utterance,
}

impl Soniox {
    pub fn new(session: &Session) -> Self {
        let mut start = json!({
            "model": session.model,
            "audio_format": "pcm_s16le",
            "sample_rate": 16000,
            "num_channels": 1,
            "enable_endpoint_detection": true,
        });
        let languages: Vec<_> = session.base_languages().into_iter().map(|l| if l == "fil" { "tl" } else { l }).collect();
        if !languages.is_empty() {
            start["language_hints"] = json!(languages);
            start["language_hints_strict"] = json!(session.flag("language_hints_strict") && session.knows_all_languages());
        }
        if let Some(text) = session.text("context") {
            start["context"]["text"] = json!(text);
        }
        if !session.words.is_empty() {
            start["context"]["terms"] = json!(session.words);
        }
        for key in ["max_endpoint_delay_ms", "endpoint_latency_adjustment_level"] {
            if let Some(value) = session.integer(key) {
                start[key] = json!(value);
            }
        }
        if let Some(value) = session.number("endpoint_sensitivity") {
            start["endpoint_sensitivity"] = json!(value);
        }
        Self { start, locked: Utterance::default() }
    }
}

impl Protocol for Soniox {
    fn request(&self, session: &Session, key: &str) -> Request {
        let url = endpoint(&session.base_url, "/transcribe-websocket", &Query::default());
        Request { url, header: header("authorization", "Bearer ", key) }
    }

    /// The server allows 5 hours.
    fn lifetime(&self) -> Duration {
        Duration::from_secs(4 * 60 * 60)
    }

    /// The server says nothing about the settings, but answers the ping only after it took them.
    fn open(&mut self) -> Vec<Message> {
        vec![json(self.start.take()), json(json!({ "type": "ping" }))]
    }

    fn audio(&mut self, data: &[u8]) -> Vec<Message> {
        vec![Message::binary(data.to_vec())]
    }

    fn finish(&mut self) -> Vec<Message> {
        vec![Message::text("")]
    }

    fn receive(&mut self, message: Value) -> Vec<Event> {
        if let Some(code) = message["error_code"].as_i64() {
            let text = format!("{} ({code})", string(&message, "error_message"));
            let temporary = matches!(code, 408 | 429 | 500..);
            return vec![if temporary { Event::Lost(text) } else { Event::Refused(text) }];
        }
        if message["type"] == "pong" {
            return vec![Event::Ready];
        }
        let mut events = Vec::new();
        let mut open = String::new();
        for token in message["tokens"].as_array().into_iter().flatten() {
            let text = string(token, "text");
            match text {
                "<end>" | "<fin>" => events.extend(self.locked.take()),
                // Tokens carry their own spaces.
                _ if token["is_final"] == true => self.locked.0.push_str(text),
                _ => open.push_str(text),
            }
        }
        if message["finished"] == true {
            events.extend(self.locked.take());
            events.push(Event::Done);
        } else if !(self.locked.0.is_empty() && open.is_empty()) {
            events.push(Event::Interim(format!("{}{open}", self.locked.0)));
        }
        events
    }
}
