use crate::MeetingApp;
use serde::Deserialize;
use std::path::PathBuf;

/// User settings. Every field is optional in the file.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// A leading `~/` means the home folder.
    pub meetings_dir: PathBuf,
    /// In order of preference, when several use the microphone at once.
    pub meeting_apps: Vec<MeetingApp>,
    pub speech_models: SpeechModels,
}

/// A file in a Hugging Face repository.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelFile {
    pub repo: String,
    pub file: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SpeechModels {
    /// English and Russian; also detects the language.
    pub general: ModelFile,
    pub hebrew: ModelFile,
    /// Finds the parts of a track that contain speech.
    pub detector: ModelFile,
}

impl Default for SpeechModels {
    fn default() -> Self {
        let model = |repo: &str, file: &str| ModelFile { repo: repo.into(), file: file.into() };
        Self {
            general: model("ggerganov/whisper.cpp", "ggml-large-v3-turbo-q8_0.bin"),
            hebrew: model("ivrit-ai/whisper-large-v3-turbo-ggml", "ggml-model.bin"),
            detector: model("ggml-org/whisper-vad", "ggml-silero-v6.2.0.bin"),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        let app =
            |name: &str, bundle_prefix: &str| MeetingApp { name: name.into(), bundle_prefix: bundle_prefix.into() };
        Self {
            meetings_dir: "~/Meetings".into(),
            meeting_apps: vec![
                app("Zoom", "us.zoom."),
                app("Teams", "com.microsoft.teams"),
                app("Slack", "com.tinyspeck.slackmacgap"),
                app("WhatsApp", "net.whatsapp.WhatsApp"),
                app("Telegram", "com.tdesktop.Telegram"),
                app("Chrome", "com.google.Chrome"),
            ],
            speech_models: SpeechModels::default(),
        }
    }
}
