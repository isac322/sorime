//! Wake words: their files, and what the programs that train, find and show them tell each other.
//!
//! Each wake word has a directory with `word.toml`, the recordings of the user, and after the training a model
//! and `trained.toml`. `Said` names the directories of the recordings. `trained.toml` names the model and is
//! written last, so that a word is either trained or not, and a new training replaces the old model in one step.
use crate::models;
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// Samples per second of everything about wake words.
pub const RATE: u32 = 16000;

/// Where `sorime-wake` shows its state on the session bus.
pub const BUS_NAME: &str = "io.github.isac322.Sorime.Wake";
pub const BUS_PATH: &str = "/io/github/isac322/Sorime/Wake";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Word {
    /// As the user writes it.
    pub text: String,
    /// BCP-47 code of the language in which it is spoken.
    pub language: String,
}

/// What the user says in a recording.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Said {
    Word,
    /// Similar words, and sentences.
    Other,
    /// What he says all day. Words from before this was asked for have none.
    Talk,
}

impl Said {
    /// In the order in which they are recorded.
    pub const ALL: [Self; 3] = [Self::Word, Self::Other, Self::Talk];

    pub fn directory(self) -> &'static str {
        match self {
            Self::Word => "recordings",
            Self::Other => "others",
            Self::Talk => "talk",
        }
    }
}

/// How well a trained word was found in recordings that the training did not use.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Measured {
    /// Recordings of the word, each also quiet, in a room and with noise and talk: found, and all.
    pub own_found: u32,
    pub own_total: u32,
    /// The same for recordings of something else that set the detector off.
    pub others_found: u32,
    pub others_total: u32,
    /// The same for everyday talk of the user, whole and in pieces as short as a word.
    pub talk_found: u32,
    pub talk_total: u32,
    pub false_alarms: u32,
    /// Hours of other speech, music and noise in which the false alarms were counted.
    pub hours: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trained {
    /// File name in the directory of the word.
    pub model: String,
    /// Lowest score of the model that counts as the word.
    pub threshold: f32,
    pub measured: Measured,
}

/// A directory of a wake word.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub dir: PathBuf,
    pub word: Word,
    pub trained: Option<Trained>,
}

pub fn dir() -> PathBuf {
    models::data_dir().join("wake")
}

/// Replaces the file in one step.
fn write(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let new = path.with_extension("new");
    fs::write(&new, toml::to_string(value).map_err(io::Error::other)?)?;
    fs::rename(new, path)
}

fn read<T: for<'a> Deserialize<'a>>(path: &Path) -> io::Result<T> {
    toml::from_str(&fs::read_to_string(path)?).map_err(io::Error::other)
}

impl Entry {
    /// Adds a word to those in `root`. The id says nothing about the word, because it appears in process arguments.
    pub fn create(root: &Path, word: Word) -> io::Result<Self> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let id = format!("{:x}", now.as_nanos());
        let dir = root.join(&id);
        fs::create_dir_all(dir.join("recordings"))?;
        write(&dir.join("word.toml"), &word)?;
        Ok(Self { id, dir, word, trained: None })
    }

    pub fn load(root: &Path, id: &str) -> io::Result<Self> {
        if id.is_empty() || !id.chars().all(char::is_alphanumeric) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let dir = root.join(id);
        let word = read(&dir.join("word.toml"))?;
        let trained = match read::<Trained>(&dir.join("trained.toml")) {
            Ok(t) => Some(t).filter(|t| dir.join(&t.model).is_file()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        Ok(Self { id: id.to_owned(), dir, word, trained })
    }

    /// All words, oldest first. A directory that cannot be read is left out and stays as it is.
    pub fn all(root: &Path) -> Vec<Self> {
        let names = fs::read_dir(root).into_iter().flatten().flatten();
        let mut ids: Vec<String> = names.filter_map(|e| e.file_name().into_string().ok()).collect();
        ids.sort();
        ids.iter().filter_map(|id| Self::load(root, id).ok()).collect()
    }

    /// Oldest first.
    pub fn recordings(&self, said: Said) -> Vec<PathBuf> {
        let files = fs::read_dir(self.dir.join(said.directory())).into_iter().flatten().flatten();
        let mut files: Vec<_> = files.map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "wav")).collect();
        files.sort();
        files
    }

    pub fn model(&self) -> Option<PathBuf> {
        Some(self.dir.join(&self.trained.as_ref()?.model))
    }

    /// Puts a finished model into use. It has to be in the directory of the word already.
    pub fn finish(&mut self, trained: Trained) -> io::Result<()> {
        let old = self.model();
        write(&self.dir.join("trained.toml"), &trained)?;
        self.trained = Some(trained);
        match old.filter(|o| Some(o) != self.model().as_ref()) {
            Some(old) => fs::remove_file(old),
            None => Ok(()),
        }
    }

    /// Removes the word with its recordings and its model.
    pub fn remove(self) -> io::Result<()> {
        fs::remove_dir_all(self.dir)
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Only before the first training.
    Download,
    Train,
    Measure,
}

/// A line of JSON on the standard output of `sorime-train`, which gets the id of the word as its argument.
/// It stops at SIGTERM, and goes on where it stopped when it is started again.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "event")]
pub enum Progress {
    Step { stage: Stage, done: u64, total: u64, seconds_left: Option<u64> },
    Finished,
    /// The message is translated and says what the user can do.
    Failed { message: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inv08_a_new_training_replaces_the_old_model_and_keeps_the_recordings() {
        let root = std::env::temp_dir().join(format!("sorime-wake-{}", std::process::id()));
        let word = Word { text: "ひらけ、ごま!".into(), language: "ja".into() };
        let mut entry = Entry::create(&root, word).unwrap();
        fs::write(entry.dir.join("recordings/000.wav"), "voice").unwrap();
        let trained = |model: &str| Trained { model: model.into(), threshold: 0.3, measured: Measured::default() };

        fs::write(entry.dir.join("a.onnx"), "a").unwrap();
        entry.finish(trained("a.onnx")).unwrap();
        // A training that was stopped leaves the old model in use.
        fs::write(entry.dir.join("b.onnx"), "b").unwrap();
        assert_eq!(Entry::load(&root, &entry.id).unwrap().model(), Some(entry.dir.join("a.onnx")));
        entry.finish(trained("b.onnx")).unwrap();
        assert!(!entry.dir.join("a.onnx").exists());
        assert_eq!(Entry::all(&root), [entry.clone()]);
        assert_eq!(entry.recordings(Said::Word).len(), 1);

        assert!(Entry::load(&root, "../other").is_err(), "stays below its directory");
        entry.remove().unwrap();
        assert!(Entry::all(&root).is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn inv08_a_word_that_an_older_version_trained_stays_in_use() {
        let old = "model = \"a.onnx\"\nthreshold = 0.3\nmargin = -7.7\n[measured]\nown_found = 50\nown_total = 50\n";
        let trained: Trained = toml::from_str(old).unwrap();
        assert_eq!((trained.measured.own_found, trained.measured.talk_total), (50, 0));
    }
}
