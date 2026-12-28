//! Reads the downloaded recordings and those of the user, as mono sound with `RATE`.
use crate::resample::resample;
use parquet::{
    file::{reader::FileReader, serialized_reader::SerializedFileReader},
    record::RowAccessor,
};
use rand::{RngExt, rngs::StdRng};
use rayon::prelude::*;
use sorime::{
    models::{Model, Speech},
    reading, vad,
    wake::{RATE, Word},
};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{Cursor, Read},
    path::Path,
};
use symphonia::{
    core::{
        errors::Error,
        formats::{TrackType, probe::Hint},
        io::MediaSourceStream,
    },
    default::{get_codecs, get_probe},
};

pub const SECOND: usize = RATE as usize;

/// None for a file that cannot be read.
pub fn decode(bytes: Vec<u8>) -> Option<Vec<f32>> {
    let source = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let mut format = get_probe().probe(&Hint::new(), source, Default::default(), Default::default()).ok()?;
    let track = format.default_track(TrackType::Audio)?;
    let codec = track.codec_params.as_ref()?.audio()?.clone();
    let mut decoder = get_codecs().make_audio_decoder(&codec, &Default::default()).ok()?;
    let (mut mono, mut piece, mut rate) = (Vec::new(), Vec::<f32>::new(), RATE);
    while let Ok(Some(packet)) = format.next_packet() {
        match decoder.decode(&packet) {
            Ok(sound) => {
                rate = sound.spec().rate();
                sound.copy_to_vec_interleaved(&mut piece);
                mono.extend_from_slice(&piece);
            }
            Err(Error::DecodeError(_)) => {}
            Err(_) => break,
        }
    }
    Some(resample(&mono, rate, RATE))
}

/// A recording of the user, as the settings window stores it: 16-bit samples after a header of 44 bytes.
pub fn read(path: &Path) -> Option<Vec<f32>> {
    Some(vad::samples(fs::read(path).ok()?.get(44..)?).map(|s| f32::from(s) / 32768.0).collect())
}

/// 16-bit samples need half of the memory.
pub fn to_i16(sound: &[f32]) -> Vec<i16> {
    sound.iter().map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i16).collect()
}

pub fn to_f32(sound: &[i16]) -> Vec<f32> {
    sound.iter().map(|s| f32::from(*s) / 32767.0).collect()
}

pub fn peak(sound: &[f32]) -> f32 {
    sound.iter().fold(0.0, |p, s| p.max(s.abs()))
}

/// The files of an archive. It may end in the middle of one, because only its start is downloaded.
fn files(archive: &Model) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut archive = tar::Archive::new(File::open(archive.path()).map_err(|e| e.to_string())?);
    let entries = archive.entries().map_err(|e| e.to_string())?;
    let read = |entry: std::io::Result<tar::Entry<File>>| {
        let mut entry = entry.ok()?;
        let name = entry.path().ok()?.file_name()?.to_str()?.to_owned();
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 == entry.size()).then_some((name, bytes))
    };
    Ok(entries.map_while(read).filter(|(_, bytes)| !bytes.is_empty()).collect())
}

/// What is said, by file name.
fn texts(table: &Model) -> Result<HashMap<String, String>, String> {
    let table = fs::read_to_string(table.path()).map_err(|e| e.to_string())?;
    let mut rows = table.lines().map(|row| row.split('\t').collect::<Vec<_>>());
    let head = rows.next().unwrap_or_default();
    let column = |name| head.iter().position(|h| *h == name).ok_or("unknown table of recordings");
    let (path, text) = (column("path")?, column("sentence")?);
    Ok(rows.filter_map(|r| Some(((*r.get(path)?).to_owned(), (*r.get(text)?).to_owned()))).collect())
}

/// What people said, each recording on its own.
pub fn utterances(archive: &Model) -> Result<Vec<Vec<i16>>, String> {
    Ok(files(archive)?.into_par_iter().filter_map(|(_, bytes)| Some(to_i16(&decode(bytes)?))).collect())
}

/// The recordings in which nobody says the word.
pub fn utterances_without(speech: &Speech, word: &Word) -> Result<Vec<Vec<i16>>, String> {
    let texts = texts(&speech.texts)?;
    let mut files = files(&speech.sound)?;
    files.retain(|(name, _)| texts.get(name).is_some_and(|text| !reading::contains(text, word)));
    Ok(files.into_par_iter().filter_map(|(_, bytes)| Some(to_i16(&decode(bytes)?))).collect())
}

/// Everyday sounds, all equally loud and quiet enough that no peak is cut.
pub fn noises(table: &Model) -> Result<Vec<Vec<i16>>, String> {
    let reader = SerializedFileReader::new(File::open(table.path()).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let mut encoded = Vec::new();
    for row in reader.get_row_iter(None).map_err(|e| e.to_string())? {
        let sound = row.and_then(|row| Ok(row.get_group(0)?.get_bytes(0)?.data().to_vec()));
        encoded.push(sound.map_err(|e| e.to_string())?);
    }
    let loud = encoded.into_par_iter().filter_map(|bytes| {
        let mut sound = decode(bytes)?;
        let rms = power(&sound).sqrt();
        sound.iter_mut().for_each(|s| *s *= 0.02 / rms);
        (rms > 1e-5).then(|| to_i16(&sound))
    });
    Ok(loud.collect())
}

pub fn power(sound: &[f32]) -> f32 {
    sound.iter().map(|s| s * s).sum::<f32>() / sound.len().max(1) as f32
}

/// Sound from which pieces are taken anywhere.
pub struct Pool(pub Vec<i16>);

impl Pool {
    pub fn piece(&self, rng: &mut StdRng, length: usize) -> &[i16] {
        let start = rng.random_range(0..=self.0.len() - length);
        &self.0[start..start + length]
    }
}
