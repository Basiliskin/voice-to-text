//! macOS and file system implementations of the interfaces in `core`.

mod audio;
mod clock;
mod config;
mod models;
mod speech;
mod store;

pub use audio::CoreAudio;
pub use clock::SystemClock;
pub use config::load_config;
pub use speech::Whisper;
pub use store::FileStore;
