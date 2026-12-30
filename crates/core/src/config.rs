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
    /// Starts and stops recording from any app. Empty for none.
    pub hotkey: String,
    /// On battery below this, processing waits.
    pub min_battery_percent: u8,
    /// With less than this, processing waits. The summary model needs almost all of the default.
    pub min_free_memory_gb: f64,
    /// Older audio is offered for deletion.
    pub keep_audio_days: u32,
    pub speech_models: SpeechModels,
    pub summary_model: ModelFile,
    /// The program from llama.cpp that runs the summary model.
    pub llama_server: PathBuf,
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
    /// Tells the voices of the others apart.
    pub speakers: ModelFile,
}

fn model(repo: &str, file: &str) -> ModelFile {
    ModelFile { repo: repo.into(), file: file.into() }
}

impl Default for SpeechModels {
    fn default() -> Self {
        Self {
            general: model("ggerganov/whisper.cpp", "ggml-large-v3-turbo-q8_0.bin"),
            hebrew: model("ivrit-ai/whisper-large-v3-turbo-ggml", "ggml-model.bin"),
            detector: model("ggml-org/whisper-vad", "ggml-silero-v6.2.0.bin"),
            speakers: model("altunenes/parakeet-rs", "nemotron-3-diarization/nemotron3_diar_v3.onnx"),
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
            hotkey: "Ctrl+Alt+Cmd+R".into(),
            min_battery_percent: 30,
            min_free_memory_gb: 6.0,
            keep_audio_days: 90,
            speech_models: SpeechModels::default(),
            summary_model: model("unsloth/gemma-4-E4B-it-GGUF", "gemma-4-E4B-it-Q4_K_M.gguf"),
            // Apps started from Finder do not know Homebrew's folder, so the full path is needed.
            llama_server: "/opt/homebrew/bin/llama-server".into(),
        }
    }
}
