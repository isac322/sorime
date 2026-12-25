//! Gemini Live API in transcription mode.

use super::{Event, Protocol, Query, Request, base64, endpoint, json, string};
use crate::{config::Session, languages};
use serde_json::{Value, json};
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

pub const PATH: &str = "/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent";

pub struct Gemini {
    setup: Value,
}

impl Gemini {
    pub fn new(session: &Session) -> Self {
        let known = |l: &&String| languages::supports(&session.model, l, session.languages.len());
        let codes: Vec<_> = session.languages.iter().filter(known).map(|l| languages::with_region(l)).collect();
        let mut transcription = json!({ "languageCodes": codes });
        if !session.words.is_empty() {
            transcription["customVocabulary"] = json!(session.words);
        }
        let mut detection = json!({});
        for (key, name, prefix) in [
            ("start_sensitivity", "startOfSpeechSensitivity", "START"),
            ("end_sensitivity", "endOfSpeechSensitivity", "END"),
        ] {
            if let Some(level) = session.text(key) {
                detection[name] = json!(format!("{prefix}_SENSITIVITY_{}", level.to_uppercase()));
            }
        }
        for (key, name) in [("silence_ms", "silenceDurationMs"), ("prefix_padding_ms", "prefixPaddingMs")] {
            if let Some(ms) = session.integer(key) {
                detection[name] = json!(ms);
            }
        }
        let setup = json!({ "setup": {
            "model": format!("models/{}", session.model),
            "generationConfig": { "responseModalities": ["TEXT"] },
            "inputAudioTranscription": transcription,
            "realtimeInputConfig": { "automaticActivityDetection": detection },
        }});
        Self { setup }
    }
}

impl Protocol for Gemini {
    fn request(&self, session: &Session, key: &str) -> Request {
        let headers = if key.is_empty() { vec![] } else { vec![("x-goog-api-key", key.to_owned())] };
        Request { url: endpoint(&session.base_url, PATH, &Query::default()), headers }
    }

    /// The server closes a connection after 10 minutes.
    fn lifetime(&self) -> Duration {
        Duration::from_secs(8 * 60)
    }

    fn open(&mut self) -> Vec<Message> {
        vec![json(self.setup.take())]
    }

    fn audio(&mut self, data: &[u8]) -> Vec<Message> {
        let audio = json!({ "data": base64(data), "mimeType": "audio/pcm;rate=16000" });
        vec![json(json!({ "realtimeInput": { "audio": audio } }))]
    }

    fn finish(&mut self) -> Vec<Message> {
        vec![json(json!({ "realtimeInput": { "audioStreamEnd": true } }))]
    }

    fn receive(&mut self, message: Value) -> Vec<Event> {
        let mut events = Vec::new();
        if message.get("setupComplete").is_some() {
            events.push(Event::Ready);
        }
        let content = &message["serverContent"];
        let interim = string(&content["interimInputTranscription"], "text");
        if !interim.is_empty() {
            events.push(Event::Interim(interim.into()));
        }
        let text = string(&content["inputTranscription"], "text");
        if !text.is_empty() {
            events.push(Event::Final(text.into()));
        }
        if message.get("goAway").is_some() {
            events.push(Event::Leaving);
        }
        events
    }

    fn reports_end(&self) -> bool {
        false
    }
}
