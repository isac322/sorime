//! The WebSocket protocols of the providers, reduced to a common set of events.

mod deepgram;
mod elevenlabs;
mod gemini;
mod mistral;
mod openai;
mod soniox;
mod xai;

pub use gemini::PATH as GEMINI_PATH;

use crate::{config::Session, text};
use base64::{Engine, prelude::BASE64_STANDARD};
use serde_json::Value;
use std::{fmt::Display, time::Duration};
use tokio_tungstenite::tungstenite::Message;

#[derive(Debug, PartialEq)]
pub enum Event {
    /// The server has accepted the settings and takes audio.
    Ready,
    /// All text since the last final text. It may still change.
    Interim(String),
    /// Replaces the interim text and does not change any more.
    Final(String),
    /// The server noticed speech (true), or has given all text for it, which can be none (false).
    Speech(bool),
    /// A message that the server needs now.
    Send(Message),
    /// The server is going to close the connection.
    Leaving,
    /// There is no more text after the end of the audio.
    Done,
    /// Retrying does not help.
    Refused(String),
    Lost(String),
}

pub struct Request {
    pub url: String,
    pub header: Option<(&'static str, String)>,
}

pub trait Protocol: Send {
    fn request(&self, session: &Session, key: &str) -> Request;

    /// Samples per second.
    fn rate(&self) -> u32 {
        16000
    }

    /// Longest time to use a connection. The next one starts at a pause.
    fn lifetime(&self) -> Duration {
        Duration::from_secs(50 * 60)
    }

    /// Messages directly after the connection is open.
    fn open(&mut self) -> Vec<Message> {
        Vec::new()
    }

    /// Whether the open connection alone means `Event::Ready`.
    fn ready_when_open(&self) -> bool {
        false
    }

    fn audio(&mut self, data: &[u8]) -> Vec<Message>;

    /// Messages after the last audio.
    fn finish(&mut self) -> Vec<Message>;

    fn receive(&mut self, message: Value) -> Vec<Event>;

    /// The server closed the connection normally.
    fn closed(&mut self) -> Vec<Event> {
        Vec::new()
    }

    /// Whether `Event::Done` follows the last text.
    fn reports_end(&self) -> bool {
        true
    }
}

/// None for local models.
pub fn new(session: &Session) -> Option<Box<dyn Protocol>> {
    Some(match session.provider.id {
        "gemini" => Box::new(gemini::Gemini::new(session)),
        "openai" => Box::new(openai::OpenAi::new(session)),
        "xai" => Box::new(xai::Xai::default()),
        "deepgram" => Box::new(deepgram::Deepgram::new(session)),
        "elevenlabs" => Box::new(elevenlabs::ElevenLabs::default()),
        "soniox" => Box::new(soniox::Soniox::new(session)),
        "mistral" => Box::new(mistral::Mistral::new(session)),
        _ => return None,
    })
}

/// Joins the address from the settings with the path of the service. An address that already
/// contains the path stays as it is.
fn endpoint(base: &str, path: &str, query: &Query) -> String {
    let base = base.trim_end_matches('/');
    let base = match base.split_once("://") {
        Some(("https", rest)) => format!("wss://{rest}"),
        Some(("http", rest)) => format!("ws://{rest}"),
        Some(_) => base.to_owned(),
        None => format!("wss://{base}"),
    };
    let path = if base.ends_with(path) { "" } else { path };
    let mark = if query.0.is_empty() { "" } else { "?" };
    format!("{base}{path}{mark}{}", query.0)
}

/// Parameters of a URL.
#[derive(Default)]
struct Query(String);

impl Query {
    fn add(&mut self, key: &str, value: impl Display) {
        let mut pairs = form_urlencoded::Serializer::new(std::mem::take(&mut self.0));
        self.0 = pairs.append_pair(key, &value.to_string()).finish();
    }

    fn add_some(&mut self, key: &str, value: Option<impl Display>) {
        if let Some(value) = value {
            self.add(key, value);
        }
    }

