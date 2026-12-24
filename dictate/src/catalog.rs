//! What each provider and model can do. The settings window is built from this, and only settings
//! that the chosen model knows are sent to a server.

/// Marks text for translation. `i18n::tr` translates it when it is shown.
const fn n(text: &'static str) -> &'static str {
    text
}

pub enum Kind {
    Switch {
        default: bool,
    },
    /// Values with their labels. The first value is empty: decided by the server.
    Choice(&'static [(&'static str, &'static str)]),
    /// Unset: decided by the server.
    Number {
        min: f64,
        max: f64,
        step: f64,
        decimals: u8,
    },
    Text,
}

pub struct Setting {
    pub key: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    pub kind: Kind,
    /// Models that know this setting. Empty: all of the provider.
    models: &'static [&'static str],
}

impl Setting {
    const fn new(key: &'static str, label: &'static str, hint: &'static str, kind: Kind) -> Self {
        Self { key, label, hint, kind, models: &[] }
    }

    const fn only(mut self, models: &'static [&'static str]) -> Self {
        self.models = models;
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Languages {
    /// Any number of languages, mixed freely.
    Many,
    /// One language at most. With more of them the model detects the language.
    One,
}

pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    /// Empty for the models on this computer.
    pub base_url: &'static str,
    /// Page where a user gets a key.
    pub key_page: &'static str,
    /// The first one is the default.
    pub models: &'static [&'static str],
    pub languages: Languages,
    settings: &'static [Setting],
    /// Number of dictionary words that are sent.
    words: usize,
    /// Models that ignore the dictionary.
    wordless: &'static [&'static str],
}

impl Provider {
    pub fn is_local(&self) -> bool {
        self.id == LOCAL
    }

    /// Settings of a model. A model that is not in the list gets all of them.
    pub fn settings(&self, model: &str) -> impl Iterator<Item = &'static Setting> {
        let known = self.models.contains(&model);
        self.settings.iter().filter(move |s| !known || s.models.is_empty() || s.models.contains(&model))
    }

    pub fn word_limit(&self, model: &str) -> usize {
        if self.wordless.contains(&model) { 0 } else { self.words }
    }
}

pub const LOCAL: &str = "local";
pub const COHERE: &str = "cohere-transcribe-2.0";
pub const COHERE_NANO: &str = "cohere-transcribe-2.0-nano";
pub const QWEN: &str = "qwen3-asr-1.7b";

const fn number(min: f64, max: f64, step: f64, decimals: u8) -> Kind {
    Kind::Number { min, max, step, decimals }
}

const CONTEXT: &str = n("Context");
const CONTEXT_HINT: &str = n("What you talk about, in your own words.");
const SILENCE: &str = n("Silence before text is final (ms)");
const NOISE_HINT: &str = n("Higher values ignore more noise, but also quiet speech.");
const PROFANITY: &str = n("Hide profanity");
const NUMERALS: &str = n("Write numbers as digits");
const FILLERS: &str = n("Remove filler words");
const FILLERS_HINT: &str = n("Leaves out sounds such as “um”, and false starts.");
const DELAY: &str = n("Delay");
const DELAY_HINT: &str = n("A longer delay makes the text more accurate.");
const END_CONFIDENCE: &str = n("Certainty that you finished");
const END_CONFIDENCE_HINT: &str = n("Lower values make text final sooner, but may cut a sentence at a pause.");
const LONGEST_PAUSE: &str = n("Longest pause (ms)");
const LONGEST_PAUSE_HINT: &str = n("Text becomes final after this silence in any case.");

