//! Files of the local models, and the task of the `sorime-local` process.

use crate::{
    catalog::{COHERE, COHERE_NANO, QWEN, WHISPER},
    config::Session,
    i18n::{tr, trf},
    languages,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    env, fs, io,
    io::{Read, Write},
    path::{Path, PathBuf},
};

/// Recognizes the wake word a second time. In two files.
pub const SENSE_VOICE: &str = "sense-voice";
pub const SENSE_VOICE_TOKENS: &str = "sense-voice-tokens";
const SENSE_VOICE_LANGUAGES: [&str; 5] = ["en", "ja", "ko", "yue", "zh"];

// Files of `TRAINING`.
pub const ENCODER: &str = "training-encoder";
pub const LETTERS: &str = "training-letters";
pub const LETTERS_TOKENS: &str = "training-letters-tokens";
pub const NOISE: &str = "training-noise";

pub struct Model {
    pub id: &'static str,
    url: &'static str,
    /// Below `data_dir`.
    file: &'static str,
    /// The start of a longer file if the file at `url` has more.
    pub bytes: u64,
    sha256: &'static str,
}

/// GGUF files for transcribe.cpp, under the Apache 2.0 or MIT license.
pub static MODELS: &[Model] = &[
    Model {
        id: COHERE,
        url: "https://huggingface.co/handy-computer/cohere-transcribe-2.0-gguf/resolve/main/cohere-transcribe-2.0-Q8_0.gguf",
        file: "models/cohere-transcribe-2.0-Q8_0.gguf",
        bytes: 2_352_361_856,
        sha256: "5541edf296d1c2eac72aa299d653ad750dc1161c8986e1a3df560c3f1507d9ca",
    },
    Model {
        id: COHERE_NANO,
        url: "https://huggingface.co/handy-computer/cohere-transcribe-2.0-nano-gguf/resolve/main/cohere-transcribe-2.0-nano-Q8_0.gguf",
        file: "models/cohere-transcribe-2.0-nano-Q8_0.gguf",
        bytes: 527_797_280,
        sha256: "2afb16bce03e75f2c25aefc3dbc0eaba8734a98a6ddb3bba50147d6b6fcbcd89",
    },
    Model {
        id: QWEN,
        url: "https://huggingface.co/handy-computer/Qwen3-ASR-1.7B-gguf/resolve/main/Qwen3-ASR-1.7B-Q8_0.gguf",
        file: "models/Qwen3-ASR-1.7B-Q8_0.gguf",
        bytes: 2_185_030_624,
        sha256: "9a0d81792dfea2d5f278b8a63deb3ea6e02139ce42c2301f32ea19c4f77526b7",
    },
    Model {
        id: WHISPER,
        url: "https://huggingface.co/handy-computer/whisper-large-v3-turbo-gguf/resolve/main/whisper-large-v3-turbo-Q8_0.gguf",
        file: "models/whisper-large-v3-turbo-Q8_0.gguf",
        bytes: 886_381_728,
        sha256: "257aa7ec9121c22c167d5e2c49e3e76b4ba0e6e27ebc13074eba0a80f8190220",
    },
    // For the second look at wake words, under the FunASR model license.
    Model {
        id: SENSE_VOICE,
        url: "https://huggingface.co/csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17/resolve/main/model.int8.onnx",
        file: "models/sense-voice/model.int8.onnx",
        bytes: 239_233_841,
        sha256: "c71f0ce00bec95b07744e116345e33d8cbbe08cef896382cf907bf4b51a2cd51",
    },
    Model {
        id: SENSE_VOICE_TOKENS,
        url: "https://huggingface.co/csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17/resolve/main/tokens.txt",
        file: "models/sense-voice/tokens.txt",
        bytes: 315_894,
        sha256: "f449eb28dc567533d7fa59be34e2abca8784f771850c78a47fb731a31429a1dc",
    },
];

