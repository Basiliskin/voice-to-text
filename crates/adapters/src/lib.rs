//! macOS and file system implementations of the interfaces in `core`.

mod audio;
mod clock;
mod compression;
mod conditions;
mod config;
mod llama;
mod models;
mod speech;
mod store;

pub use audio::CoreAudio;
pub use clock::SystemClock;
pub use conditions::current_conditions;
pub use config::{load_config, load_prompt};
pub use llama::LlamaServer;
pub use speech::{Nemotron, Whisper};
pub use store::{FileStore, OldAudio};
