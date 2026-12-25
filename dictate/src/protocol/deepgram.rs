//! Deepgram: Nova, which reports pauses, and Flux, which reports turns.

use super::{Event, Protocol, Query, Request, Utterance, bearer, endpoint, json, string};
use crate::{config::Session, languages};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

pub struct Deepgram {
    flux: bool,
    locked: Utterance,
}

impl Deepgram {
    pub fn new(session: &Session) -> Self {
        Self { flux: session.model.starts_with("flux"), locked: Utterance::default() }
    }
}

impl Protocol for Deepgram {
    fn request(&self, session: &Session, key: &str) -> Request {
        let mut query = Query::default();
        // Some languages cannot be mixed, and are recognized only when they are named.
        let alone = session.only_language().filter(|l| !languages::supports(&session.model, l, 2));
        query.add("model", &session.model);
        query.add("encoding", "linear16");
        query.add("sample_rate", 16000);
        if self.flux {
            query.add_some("eot_threshold", session.number("eot_threshold"));
            query.add_some("eot_timeout_ms", session.integer("eot_timeout_ms"));
        } else {
            query.add("language", alone.unwrap_or("multi"));
            query.add("filler_words", !session.flag("remove_fillers"));
            query.add("interim_results", true);
            query.add("smart_format", session.flag("smart_format"));
            // The default of the server, 10 ms, cuts sentences into pieces.
            query.add("endpointing", session.integer("silence_ms").unwrap_or(500));
        }
        for key in ["numerals", "profanity_filter"] {
            query.add(key, session.flag(key));
        }
        let hint = |language| match language {
            "zh" => "zh-CN",
            "yue" => "zh-HK",
            "fil" => "tl",
            other => other,
        };
        if self.flux || alone.is_none() {
            query.add_all("language_hint", session.base_languages().into_iter().map(hint));
        }
        query.add_all("keyterm", &session.words);
        let path = if self.flux { "/v2/listen" } else { "/v1/listen" };
        Request { url: endpoint(&session.base_url, path, &query), headers: bearer("Token", key) }
    }

    fn ready_when_open(&self) -> bool {
        !self.flux
    }

    fn audio(&mut self, data: &[u8]) -> Vec<Message> {
        vec![Message::binary(data.to_vec())]
    }

    fn finish(&mut self) -> Vec<Message> {
        let end_turn = self.flux.then(|| json(json!({ "type": "ForceEndTurn" })));
        end_turn.into_iter().chain([json(json!({ "type": "CloseStream" }))]).collect()
    }

    fn receive(&mut self, message: Value) -> Vec<Event> {
        let is = |key: &str| message[key].as_bool().unwrap_or(false);
        match string(&message, "type") {
            "Connected" => vec![Event::Ready],
            "Results" => {
                let text = string(&message["channel"]["alternatives"][0], "transcript");
                let shown = self.locked.with(text);
                if is("is_final") {
                    self.locked.push(text);
                }
                if is("speech_final") {
                    return self.locked.take().into_iter().collect();
                }
                if shown.is_empty() { vec![] } else { vec![Event::Interim(shown)] }
            }
            // Contains the whole turn.
            "TurnInfo" => {
                let text = string(&message, "transcript").to_owned();
                match string(&message, "event") {
                    _ if text.is_empty() => vec![],
                    "EndOfTurn" => {
                        self.locked = Utterance::default();
                        vec![Event::Final(text)]
                    }
                    _ => {
                        self.locked = Utterance(text.clone());
                        vec![Event::Interim(text)]
                    }
                }
            }
            "Metadata" => self.closed(),
            "Error" => vec![Event::Lost(string(&message, "description").into())],
            _ => Vec::new(),
        }
    }

    fn closed(&mut self) -> Vec<Event> {
        self.locked.take().into_iter().chain([Event::Done]).collect()
    }
}
