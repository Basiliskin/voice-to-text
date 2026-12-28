//! Domain and use cases. No macOS, file system or model code belongs here.

mod config;
mod meeting;
mod ports;
mod recording;
mod resample;

pub use config::Config;
pub use meeting::{Meeting, MeetingApp, MeetingStatus, Source, choose_source};
pub use ports::{AudioCapture, AudioProcess, CaptureStream, Clock, Frame, MeetingStore, TrackWriter};
pub use recording::{RecordingStatus, SAMPLE_RATE, record_meeting};
