//! Turns recorded tracks into text.

mod audio;
mod nemotron;
mod whisper;

pub use nemotron::Nemotron;
pub use whisper::Whisper;
