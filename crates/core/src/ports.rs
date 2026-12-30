//! What the use cases need from the outside world.

use crate::{Language, Meeting, Notes, RecognizedSpeech, Source, Summary, Transcript, Turn};
use anyhow::Result;
use jiff::ZonedDateTime;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

/// One moment of both tracks. Keeping them together keeps them in sync.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Frame {
    pub me: f32,
    pub others: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioProcess {
    pub bundle_id: String,
    pub uses_microphone: bool,
}

pub trait AudioCapture {
    fn processes(&self) -> Result<Vec<AudioProcess>>;
    fn open(&self, source: &Source) -> Result<Box<dyn CaptureStream>>;
}

pub trait CaptureStream {
    fn sample_rate(&self) -> f64;
    /// Appends everything captured since the last call. Never waits.
    fn read(&mut self, into: &mut Vec<Frame>);
    /// Follows changes such as a new helper process of the Meeting App. Called about
    /// once a second. `false` means the stream is no longer right, for example because
    /// another microphone was selected, and must be opened again.
    fn refresh(&mut self) -> bool;
}

pub trait MeetingStore {
    /// Creates the Meeting's folder and its empty tracks.
    fn create(&self, meeting: &Meeting) -> Result<(PathBuf, Box<dyn TrackWriter>)>;
    fn save(&self, folder: &Path, meeting: &Meeting) -> Result<()>;
}

pub trait TrackWriter {
    fn write(&mut self, frames: &[Frame]) -> Result<()>;
    /// After this, everything written so far survives a crash of the app.
    fn flush(&mut self) -> Result<()>;
}

pub trait Clock {
    fn today(&self) -> ZonedDateTime;
    /// Time since some fixed moment, not counting time the Mac was asleep.
    fn elapsed(&self) -> Duration;
    fn sleep(&self, duration: Duration);
}

/// Finished recordings and what was made from them.
pub trait MeetingLibrary {
    fn load(&self, folder: &Path) -> Result<Meeting>;
    fn tracks(&self, folder: &Path) -> TrackFiles;
    fn save_transcript(&self, folder: &Path, transcript: &Transcript) -> Result<()>;
    /// As it is now, including corrections the user made by hand.
    fn transcript(&self, folder: &Path) -> Result<String>;
    fn save_summary(&self, folder: &Path, summary: &Summary) -> Result<()>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackFiles {
    pub me: PathBuf,
    pub others: PathBuf,
}

pub trait SpeechRecognizer {
    /// Detects the language when none is given. No line of the others crosses one of the
    /// `changes`, in seconds.
    fn recognize(&self, tracks: &TrackFiles, changes: &[f64], language: Option<Language>) -> Result<RecognizedSpeech>;
}

pub trait SpeakerSeparator {
    /// Finds when each voice on a track speaks. Voices may overlap.
    fn separate(&self, track: &Path) -> Result<Vec<Turn>>;
}

pub trait Summarizer {
    /// Takes notes on `text` as `instructions` say.
    fn summarize(&self, instructions: &str, text: &str) -> Result<Notes>;
}
