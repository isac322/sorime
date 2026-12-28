//! Realtime transcription of Mistral. Its text only grows. Turns end after a pause.

use super::{Event, Protocol, Query, Request, Utterance, base64, endpoint, header, json, string};
use crate::config::Session;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

pub struct Mistral {
    settings: Value,
    text: Utterance,
}

impl Mistral {
    pub fn new(session: &Session) -> Self {
        let mut turns = json!({});
        for key in ["min_silence_ms", "end_timeout_ms"] {
            if let Some(ms) = session.integer(key) {
                turns[key] = json!(ms);
            }
        }
        let mut settings = json!({
            "audio_format": { "encoding": "pcm_s16le", "sample_rate": 16000 },
            "turn_detection": turns,
        });
        let languages: Vec<_> = session.base_languages().into_iter().map(|l| if l == "fil" { "tl" } else { l }).collect();
        // The server takes up to five and cannot mix some of them on request. It detects the
        // language if none is named.
        let mixable = languages.len() <= 5 && !languages.iter().any(|l| matches!(*l, "gu" | "hi" | "mr" | "pa" | "ur"));
        match languages[..] {
            [] => {}
            [language] => settings["language"] = json!(language),
            _ if mixable => settings["languages"] = json!(languages),
            _ => {}
        }
        if !session.words.is_empty() {
            settings["context_bias"] = json!(session.words);
        }
        if let Some(delay) = session.text("target_streaming_delay_ms").and_then(|d| d.parse::<u32>().ok()) {
            settings["target_streaming_delay_ms"] = json!(delay);
        }
        Self { settings, text: Utterance::default() }
    }
}

impl Protocol for Mistral {
    fn request(&self, session: &Session, key: &str) -> Request {
        let mut query = Query::default();
        query.add("model", &session.model);
        let url = endpoint(&session.base_url, "/audio/transcriptions/realtime", &query);
        Request { url, header: header("authorization", "Bearer ", key) }
    }

    fn audio(&mut self, data: &[u8]) -> Vec<Message> {
        vec![json(json!({ "type": "input_audio.append", "audio": base64(data) }))]
    }

    fn finish(&mut self) -> Vec<Message> {
        vec![json(json!({ "type": "input_audio.end" }))]
    }

    fn receive(&mut self, message: Value) -> Vec<Event> {
        match string(&message, "type") {
            "session.created" => {
                vec![Event::Send(json(json!({ "type": "session.update", "session": self.settings })))]
            }
            "session.updated" => vec![Event::Ready],
            "transcription.text.delta" => {
                self.text.0.push_str(string(&message, "text"));
                vec![Event::Interim(self.text.0.clone())]
            }
            // The last words are still on their way.
            "turn.end" => vec![Event::Send(json(json!({ "type": "input_audio.flush_now" })))],
            "transcription.flush_done" => self.text.take().into_iter().collect(),
            "transcription.done" => self.text.take().into_iter().chain([Event::Done]).collect(),
            "error" => {
                let text = match &message["error"]["message"] {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                };
                vec![Event::Refused(text)]
            }
            _ => Vec::new(),
        }
    }
}
