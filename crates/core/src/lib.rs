//! Domain and use cases. No macOS, file system or model code belongs here.

mod conditions;
mod config;
mod detection;
mod language;
mod meeting;
mod ports;
mod recording;
mod resample;
mod speakers;
mod summarizing;
mod summary;
mod transcribing;
mod transcript;

pub use conditions::{Conditions, Obstacle};
pub use config::{Config, ModelFile, SpeechModels};
pub use detection::{MeetingDetector, Suggestion};
pub use language::Language;
pub use meeting::{Meeting, MeetingApp, MeetingStatus, Source, choose_source};
pub use ports::{
    AudioCapture, AudioProcess, CaptureStream, Clock, Frame, MeetingLibrary, MeetingStore, SpeakerSeparator,
    SpeechRecognizer, Summarizer, TrackFiles, TrackWriter,
};
pub use recording::{RecordingStatus, SAMPLE_RATE, record_meeting};
pub use speakers::{Turn, changes};
pub use summarizing::{DEFAULT_PROMPT, summarize_meeting};
pub use summary::{ActionItem, Note, Notes, Summary};
pub use transcribing::{RecognizedSpeech, transcribe_meeting};
pub use transcript::{Line, Segment, Speaker, Transcript};
