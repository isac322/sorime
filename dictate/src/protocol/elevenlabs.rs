//! Realtime speech to text of ElevenLabs.

use super::{Event, Protocol, Query, Request, base64, endpoint, json, string};
use crate::config::Session;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

/// Characters of all keyterms together.
const MAX_TERMS: usize = 1000;

#[derive(Default)]
pub struct ElevenLabs {
    finished: bool,
}

fn chunk(data: &[u8], commit: bool) -> Message {
    json(json!({
        "message_type": "input_audio_chunk", "audio_base_64": base64(data), "commit": commit, "sample_rate": 16000,
    }))
}

impl Protocol for ElevenLabs {
    fn request(&self, session: &Session, key: &str) -> Request {
        let mut query = Query::default();
        query.add("model_id", &session.model);
        query.add("audio_format", "pcm_16000");
        let turns = session.flag("turn_prediction");
        query.add("commit_strategy", if turns { "turn_prediction" } else { "vad" });
        if let [first, more @ ..] = &session.base_languages()[..] {
            query.add("language_code", first);
            query.add_all("secondary_languages", more);
        }
        // Other models refuse the parameter, whatever its value is.
        if session.flag("multilang_mode") && session.only_language().is_none() {
            query.add("multilang_mode", true);
        }
        query.add_some("vad_silence_threshold_secs", session.number("silence_ms").map(|ms| ms / 1000.0));
        query.add_some("vad_threshold", session.number("vad_threshold"));
        for key in ["filter_background_audio", "no_verbatim"] {
            query.add(key, session.flag(key));
        }
        let mut characters = 0;
        let fits = |word: &&String| {
            characters += word.chars().count();
            characters <= MAX_TERMS
        };
        query.add_all("keyterms", session.words.iter().take_while(fits));
        let headers = if key.is_empty() { vec![] } else { vec![("xi-api-key", key.to_owned())] };
        Request { url: endpoint(&session.base_url, "/v1/speech-to-text/realtime", &query), headers }
    }

    fn audio(&mut self, data: &[u8]) -> Vec<Message> {
        vec![chunk(data, false)]
    }

    fn finish(&mut self) -> Vec<Message> {
        self.finished = true;
        vec![chunk(&[], true)]
    }

    fn receive(&mut self, message: Value) -> Vec<Event> {
        let text = string(&message, "text").to_owned();
        let error = || {
            let detail = string(&message, "error");
            if detail.is_empty() { string(&message, "message_type").to_owned() } else { detail.to_owned() }
        };
        match string(&message, "message_type") {
            "session_started" => vec![Event::Ready],
            "partial_transcript" if text.is_empty() => vec![],
            "partial_transcript" => vec![Event::Interim(text)],
            "committed_transcript" => {
                let text = Some(Event::Final(text)).filter(|t| *t != Event::Final(String::new()));
                text.into_iter().chain(self.finished.then_some(Event::Done)).collect()
            }
            // Answers to a commit without speech.
            "insufficient_audio_activity" | "commit_throttled" => self.finished.then_some(Event::Done).into_iter().collect(),
            "auth_error" | "quota_exceeded" | "unaccepted_terms" | "input_error" | "invalid_request" => vec![Event::Refused(error())],
            "error" | "transcriber_error" | "rate_limited" | "queue_overflow" | "resource_exhausted" => vec![Event::Lost(error())],
            "session_time_limit_exceeded" => vec![Event::Leaving],
            _ => Vec::new(),
        }
    }
}
