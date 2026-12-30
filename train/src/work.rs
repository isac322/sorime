//! The files of an unfinished training, in the directory of its word.
use sorime::wake::{Entry, Said};
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::PathBuf,
    time::UNIX_EPOCH,
};

pub struct Work {
    dir: PathBuf,
}

impl Work {
    /// What was learned from other recordings is of no use and is removed.
    pub fn open(entry: &Entry) -> io::Result<Self> {
        let work = Self { dir: entry.dir.join("work") };
        let mut hash = DefaultHasher::new();
        for recordings in Said::ALL.map(|said| entry.recordings(said)) {
            recordings.len().hash(&mut hash);
            for path in recordings {
                let about = fs::metadata(&path)?;
                (path.file_name(), about.len(), about.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default()).hash(&mut hash);
            }
        }
        let (now, path) = (hash.finish().to_string(), work.dir.join("recordings"));
        if work.dir.exists() && fs::read_to_string(&path).unwrap_or_default() != now {
            fs::remove_dir_all(&work.dir)?;
        }
        fs::create_dir_all(&work.dir)?;
        fs::write(path, now)?;
        Ok(work)
    }

    /// The training so far.
    pub fn learned(&self) -> PathBuf {
        self.dir.join("learned")
    }

    /// The model before it is measured.
    pub fn model(&self) -> PathBuf {
        self.dir.join("model.onnx")
    }

    pub fn remove(self) -> io::Result<()> {
        fs::remove_dir_all(self.dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sorime::wake::Word;

    #[test]
    fn unfinished_work_is_kept_only_while_it_fits() {
        let root = std::env::temp_dir().join(format!("sorime-work-{}", std::process::id()));
        let entry = Entry::create(&root, Word { text: "open sesame".into(), language: "en".into() }).unwrap();
        fs::write(Work::open(&entry).unwrap().learned(), "values").unwrap();
        assert!(Work::open(&entry).unwrap().learned().exists());
        for directory in Said::ALL.map(Said::directory) {
            fs::create_dir_all(entry.dir.join(directory)).unwrap();
            fs::write(entry.dir.join(directory).join("000.wav"), "voice").unwrap();
            let work = Work::open(&entry).unwrap();
            assert!(!work.learned().exists(), "a new recording in {directory} needs a new training");
            fs::write(work.learned(), "values").unwrap();
        }
        fs::remove_dir_all(root).unwrap();
    }
}