    fn add_all<T: Display>(&mut self, key: &str, values: impl IntoIterator<Item = T>) {
        for value in values {
            self.add(key, value);
        }
    }
}

/// Without a key the header is left out, for servers of the user.
fn header(name: &'static str, scheme: &str, key: &str) -> Option<(&'static str, String)> {
    (!key.is_empty()).then(|| (name, format!("{scheme}{key}")))
}

fn json(value: Value) -> Message {
    Message::text(value.to_string())
}

fn base64(data: &[u8]) -> String {
    BASE64_STANDARD.encode(data)
}

/// Empty if the field is missing.
fn string<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

/// Pieces of an utterance that are already final, before the utterance is.
#[derive(Default)]
struct Utterance(String);

impl Utterance {
    /// The next piece of a service that reports whole words without spaces around them.
    fn hear(&mut self, piece: &str, is_final: bool) -> Vec<Event> {
        let shown = text::join([self.0.as_str(), piece]);
        if is_final {
            self.0.clone_from(&shown);
        }
        if shown.is_empty() { vec![] } else { vec![Event::Interim(shown)] }
    }

    fn take(&mut self) -> Option<Event> {
        let text = std::mem::take(&mut self.0);
        (!text.trim().is_empty()).then_some(Event::Final(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use serde_json::json;

    fn session(text: &str) -> Session {
        toml::from_str::<Config>(text).unwrap().session().unwrap()
    }

    fn interim(text: &str) -> Event {
        Event::Interim(text.into())
    }

    fn done(text: &str) -> Event {
        Event::Final(text.into())
    }

    fn sent(event: &[Message]) -> Vec<Value> {
        event.iter().filter_map(|m| serde_json::from_str(m.to_text().ok()?).ok()).collect()
    }

    #[test]
    fn address() {
        let mut query = Query::default();
        assert_eq!(endpoint("https://a.b/v1/", "/stt", &query), "wss://a.b/v1/stt");
        query.add_all("k", ["a b", "한&"]);
        assert_eq!(endpoint("http://localhost:1/stt", "/stt", &query), "ws://localhost:1/stt?k=a+b&k=%ED%95%9C%26");
    }

    #[test]
    fn inv11_gemini() {
        let s = session(
            "vocabulary = [\"GitHub\"]\nlanguages = [\"ko-KR\"]\n\
             [providers.gemini.settings]\nsilence_ms = 900\nend_sensitivity = \"low\"",
        );
        let mut p = new(&s).unwrap();
        let setup = &sent(&p.open())[0]["setup"];
        assert_eq!(setup["inputAudioTranscription"], json!({ "languageCodes": ["ko-KR"], "customVocabulary": ["GitHub"] }));
        assert_eq!(
            setup["realtimeInputConfig"]["automaticActivityDetection"],
            json!({ "endOfSpeechSensitivity": "END_SENSITIVITY_LOW", "silenceDurationMs": 900 })
        );
        assert_eq!(p.receive(json!({ "setupComplete": {} })), [Event::Ready]);
        let content = json!({ "serverContent": { "interimInputTranscription": { "text": "안" } } });
        assert_eq!(p.receive(content), [interim("안")]);
        assert_eq!(p.receive(json!({ "serverContent": { "inputTranscription": { "text": "안녕" } } })), [done("안녕")]);
        assert_eq!(p.receive(json!({ "voiceActivity": { "type": "ACTIVITY_START", "audioOffset": "0.5s" } })), [Event::Speech(true)]);
        assert_eq!(p.receive(json!({ "voiceActivity": { "type": "ACTIVITY_END", "audioOffset": "2s" } })), [Event::Speech(false)]);
        assert_eq!(p.receive(json!({ "goAway": {} })), [Event::Leaving]);
    }

    #[test]
    fn inv11_openai_keeps_the_order_of_turns() {
        let s = session("provider = \"openai\"\nlanguages = [\"ko-KR\", \"en-US\"]\n[providers.openai.settings]\ndelay = \"low\"");
        let mut p = new(&s).unwrap();
        assert!(p.open().is_empty());
        let [Event::Send(update)] = &p.receive(json!({ "type": "session.created" }))[..] else { panic!() };
        let input = &sent(std::slice::from_ref(update))[0]["session"]["audio"]["input"];
        assert_eq!(
            input["transcription"],
            json!({ "model": "gpt-live-transcribe", "languages": ["ko", "en"], "delay": "low" })
        );
        assert_eq!(p.receive(json!({ "type": "session.updated" })), [Event::Ready]);
        let mut event = |kind: &str, item: &str, key: &str, text: &str| {
            let kind = format!("conversation.item.input_audio_transcription.{kind}");
            p.receive(json!({ "type": kind, "item_id": item, key: text }))
        };
        assert_eq!(event("delta", "1", "delta", "오늘"), [interim("오늘")]);
        assert_eq!(event("delta", "2", "delta", "We"), [interim("오늘 We")]);
        assert_eq!(event("completed", "2", "transcript", "We go"), [interim("오늘 We go")]);
        assert_eq!(event("completed", "1", "transcript", "오늘은"), [done("오늘은"), done("We go")]);
    }

    #[test]
    fn inv11_openai_waits_for_every_turn_at_the_end() {
        let mut p = new(&session("provider = \"openai\"")).unwrap();
        p.receive(json!({ "type": "session.updated" }));
        p.audio(&[0; 4800]);
        assert_eq!(sent(&p.finish())[0]["type"], "input_audio_buffer.commit");
        assert_eq!(p.receive(json!({ "type": "input_audio_buffer.committed", "item_id": "1" })), []);
        let completed = "conversation.item.input_audio_transcription.completed";
        let events = p.receive(json!({ "type": completed, "item_id": "1", "transcript": "끝" }));
        assert_eq!(events, [done("끝"), Event::Done]);
    }

    #[test]
    fn inv11_xai_joins_locked_chunks() {
        let s = session(
            "provider = \"xai\"\nvocabulary = [\"a b\"]\nlanguages = [\"ko-KR\", \"en-US\"]\n[providers.xai.settings]\nsilence_ms = 0",
        );
        let mut p = new(&s).unwrap();
        let url = p.request(&s, "k").url;
        assert!(url.starts_with("wss://api.x.ai/v1/stt?") && url.contains("&keyterm=a+b") && url.contains("&endpointing=0"));
        assert!(!url.contains("language="), "one language of several must not be preferred: {url}");
        let mut partial = |text: &str, is_final: bool, speech_final: bool| {
            p.receive(json!({ "type": "transcript.partial", "text": text, "is_final": is_final, "speech_final": speech_final }))
        };
        assert_eq!(partial("하나", true, false), [interim("하나")]);
        assert_eq!(partial("둘", false, false), [interim("하나 둘")]);
        assert_eq!(partial("하나 둘 셋", true, true), [done("하나 둘 셋")]);
        assert_eq!(partial("넷", true, false), [interim("넷")]);
        assert_eq!(p.receive(json!({ "type": "transcript.done", "text": "" })), [done("넷"), Event::Done]);
    }

    #[test]
    fn inv11_deepgram_nova() {
        let s = session("provider = \"deepgram\"\nlanguages = [\"ko-KR\", \"yue-Hant-HK\"]");
        let mut p = new(&s).unwrap();
        let request = p.request(&s, "k");
        assert_eq!(request.header, Some(("authorization", "Token k".to_owned())));
        assert!(request.url.contains("/v1/listen?") && request.url.contains("language_hint=ko&language_hint=zh-HK"));
        let mut result = |text: &str, is_final: bool, speech_final: bool| {
            let channel = json!({ "alternatives": [{ "transcript": text }] });
            p.receive(json!({ "type": "Results", "channel": channel, "is_final": is_final, "speech_final": speech_final }))
        };
        assert_eq!(result("하나", true, false), [interim("하나")]);
        assert_eq!(result("둘", true, true), [done("하나 둘")]);
        assert_eq!(result("", true, true), []);
        assert_eq!(result("셋", true, false), [interim("셋")]);
        assert_eq!(p.receive(json!({ "type": "Metadata" })), [done("셋"), Event::Done]);
    }

    #[test]
    fn inv11_deepgram_flux() {
        let s = session("provider = \"deepgram\"\n[providers.deepgram]\nmodel = \"flux-general-multi\"\nsettings.eot_threshold = 0.8");
        let mut p = new(&s).unwrap();
        let url = p.request(&s, "k").url;
        assert!(url.contains("/v2/listen?") && url.contains("eot_threshold=0.8") && !url.contains("smart_format"));
        assert_eq!(p.receive(json!({ "type": "Connected" })), [Event::Ready]);
        let mut turn = |event: &str| p.receive(json!({ "type": "TurnInfo", "event": event, "transcript": "안녕" }));
        assert_eq!(turn("Update"), [interim("안녕")]);
        assert_eq!(turn("EndOfTurn"), [done("안녕")]);
    }

    #[test]
    fn inv11_elevenlabs() {
        let s = session("provider = \"elevenlabs\"\nlanguages = [\"ko-KR\", \"en-US\"]\n[providers.elevenlabs.settings]\nsilence_ms = 700");
        let mut p = new(&s).unwrap();
        let url = p.request(&s, "k").url;
        for part in ["language_code=ko", "secondary_languages=en", "multilang_mode=true", "vad_silence_threshold_secs=0.7"] {
            assert!(url.contains(part), "{url}");
        }
        assert_eq!(p.receive(json!({ "message_type": "session_started" })), [Event::Ready]);
        assert_eq!(p.receive(json!({ "message_type": "partial_transcript", "text": "안" })), [interim("안")]);
        assert_eq!(p.receive(json!({ "message_type": "committed_transcript", "text": "안녕" })), [done("안녕")]);
        assert_eq!(sent(&p.finish())[0]["commit"], true);
        assert_eq!(p.receive(json!({ "message_type": "committed_transcript", "text": "끝" })), [done("끝"), Event::Done]);
    }

    #[test]
    fn inv11_elevenlabs_end_without_speech() {
        let mut p = new(&session("provider = \"elevenlabs\"")).unwrap();
        let error = json!({ "message_type": "insufficient_audio_activity", "error": "x" });
        assert_eq!(p.receive(error.clone()), []);
        p.finish();
        assert_eq!(p.receive(error), [Event::Done]);
    }

    #[test]
    fn inv11_soniox() {
        let s = session("provider = \"soniox\"\nvocabulary = [\"kime\"]\nlanguages = [\"ko-KR\"]\n[providers.soniox.settings]\ncontext = \"일\"");
        let mut p = new(&s).unwrap();
        let start = &sent(&p.open())[0];
        assert_eq!(start["context"], json!({ "text": "일", "terms": ["kime"] }));
        assert_eq!(start["language_hints"], json!(["ko"]));
        assert_eq!(p.receive(json!({ "type": "pong" })), [Event::Ready]);
        let token = |text: &str, is_final: bool| json!({ "text": text, "is_final": is_final });
        let tokens = json!({ "tokens": [token("안녕", true), token(" 하", false)] });
        assert_eq!(p.receive(tokens), [interim("안녕 하")]);
        let tokens = json!({ "tokens": [token(" 하나", true), token("<end>", true), token(" 둘", false)] });
        assert_eq!(p.receive(tokens), [done("안녕 하나"), interim(" 둘")]);
        let tokens = json!({ "tokens": [token(" 둘", true)], "finished": true });
        assert_eq!(p.receive(tokens), [done(" 둘"), Event::Done]);
        assert_eq!(p.receive(json!({ "error_code": 401, "error_message": "no" })), [Event::Refused("no (401)".into())]);
    }

    #[test]
    fn inv11_mistral_waits_for_the_last_words_of_a_turn() {
        let s = session("provider = \"mistral\"\nlanguages = [\"ko-KR\", \"en-US\"]\n[providers.mistral.settings]\ntarget_streaming_delay_ms = \"960\"");
        let mut p = new(&s).unwrap();
        let [Event::Send(update)] = &p.receive(json!({ "type": "session.created" }))[..] else { panic!() };
        let settings = &sent(std::slice::from_ref(update))[0]["session"];
        assert_eq!((&settings["languages"], &settings["target_streaming_delay_ms"]), (&json!(["ko", "en"]), &json!(960)));
        assert_eq!(p.receive(json!({ "type": "session.updated" })), [Event::Ready]);
        let delta = |text: &str| json!({ "type": "transcription.text.delta", "text": text });
        assert_eq!(p.receive(delta("안")), [interim("안")]);
        let [Event::Send(flush)] = &p.receive(json!({ "type": "turn.end" }))[..] else { panic!() };
        assert_eq!(sent(std::slice::from_ref(flush))[0]["type"], "input_audio.flush_now");
        assert_eq!(p.receive(delta("녕")), [interim("안녕")]);
        assert_eq!(p.receive(json!({ "type": "transcription.flush_done" })), [done("안녕")]);
        p.receive(delta("끝"));
        assert_eq!(p.receive(json!({ "type": "transcription.done", "text": "안녕끝" })), [done("끝"), Event::Done]);
    }

    #[test]
    fn inv11_openai_repeats_what_the_server_failed_to_recognize() {
        let mut p = new(&session("provider = \"openai\"")).unwrap();
        p.receive(json!({ "type": "session.updated" }));
        let failed = "conversation.item.input_audio_transcription.failed";
        let events = p.receive(json!({ "type": failed, "item_id": "1", "error": { "message": "busy" } }));
        assert_eq!(events, [Event::Lost("busy".into())]);
    }

    /// What reaches the services for the languages of the user.
    #[test]
    fn inv02_languages_of_the_user_are_requested() {
        let request = |provider: &str, languages: &str| {
            let s = session(&format!("provider = \"{provider}\"\nlanguages = [{languages}]"));
            let mut p = new(&s).unwrap();
            let mut messages = p.open();
            messages.extend(p.receive(json!({ "type": "session.created" })).into_iter().filter_map(|e| match e {
                Event::Send(m) => Some(m),
                _ => None,
            }));
            format!("{} {}", p.request(&s, "").url, messages.iter().filter_map(|m| m.to_text().ok()).collect::<String>())
        };
        for (provider, languages, part) in [
            ("gemini", r#""de", "th-TH", "cmn-Hant-TW""#, r#""languageCodes":["de-DE","th-TH","cmn-Hant-TW"]"#),
            ("gemini", r#""ta-IN", "en-GB""#, r#""languageCodes":["en-GB"]"#),
            ("openai", r#""hi-IN", "fil-PH", "sv-SE""#, r#""languages":["hi","sv"]"#),
            ("xai", r#""nb-NO""#, "language=nb"),
            ("xai", r#""pt-PT""#, "language=pt-PT"),
            ("deepgram", r#""sw-KE""#, "language=sw&"),
            ("deepgram", r#""fil-PH", "de-DE""#, "language=multi&filler_words=true&"),
            ("deepgram", r#""fil-PH", "de-DE""#, "language_hint=tl&language_hint=de"),
            ("elevenlabs", r#""uk-UA", "pl-PL""#, "language_code=uk&secondary_languages=pl&multilang_mode=true"),
            ("soniox", r#""yue-Hant-HK", "nb-NO""#, r#""language_hints":["no"]"#),
            ("soniox", r#""th-TH", "tr-TR", "de-DE""#, r#""language_hints":["th","tr","de"]"#),
            ("mistral", r#""fr-FR", "ar-EG""#, r#""languages":["fr","ar"]"#),
            ("mistral", r#""hi-IN""#, r#""language":"hi""#),
        ] {
            let sent = request(provider, languages);
            assert!(sent.contains(part), "{provider} {languages}: {sent}");
        }
        assert!(!request("mistral", r#""hi-IN", "en-US""#).contains("\"language"), "the server refuses this mixture");
        assert!(!request("elevenlabs", r#""uk-UA""#).contains("multilang"));
    }

    #[test]
    fn inv13_a_server_without_a_key_gets_no_header() {
        for id in ["openai", "xai", "deepgram", "soniox", "mistral", "gemini", "elevenlabs"] {
            let s = session(&format!("provider = \"{id}\""));
            assert!(new(&s).unwrap().request(&s, "").header.is_none(), "{id}");
        }
    }
}