/// What every training of a wake word needs. The voices come on top.
pub static TRAINING: &[Model] = &[
    // A detector that adapts to any phrase, by LiveKit. Apache 2.0.
    Model {
        id: ENCODER,
        url: "https://github.com/livekit/livekit-wakeword/releases/download/v2.0.0/encoders.tar.gz",
        file: "training/encoders.tar.gz",
        bytes: 37_490_513,
        sha256: "a13a83c34752f6e1c20c47f1b048c02217f6d147ee721ea101eb58e59d4922e7",
    },
    // Omnilingual ASR 300M by Meta, which finds the letters of a text in speech. Apache 2.0.
    Model {
        id: LETTERS,
        url: "https://huggingface.co/csukuangfj/sherpa-onnx-omnilingual-asr-1600-languages-300M-ctc-int8-2025-11-12/resolve/6abf1ece20cd2308bdb7d13cd78ec1c44fa4c094/model.int8.onnx",
        file: "training/letters.onnx",
        bytes: 365_352_120,
        sha256: "e7c4e54ee4c4c47829cc6667d5d00ed8ea7bef1dcfeef0fce766f77752a2726c",
    },
    Model {
        id: LETTERS_TOKENS,
        url: "https://huggingface.co/csukuangfj/sherpa-onnx-omnilingual-asr-1600-languages-300M-ctc-int8-2025-11-12/resolve/6abf1ece20cd2308bdb7d13cd78ec1c44fa4c094/tokens.txt",
        file: "training/letters-tokens.txt",
        bytes: 86_423,
        sha256: "a7a044c52cb29cbe8b0dc1953e92cefd4ca16b0ed968177b6beab21f9a7d0b31",
    },
    // Everyday sounds of the DNS Challenge. CC BY 4.0.
    Model {
        id: NOISE,
        url: "https://huggingface.co/datasets/humanify/DNS-Noise/resolve/1c567cf9d5b9fbadce64ad2f17f7dfd4e2948cf8/noise/data_000005.parquet",
        file: "training/noise.parquet",
        bytes: 139_252_718,
        sha256: "d670d50e10a59f8364d422a1e15c07622522efeb312c8703a2bf4106e72c33f4",
    },
];

/// Recordings of many people, with what they say.
pub struct Speech {
    pub sound: Model,
    pub texts: Model,
}

/// People in `measuring` are not in `training`.
pub struct Voices {
    /// ISO 639 code.
    pub language: &'static str,
    pub training: Speech,
    pub measuring: Speech,
}

macro_rules! speech {
    ($code:literal, $split:literal, $bytes:literal, $sha256:literal, $text_bytes:literal, $text_sha256:literal) => {
        Speech {
            sound: Model {
                id: concat!($code, "-", $split),
                url: common_voice!("audio/", $code, "/", $split, "/", $code, "_", $split, "_0.tar"),
                file: concat!("training/", $code, "-", $split, ".tar"),
                bytes: $bytes,
                sha256: $sha256,
            },
            texts: Model {
                id: concat!($code, "-", $split, "-texts"),
                url: common_voice!("transcript/", $code, "/", $split, ".tsv"),
                file: concat!("training/", $code, "-", $split, "-texts.tsv"),
                bytes: $text_bytes,
                sha256: $text_sha256,
            },
        }
    };
}
macro_rules! common_voice {
    ($($part:literal),+) => {
        concat!("https://huggingface.co/datasets/fsicoli/common_voice_22_0/resolve/ae911de250fe9375d08e2daa2105b671d659d446/", $($part),+)
    };
}

