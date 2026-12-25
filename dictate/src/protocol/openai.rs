//! OpenAI Realtime API in transcription mode. The models do not find pauses, so this side does.

use super::{Event, Protocol, Query, Request, base64, bearer, endpoint, json, string};
use crate::{
    config::Session,
    text,
    vad::{Change, Pauses},
};
use serde_json::{Value, json};
use std::collections::VecDeque;
use tokio_tungstenite::tungstenite::Message;

struct Turn {
    item: String,
    text: String,
    complete: bool,
}

pub struct OpenAi {
    input: Value,
    pauses: Pauses,
    /// There was speech since the last commit.
    speech: bool,
    /// Commits whose final text is still to come.
    open_commits: usize,
    /// Turns without delivered final text, in order of speech.
    turns: VecDeque<Turn>,
    finished: bool,
}

impl OpenAi {
    pub fn new(session: &Session) -> Self {
        let mut transcription = json!({ "model": session.model });
        let mut languages = session.base_languages();
        // The server refuses codes that it does not know, and names no others.
        languages.retain(|l| l.len() == 2 || *l == "yue");
        // The older model takes one language only.
        if session.model.contains("whisper") {
            if let [language] = languages[..] && session.only_language().is_some() && language != "yue" {
                transcription["language"] = json!(language);
            }
        } else if !languages.is_empty() {
            transcription["languages"] = json!(languages);
        }
        // The server refuses these characters.
        let words: Vec<_> = session.words.iter().filter(|w| !w.contains(['<', '>', '\r', '\n'])).collect();
        if !words.is_empty() {
            transcription["keywords"] = json!(words);
        }
        for key in ["delay", "prompt"] {
            if let Some(value) = session.text(key) {
                transcription[key] = json!(value);
            }
        }
        let mut input = json!({
            "format": { "type": "audio/pcm", "rate": 24000 },
            "transcription": transcription,
            "turn_detection": null,
        });
        if let Some(kind) = session.text("noise_reduction") {
            input["noise_reduction"] = json!({ "type": kind });
        }
        let silence = session.integer("silence_ms").unwrap_or(700) as usize;
        let (speech, open_commits, turns, finished) = (false, 0, VecDeque::new(), false);
        Self { input, pauses: Pauses::new(silence), speech, open_commits, turns, finished }
    }

    fn commit(&mut self) -> Message {
        self.speech = false;
        self.open_commits += 1;
        json(json!({ "type": "input_audio_buffer.commit" }))
    }

    fn turn(&mut self, message: &Value) -> &mut Turn {
        let item = string(message, "item_id");
        let index = self.turns.iter().position(|t| t.item == item).unwrap_or_else(|| {
            self.turns.push_back(Turn { item: item.into(), text: String::new(), complete: false });
            self.turns.len() - 1
        });
        &mut self.turns[index]
    }

    /// Final texts in order of speech, then what is left of the turns.
    fn texts(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        while self.turns.front().is_some_and(|t| t.complete) {
            let text = self.turns.pop_front().map(|t| t.text).unwrap_or_default();
            if !text.trim().is_empty() {
                events.push(Event::Final(text));
            }
        }
        let rest: Vec<_> = self.turns.iter().map(|t| t.text.trim()).filter(|t| !t.is_empty()).collect();
        if !rest.is_empty() {
            events.push(Event::Interim(text::join(rest)));
        }
        if self.finished && self.open_commits == 0 {
            events.push(Event::Done);
        }
        events
    }
}

/// 24 kHz to 16 kHz. Good enough to find pauses.
fn for_pauses(data: &[u8]) -> impl Iterator<Item = i16> {
    let samples = data.as_chunks::<2>().0.as_chunks::<3>().0;
    samples.iter().flat_map(|three| {
        let [a, b, c] = three.map(i16::from_le_bytes);
        [a, b.midpoint(c)]
    })
}

impl Protocol for OpenAi {
    fn request(&self, session: &Session, key: &str) -> Request {
        let mut query = Query::default();
        query.add("intent", "transcription");
        Request { url: endpoint(&session.base_url, "/realtime", &query), headers: bearer("Bearer", key) }
    }

    fn rate(&self) -> u32 {
        24000
    }

    fn audio(&mut self, data: &[u8]) -> Vec<Message> {
        let mut messages = vec![json(json!({ "type": "input_audio_buffer.append", "audio": base64(data) }))];
        let change = self.pauses.feed(for_pauses(data), |_| ());
        self.speech |= self.pauses.speaking() || change != Change::None;
        if change == Change::Ended {
            messages.push(self.commit());
        }
        messages
    }

    /// Always commits: the end may contain speech that was too short to notice.
    fn finish(&mut self) -> Vec<Message> {
        self.finished = true;
        vec![self.commit()]
    }

    fn receive(&mut self, message: Value) -> Vec<Event> {
        const TRANSCRIPTION: &str = "conversation.item.input_audio_transcription.";
        let kind = string(&message, "type");
        match kind.strip_prefix(TRANSCRIPTION).unwrap_or(kind) {
            "session.created" => {
                let session = json!({ "type": "transcription", "audio": { "input": self.input } });
                vec![Event::Send(json(json!({ "type": "session.update", "session": session })))]
            }
            "session.updated" => vec![Event::Ready],
            // Fixes the order of the turns: their texts may be completed in another one.
            "input_audio_buffer.committed" => {
                self.turn(&message);
                Vec::new()
            }
            "delta" => {
                self.turn(&message).text.push_str(string(&message, "delta"));
                self.texts()
            }
            "completed" => {
                let turn = self.turn(&message);
                turn.complete = true;
                turn.text = string(&message, "transcript").into();
                self.open_commits = self.open_commits.saturating_sub(1);
                self.texts()
            }
            // The speech is sent again.
            "failed" => {
                let reason = string(&message["error"], "message");
                vec![Event::Lost(if reason.is_empty() { "transcription failed" } else { reason }.into())]
            }
            "error" => {
                let error = &message["error"];
                // Too little audio since the last commit. There is nothing to transcribe.
                if string(error, "code").contains("commit_empty") {
                    self.open_commits = self.open_commits.saturating_sub(1);
                    return self.texts();
                }
                let text = string(error, "message").to_owned();
                match string(error, "type") {
                    "invalid_request_error" | "authentication_error" | "insufficient_quota" => vec![Event::Refused(text)],
                    _ => vec![Event::Lost(text)],
                }
            }
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_for_pauses_is_two_thirds() {
        let data: Vec<u8> = [0i16, 100, 200, 300, 400, 500].iter().flat_map(|s| s.to_le_bytes()).collect();
        assert_eq!(for_pauses(&data).collect::<Vec<_>>(), [0, 150, 300, 450]);
    }
}
