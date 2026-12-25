//! Files of the local models, and the task of the `sorime-local` process.

use crate::{
    catalog::{COHERE, COHERE_NANO, QWEN, WHISPER},
    config::Session,
    i18n::{tr, trf},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    env, fs, io,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub struct Model {
    pub id: &'static str,
    repository: &'static str,
    file: &'static str,
    pub bytes: u64,
    sha256: &'static str,
}

/// GGUF files for transcribe.cpp, under the Apache 2.0 or MIT license.
pub static MODELS: &[Model] = &[
    Model {
        id: COHERE,
        repository: "handy-computer/cohere-transcribe-2.0-gguf",
        file: "cohere-transcribe-2.0-Q8_0.gguf",
        bytes: 2_352_361_856,
        sha256: "5541edf296d1c2eac72aa299d653ad750dc1161c8986e1a3df560c3f1507d9ca",
    },
    Model {
        id: COHERE_NANO,
        repository: "handy-computer/cohere-transcribe-2.0-nano-gguf",
        file: "cohere-transcribe-2.0-nano-Q8_0.gguf",
        bytes: 527_797_280,
        sha256: "2afb16bce03e75f2c25aefc3dbc0eaba8734a98a6ddb3bba50147d6b6fcbcd89",
    },
    Model {
        id: QWEN,
        repository: "handy-computer/Qwen3-ASR-1.7B-gguf",
        file: "Qwen3-ASR-1.7B-Q8_0.gguf",
        bytes: 2_185_030_624,
        sha256: "9a0d81792dfea2d5f278b8a63deb3ea6e02139ce42c2301f32ea19c4f77526b7",
    },
    Model {
        id: WHISPER,
        repository: "handy-computer/whisper-large-v3-turbo-gguf",
        file: "whisper-large-v3-turbo-Q8_0.gguf",
        bytes: 886_381_728,
        sha256: "257aa7ec9121c22c167d5e2c49e3e76b4ba0e6e27ebc13074eba0a80f8190220",
    },
];

pub fn model(id: &str) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.id == id)
}

fn dir() -> PathBuf {
    let data = env::var_os("XDG_DATA_HOME").filter(|d| !d.is_empty()).map(PathBuf::from);
    data.unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".local/share")).join("sorime/models")
}

impl Model {
    pub fn path(&self) -> PathBuf {
        dir().join(self.file)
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
        let url = format!("https://huggingface.co/{}/resolve/main/{}", self.repository, self.file);
        self.download_from(&url, &self.path(), progress)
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
            let response = ureq::get(url).header("range", format!("bytes={size}-")).call().map_err(|e| e.to_string())?;
            if size > 0 && response.status() != 206 {
                // The server sends the whole file.
                file.set_len(0).map_err(error)?;
                (hash, size) = (Sha256::new(), 0);
            }
            let mut body = response.into_body().into_reader();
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
            let start = head.iter().find_map(|l| l.to_lowercase().strip_prefix("range: bytes=")?.strip_suffix('-')?.parse().ok());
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
        let model = Model { id: "", repository: "", file: "", bytes: 11, sha256 };
        assert!(model.download_from(&server(), &path, |_| false).is_err(), "stopped by the user");
        fs::write(path.with_extension("part"), "hello ").unwrap();
        let mut sizes = Vec::new();
        model.download_from(&server(), &path, |n| (sizes.push(n), true).1).unwrap();
        assert_eq!((fs::read_to_string(&path).unwrap().as_str(), sizes.last()), ("hello world", Some(&11)));

        fs::write(path.with_extension("part"), "jello ").unwrap();
        assert!(model.download_from(&server(), &path, |_| true).is_err());
        assert!(!path.with_extension("part").exists(), "a damaged file must not be continued");
        fs::remove_dir_all(dir).unwrap();
    }
}