/// Mozilla Common Voice 22, in the public domain (CC0). Only the first part of most files.
pub static VOICES: &[Voices] = &[
    Voices {
        language: "de",
        training: speech!("de", "test", 24_000_000, "27a0d418de1aebec7b98ffeb760accc4ab5444063e5f40fa59dece04e0b7963b", 4_987_518, "4ebcbb42055cdf416fec0ce50e9a0db275e7a34b88db42b4e037cfeda8df7b03"),
        measuring: speech!("de", "dev", 40_000_000, "65e06cc75905203d3b783ad764f770d4be3fb8529cba231ea35a3d819f0cd118", 5_016_685, "a0724db497d86cb3523a38991ee200e5d28f6523c6445e2e59f1722eeb502f84"),
    },
    Voices {
        language: "en",
        training: speech!("en", "test", 24_000_000, "5afb33de0d1fe35e84eea509ee2dad7841800857de5471ba3d9b0e23d22d6e67", 4_913_285, "d2d3b5fc7b8194ecf1f7d1e17e6fda6332cc2d6179b81112e85c2c538ca153c8"),
        measuring: speech!("en", "dev", 40_000_000, "0c058b1f3df42728804b88ef96f1c420594196afc577ecd5f65a3d4e1be8c441", 4_924_037, "de9b8813338e3d15ad8c5904e90bd79ea7fc434e560ad7ae7c5ee0d478aade9f"),
    },
    Voices {
        language: "es",
        training: speech!("es", "test", 24_000_000, "b00065122adbacfb835668da7a1cccf41fcdfb73b006a48a17c1767e879bfebc", 4_998_691, "4ae8e79c6e858bc26fb3403c771719bb29475c1ccaba32728000dc829450d1d3"),
        measuring: speech!("es", "dev", 40_000_000, "0e449a6b159c5e81d44f7724b5fe516dee7eff21b595c383716c9f76c0df4c7c", 4_980_440, "0eb509c4a65d5f2feb82aaab4d394bc8e7feeb46cfcc53e4817b432c7aeb4777"),
    },
    Voices {
        language: "fr",
        training: speech!("fr", "test", 24_000_000, "7b0044ca256dce819891154d420f6b1bff54be30d24ba46192d86a0ca5c18792", 4_960_764, "5584604a7c434dd9b307981431de8a8b776c2e1c735b27b5d24ba01c0960ddfd"),
        measuring: speech!("fr", "dev", 40_000_000, "c852167f80b070a8d063a10ad078adad7a3da4e38a8e0035c128cff73030032f", 4_980_714, "08ea86754bb42f9ebd1f3fac2f6e07f92896a8d5b10ca883f962155f6c5e2880"),
    },
    Voices {
        language: "it",
        training: speech!("it", "test", 24_000_000, "de464a620db517ee5d1e6c56570216299e37537a3538a45cad034e421398de47", 4_622_046, "b3319356bfa6c275df31ee07a7236a0d32f9d8c1dafb7d24c2594aa9d45bf9ce"),
        measuring: speech!("it", "dev", 40_000_000, "ee4ba1aa3083774644579358ade2d516c9f67b3e844d7820534f2816aef386a2", 4_660_636, "80e88dc55e6f0815e70b0d125854dbfda3010fe3c0c23da4500cb5c070464575"),
    },
    Voices {
        language: "ja",
        training: speech!("ja", "test", 24_000_000, "63753d8af698966d79a1161e16ae3ca4288b062b2c8197a3eec22f23c392de7a", 2_491_075, "11b2ee424381fe08d9a9eabaca1e138866b009f06da4846dafac1bc79f26ce8f"),
        measuring: speech!("ja", "dev", 40_000_000, "5fbfdcf3c65de89e099946352a0a498ca7175cd2000ef1d15789841f9baa4f7e", 2_565_667, "d99973e6e617ce318b74b75d5ce0c585007600a15c83536a46d19b4b40016702"),
    },
    Voices {
        language: "ko",
        training: speech!("ko", "test", 14_848_512, "b46937f5ad6b373417d1ce5f7370b404673741a6bfe66a226e6f89e6ef93c38d", 153_696, "db22f22fde0e15d5fd32a7aa91f92f037a778014ebec29034d1c835b4295768d"),
        measuring: speech!("ko", "dev", 15_235_072, "02f4895c0ab6fa53e4a1baafb51e876a52d979448a8bf9d85aecf21b35c1d2c9", 160_977, "a89981fdec9e674a88fc93f29a22296f965082084ab02b86426993361f9b8572"),
    },
    Voices {
        language: "pt",
        training: speech!("pt", "test", 24_000_000, "0f60cc0fbaeb0de4bdef1004ad0582e1a6697e595d56bba482491739b004d619", 2_751_736, "4e77803165f0a93586e5444f749e1df6da99926a02553e6e9606d26560b4bfec"),
        measuring: speech!("pt", "dev", 40_000_000, "83946850fc8cfa3dfa6fe02e86d47b05efb276fb3b42ea1cd26fb836bd1283f0", 2_838_429, "2846d2e91d1bbd2ec6cf3366ada078a2150f6249b8194c4cf63dcb5f1299aa2f"),
    },
    Voices {
        language: "ru",
        training: speech!("ru", "test", 24_000_000, "f9f91b81ededccdacdd23c1c9fc946e6135fef3f6542468ad4c5f53a4dedf318", 3_664_576, "420fe842c94fc953f4cf9de30524d2beb1587ca9ae1b3993b07e898c99bd7ed2"),
        measuring: speech!("ru", "dev", 40_000_000, "fc1b86bd10df7f412ee3575970440cb90bd6ec069fdb3be7dbd89a9723105aa5", 3_746_575, "e4b5b01a6c74156363fa3ffdf7c3bea33acaea4747b2f9654474346fa4f2ba77"),
    },
    Voices {
        language: "zh",
        training: speech!("zh-CN", "test", 24_000_000, "d180a14a873215a6420300b35afc154f4e16063691e9a449f9ccb21ac05b4ab3", 3_180_270, "a9aceaa8fb1e771ae20b8b162603cf0891e1acb2585dc95c26e0020a11621268"),
        measuring: speech!("zh-CN", "dev", 40_000_000, "61284cbad7eea28718e0f19f76a0dbb8218b125c6789ccf07cfead4c8243398a", 3_317_538, "fef45bbf0c18b38bc8abd14c6ad61bf3f4e779c67c976f17d6e7e57a74b4ebbf"),
    },
];

