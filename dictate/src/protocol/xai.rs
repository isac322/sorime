//! Streaming speech to text of xAI.

use super::{Event, Protocol, Query, Request, Utterance, bearer, endpoint, json, string};
use crate::config::Session;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

#[derive(Default)]
pub struct Xai {
    locked: Utterance,
}

impl Protocol for Xai {
    fn request(&self, session: &Session, key: &str) -> Request {
        let mut query = Query::default();
        query.add("model", &session.model);
        query.add("sample_rate", 16000);
        query.add("encoding", "pcm");
        query.add("interim_results", true);
        query.add("filler_words", !session.flag("remove_fillers"));
        if let Some(language) = session.only_language() {
            let own = |region: &&String| matches!(region.as_str(), "pt-PT" | "es-ES" | "ar-SA");
            let region = session.languages.first().filter(own).map(String::as_str);
            query.add("language", region.unwrap_or(if language == "no" { "nb" } else { language }));
            query.add("format", session.flag("format"));
        }
        query.add_some("endpointing", session.integer("silence_ms"));
        query.add_some("vad_threshold", session.number("vad_threshold"));
        if let Some(threshold) = session.number("smart_turn") {
            query.add("smart_turn", threshold);
            query.add("smart_turn_timeout", session.integer("smart_turn_timeout").unwrap_or(3000));
        }
        // The server refuses longer terms.
        query.add_all("keyterm", session.words.iter().filter(|w| w.chars().count() <= 50));
        Request { url: endpoint(&session.base_url, "/stt", &query), headers: bearer("Bearer", key) }
    }

    fn audio(&mut self, data: &[u8]) -> Vec<Message> {
        vec![Message::binary(data.to_vec())]
    }

    fn finish(&mut self) -> Vec<Message> {
        vec![json(json!({ "type": "audio.done" }))]
    }

    fn receive(&mut self, message: Value) -> Vec<Event> {
        let text = string(&message, "text");
        let is = |key: &str| message[key].as_bool().unwrap_or(false);
        match string(&message, "type") {
            "transcript.created" => vec![Event::Ready],
            // Contains the whole utterance.
            "transcript.partial" if is("speech_final") => {
                if !text.is_empty() {
                    self.locked = Utterance(text.into());
                }
                self.locked.take().into_iter().collect()
            }
            "transcript.partial" => {
                let shown = self.locked.with(text);
                if is("is_final") {
                    self.locked.push(text);
                }
                if shown.is_empty() { vec![] } else { vec![Event::Interim(shown)] }
            }
            "transcript.done" => self.locked.take().into_iter().chain([Event::Done]).collect(),
            "error" => vec![Event::Lost(string(&message, "message").into())],
            _ => Vec::new(),
        }
    }
}