pub static PROVIDERS: &[Provider] = &[
    Provider {
        id: "gemini",
        name: "Google Gemini",
        base_url: "https://generativelanguage.googleapis.com",
        key_page: "https://aistudio.google.com/apikey",
        models: &["gemini-3.5-transcribe-live", "gemini-transcribe-live-1"],
        languages: Languages::Many,
        words: 1000,
        wordless: &[],
        settings: &[
            Setting::new("silence_ms", SILENCE, "", number(100.0, 5000.0, 100.0, 0)),
            Setting::new(
                "end_sensitivity",
                n("End of speech"),
                "",
                Kind::Choice(&[
                    ("", n("Automatic")),
                    ("low", n("Patient: pauses to think do not end it")),
                    ("high", n("Quick: a short pause ends it")),
                ]),
            ),
            Setting::new(
                "start_sensitivity",
                n("Start of speech"),
                "",
                Kind::Choice(&[
                    ("", n("Automatic")),
                    ("low", n("Less sensitive: noisy places")),
                    ("high", n("More sensitive: quiet voice")),
                ]),
            ),
            Setting::new("prefix_padding_ms", n("Shortest speech to recognize (ms)"), "", number(20.0, 1000.0, 20.0, 0)),
        ],
    },
    Provider {
        id: "openai",
        name: "OpenAI",
        base_url: "https://api.openai.com/v1",
        key_page: "https://platform.openai.com/api-keys",
        models: &["gpt-live-transcribe", "gpt-transcribe", "gpt-realtime-whisper"],
        languages: Languages::Many,
        words: 100,
        wordless: &["gpt-realtime-whisper"],
        settings: &[
            Setting::new(
                "delay",
                DELAY,
                DELAY_HINT,
                Kind::Choice(&[
                    ("", n("Automatic")),
                    ("minimal", n("Minimal")),
                    ("low", n("Low")),
                    ("medium", n("Medium")),
                    ("high", n("High")),
                    ("xhigh", n("Very high")),
                ]),
            )
            .only(&["gpt-live-transcribe", "gpt-realtime-whisper"]),
            Setting::new("prompt", CONTEXT, CONTEXT_HINT, Kind::Text).only(&["gpt-live-transcribe", "gpt-transcribe"]),
            Setting::new("silence_ms", SILENCE, "", number(200.0, 5000.0, 100.0, 0)),
            Setting::new(
                "noise_reduction",
                n("Noise reduction"),
                "",
                Kind::Choice(&[("", n("Off")), ("near_field", n("Headset")), ("far_field", n("Laptop or room microphone"))]),
            ),
        ],
    },
    Provider {
        id: "xai",
        name: "xAI Grok",
        base_url: "https://api.x.ai/v1",
        key_page: "https://console.x.ai",
        models: &["grok-voice-transcribe-2.0"],
        languages: Languages::One,
        words: 100,
        wordless: &[],
        settings: &[
            Setting::new("silence_ms", SILENCE, "", number(0.0, 5000.0, 100.0, 0)),
            Setting::new(
                "smart_turn",
                END_CONFIDENCE,
                n("Lets a model judge pauses. Lower values make text final sooner, but may cut a sentence at a pause."),
                number(0.1, 1.0, 0.05, 2),
            ),
            Setting::new("smart_turn_timeout", LONGEST_PAUSE, LONGEST_PAUSE_HINT, number(500.0, 5000.0, 100.0, 0)),
            Setting::new("vad_threshold", n("Noise filter"), NOISE_HINT, number(0.05, 1.0, 0.05, 2)),
            Setting::new("remove_fillers", FILLERS, FILLERS_HINT, Kind::Switch { default: true }),
            Setting::new(
                "format",
                n("Write numbers and currencies in their usual form"),
                n("Works with one chosen language, and not with Korean."),
                Kind::Switch { default: false },
            ),
        ],
    },
    Provider {
        id: "deepgram",
        name: "Deepgram",
        base_url: "https://api.deepgram.com",
        key_page: "https://console.deepgram.com",
        models: &["nova-3", "flux-general-multi"],
        languages: Languages::Many,
        words: 100,
        wordless: &[],
        settings: &[
            Setting::new("silence_ms", SILENCE, "", number(10.0, 5000.0, 50.0, 0)).only(&["nova-3"]),
            Setting::new(
                "smart_format",
                n("Format text"),
                n("Punctuation, and the usual form of dates and amounts."),
                Kind::Switch { default: true },
            )
            .only(&["nova-3"]),
            Setting::new("eot_threshold", END_CONFIDENCE, END_CONFIDENCE_HINT, number(0.5, 0.9, 0.05, 2))
                .only(&["flux-general-multi"]),
            Setting::new("eot_timeout_ms", LONGEST_PAUSE, LONGEST_PAUSE_HINT, number(500.0, 10000.0, 500.0, 0))
                .only(&["flux-general-multi"]),
            Setting::new("numerals", NUMERALS, "", Kind::Switch { default: false }),
            Setting::new("profanity_filter", PROFANITY, "", Kind::Switch { default: false }),
        ],
    },
    Provider {
        id: "elevenlabs",
        name: "ElevenLabs",
        base_url: "https://api.elevenlabs.io",
        key_page: "https://elevenlabs.io/app/settings/api-keys",
        models: &["scribe_v3_live", "scribe_v2_realtime"],
        languages: Languages::Many,
        words: 100,
        wordless: &[],
        settings: &[
            Setting::new(
                "multilang_mode",
                n("Mix languages within a sentence"),
                n("Turn it off if you speak one language: short phrases become more accurate."),
                Kind::Switch { default: true },
            )
            .only(&["scribe_v3_live"]),
            Setting::new(
                "turn_prediction",
                n("Judge pauses by meaning"),
                n("Text becomes final when the sentence is complete, not only after a silence."),
                Kind::Switch { default: false },
            )
            .only(&["scribe_v3_live"]),
            Setting::new("silence_ms", SILENCE, "", number(200.0, 3000.0, 100.0, 0)),
            Setting::new("vad_threshold", n("Noise filter"), NOISE_HINT, number(0.1, 0.9, 0.05, 2)),
            Setting::new(
                "filter_background_audio",
                n("Ignore voices in the background"),
                "",
                Kind::Switch { default: false },
            ),
            Setting::new("no_verbatim", FILLERS, FILLERS_HINT, Kind::Switch { default: false }),
        ],
    },
    Provider {
        id: "soniox",
        name: "Soniox",
        base_url: "https://stt-rt.soniox.com",
        key_page: "https://console.soniox.com",
        models: &["stt-rt-v6", "stt-rt-v5"],
        languages: Languages::Many,
        words: 500,
        wordless: &[],
        settings: &[
            Setting::new(
                "language_hints_strict",
                n("Only the chosen languages"),
                n("Never writes another language."),
                Kind::Switch { default: false },
            ),
            Setting::new("context", CONTEXT, CONTEXT_HINT, Kind::Text),
            Setting::new(
                "endpoint_sensitivity",
                n("End of speech"),
                n("Higher values make text final sooner."),
                number(-1.0, 1.0, 0.1, 1),
            ),
            Setting::new(
                "endpoint_latency_adjustment_level",
                n("Faster final text"),
                n("Higher levels are faster and slightly less accurate."),
                number(0.0, 3.0, 1.0, 0),
            ),
            Setting::new("max_endpoint_delay_ms", LONGEST_PAUSE, LONGEST_PAUSE_HINT, number(500.0, 3000.0, 100.0, 0)),
        ],
    },
    Provider {
        id: "mistral",
        name: "Mistral",
        base_url: "https://api.mistral.ai/v1",
        key_page: "https://console.mistral.ai/api-keys",
        models: &["voxtral-mini-transcribe-realtime-3-1", "voxtral-mini-transcribe-realtime-3"],
        languages: Languages::Many,
        words: 100,
        wordless: &[],
        settings: &[
            Setting::new(
                "target_streaming_delay_ms",
                DELAY,
                DELAY_HINT,
                Kind::Choice(&[
                    ("", n("Automatic")),
                    ("240", "240 ms"),
                    ("480", "480 ms"),
                    ("960", "960 ms"),
                    ("2400", "2400 ms"),
                ]),
            ),
            Setting::new("min_silence_ms", SILENCE, "", number(100.0, 3000.0, 100.0, 0)),
            Setting::new("end_timeout_ms", LONGEST_PAUSE, LONGEST_PAUSE_HINT, number(3000.0, 10000.0, 500.0, 0)),
        ],
    },
    Provider {
        id: LOCAL,
        name: n("This computer"),
        base_url: "",
        key_page: "",
        models: &[COHERE, COHERE_NANO, QWEN],
        languages: Languages::One,
        words: 100,
        wordless: &[COHERE, COHERE_NANO],
        settings: &[
            Setting::new("silence_ms", SILENCE, "", number(200.0, 5000.0, 100.0, 0)),
            Setting::new(
                "interval_ms",
                n("Time between updates while speaking (ms)"),
                n("Longer times need less computing power."),
                number(200.0, 5000.0, 100.0, 0),
            ),
            Setting::new("clean", FILLERS, FILLERS_HINT, Kind::Switch { default: false }).only(&[COHERE, COHERE_NANO]),
            Setting::new("prompt", CONTEXT, CONTEXT_HINT, Kind::Text).only(&[QWEN]),
            Setting::new(
                "device",
                n("Compute on"),
                "",
                Kind::Choice(&[("", n("Automatic")), ("gpu", n("Graphics card")), ("cpu", n("Processor"))]),
            ),
        ],
    },
];

pub fn provider(id: &str) -> Option<&'static Provider> {
    PROVIDERS.iter().find(|p| p.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_follow_the_model() {
        let deepgram = provider("deepgram").unwrap();
        let keys = |model: &str| deepgram.settings(model).map(|s| s.key).collect::<Vec<_>>();
        assert!(keys("nova-3").contains(&"silence_ms") && !keys("nova-3").contains(&"eot_threshold"));
        assert!(keys("flux-general-multi").contains(&"eot_threshold"));
        assert!(keys("my-own-model").len() > keys("nova-3").len());
        assert_eq!(provider(LOCAL).unwrap().word_limit(COHERE), 0);
    }

    /// A typo in a model name would hide a setting without any other sign.
    #[test]
    fn restrictions_name_known_models() {
        for p in PROVIDERS {
            let restricted = p.settings.iter().flat_map(|s| s.models).chain(p.wordless);
            assert!(restricted.into_iter().all(|m| p.models.contains(m)), "{}", p.id);
        }
    }
}