pub fn voices(language: &str) -> Option<&'static Voices> {
    VOICES.iter().find(|v| v.language == languages::base(language))
}

/// Whether similar words can be told apart from a wake word of this language after it was found.
pub fn has_second_look(language: &str) -> bool {
    SENSE_VOICE_LANGUAGES.contains(&language)
}

/// Everything that `sorime-train` downloads for a wake word of this language. Others speak in the
/// background, whatever the language is.
pub fn training(language: &str) -> Vec<&'static Model> {
    let Some(own) = voices(language) else { return Vec::new() };
    let second_look = [SENSE_VOICE, SENSE_VOICE_TOKENS].into_iter().filter_map(model);
    let second_look = second_look.filter(|_| SENSE_VOICE_LANGUAGES.contains(&own.language));
    let voices = VOICES.iter().map(|v| &v.training.sound);
    second_look.chain(TRAINING).chain(voices).chain([&own.training.texts, &own.measuring.sound, &own.measuring.texts]).collect()
}

pub fn model(id: &str) -> Option<&'static Model> {
    MODELS.iter().chain(TRAINING).find(|m| m.id == id)
}

pub fn data_dir() -> PathBuf {
    let data = env::var_os("XDG_DATA_HOME").filter(|d| !d.is_empty()).map(PathBuf::from);
    data.unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".local/share")).join("sorime")
}

impl Model {
    pub fn path(&self) -> PathBuf {
        data_dir().join(self.file)
    }

    /// A file gets its name only after it was checked.
    pub fn is_downloaded(&self) -> bool {
        self.path().exists()
    }

    pub fn remove(&self) -> io::Result<()> {
        fs::remove_file(self.path())
    }

    /// Continues an interrupted download. `progress` gets the number of bytes so far and returns
    /// whether to go on.
    pub fn download(&self, progress: impl FnMut(u64) -> bool) -> Result<(), String> {
        self.download_from(self.url, &self.path(), progress)
    }

    fn download_from(&self, url: &str, path: &Path, mut progress: impl FnMut(u64) -> bool) -> Result<(), String> {
        let error = |e: io::Error| e.to_string();
        let part = path.with_extension("part");
        fs::create_dir_all(path.parent().expect("a file is in a directory")).map_err(error)?;
        let mut file = fs::OpenOptions::new().read(true).append(true).create(true).open(&part).map_err(error)?;
        let mut buffer = vec![0; 1 << 20];
        let (mut hash, mut size) = (Sha256::new(), 0);
        loop {
            let n = file.read(&mut buffer).map_err(error)?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
            size += n as u64;
        }
        if size < self.bytes {
            let response = ureq::get(url).header("range", format!("bytes={size}-{}", self.bytes - 1)).call().map_err(|e| e.to_string())?;
            if size > 0 && response.status() != 206 {
                // The server sends the whole file.
                file.set_len(0).map_err(error)?;
                (hash, size) = (Sha256::new(), 0);
            }
            let mut body = response.into_body().into_reader().take(self.bytes - size);
            loop {
                let n = body.read(&mut buffer).map_err(error)?;
                if n == 0 {
                    break;
                }
                file.write_all(&buffer[..n]).map_err(error)?;
                hash.update(&buffer[..n]);
                size += n as u64;
                if !progress(size) {
                    return Err(tr("The download was stopped."));
                }
            }
        }
        if size < self.bytes {
            return Err(tr("The download was interrupted. Start it again to continue."));
        }
        let hash: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if hash != self.sha256 {
            fs::remove_file(&part).map_err(error)?;
            return Err(tr("The downloaded file is damaged. Try again."));
        }
        file.sync_all().map_err(error)?;
        fs::rename(part, path).map_err(error)
    }
}

/// Passed to `sorime-local` as a line of JSON on its standard input, not as an argument: other users
/// can read arguments, and these have the words of the user.
#[derive(Debug, Serialize, Deserialize)]
pub struct Job {
    pub model: PathBuf,
    /// ISO 639 codes. The language is detected unless there is exactly one.
    pub languages: Vec<String>,
    pub words: Vec<String>,
    pub prompt: Option<String>,
    /// Without filler words.
    pub clean: bool,
    pub interim: bool,
    pub silence_ms: usize,
    pub interval_ms: u64,
    /// `gpu`, `cpu` or None for the best one.
    pub device: Option<String>,
}

impl Job {
    pub fn new(session: &Session) -> Result<Self, String> {
        let path = match model(&session.model) {
            Some(model) if model.is_downloaded() => model.path(),
            Some(_) => return Err(tr("The model is not downloaded yet. Download it in Sorime Settings.")),
            None => PathBuf::from(&session.model),
        };
        if !path.is_file() {
            return Err(trf("There is no model file {}", path.display()));
        }
        Ok(Self {
            model: path,
            languages: session.base_languages().into_iter().map(Into::into).collect(),
            words: session.words.clone(),
            prompt: session.text("prompt").map(Into::into),
            clean: session.flag("clean"),
            interim: session.interim,
            silence_ms: session.integer("silence_ms").unwrap_or(700) as usize,
            interval_ms: session.integer("interval_ms").unwrap_or(500) as u64,
            device: session.text("device").map(Into::into),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        thread,
    };

    /// Serves `hello world` in answer to one request, honoring its range.
    fn server() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/f", listener.local_addr().unwrap());
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let lines = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok);
            let head: Vec<_> = lines.take_while(|l| !l.is_empty()).collect();
            let start = head.iter().find_map(|l| l.to_lowercase().strip_prefix("range: bytes=")?.split_once('-')?.0.parse().ok());
            let body = &"hello world"[start.unwrap_or(0)..];
            write!(stream, "HTTP/1.1 206 Partial Content\r\ncontent-length: {}\r\n\r\n{body}", body.len()).unwrap();
        });
        url
    }

    #[test]
    fn download_continues_and_checks() {
        let dir = env::temp_dir().join(format!("sorime-models-{}", std::process::id()));
        let path = dir.join("m.gguf");
        let sha256 = "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9";
        let model = Model { id: "", url: "", file: "", bytes: 11, sha256 };
        assert!(model.download_from(&server(), &path, |_| false).is_err(), "stopped by the user");
        fs::write(path.with_extension("part"), "hello ").unwrap();
        let mut sizes = Vec::new();
        model.download_from(&server(), &path, |n| (sizes.push(n), true).1).unwrap();
        assert_eq!((fs::read_to_string(&path).unwrap().as_str(), sizes.last()), ("hello world", Some(&11)));

        fs::write(path.with_extension("part"), "jello ").unwrap();
        assert!(model.download_from(&server(), &path, |_| true).is_err());
        assert!(!path.with_extension("part").exists(), "a damaged file must not be continued");

        let sha256 = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        let start = Model { id: "", url: "", file: "", bytes: 5, sha256 };
        start.download_from(&server(), &path, |_| true).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "hello", "a server without ranges sends more");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn inv02_every_training_language_has_its_own_files() {
        for language in crate::sentences::languages() {
            let files = training(language);
            let names: std::collections::HashSet<_> = files.iter().map(|m| m.path().with_extension("part")).collect();
            assert_eq!(names.len(), files.len(), "{language}: two downloads with the same name");
            assert!(files.iter().all(|m| m.bytes > 0 && m.sha256.len() == 64));
        }
        assert!(training("tlh").is_empty());
    }
}
