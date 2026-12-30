use super::audio::{self, RATE};
use crate::models;
use anyhow::{Context, Result, anyhow, ensure};
use parakeet_rs::{
    ExecutionConfig, ort,
    sortformer::{DiarizationConfig, Sortformer},
};
use std::{
    cell::OnceCell,
    fmt::Display,
    path::{Path, PathBuf},
};
use voice_to_text_core::{ModelFile, SpeakerSeparator, Turn};

const THREADS: usize = 6;

/// Runs NVIDIA's Nemotron 3 Diarization, which knows up to eight voices, through ONNX Runtime.
pub struct Nemotron {
    model: ModelFile,
    /// Can be started only once per process.
    runtime: OnceCell<ort::environment::Environment>,
}

impl Nemotron {
    pub fn new(model: ModelFile) -> Self {
        Self { model, runtime: OnceCell::new() }
    }

    fn runtime(&self) -> Result<ort::environment::Environment> {
        if let Some(runtime) = self.runtime.get() {
            return Ok(runtime.clone());
        }
        let library = library()?;
        let failed = |error: &dyn Display| anyhow!("cannot start {}: {error}", library.display());
        let runtime = ort::init_from(&library).map_err(|e| failed(&e))?.build().map_err(|e| failed(&e))?;
        Ok(self.runtime.get_or_init(|| runtime).clone())
    }
}

impl SpeakerSeparator for Nemotron {
    fn separate(&self, track: &Path) -> Result<Vec<Turn>> {
        let file = models::locate(&self.model)?;
        let samples = audio::load(track)?;
        if samples.is_empty() {
            return Ok(vec![]);
        }
        let execution = ExecutionConfig::new().with_environment(self.runtime()?).with_intra_threads(THREADS);
        let mut model = Sortformer::with_config(&file, Some(execution), DiarizationConfig::default())
            .with_context(|| format!("cannot load the speaker model {}", file.display()))?;
        let segments = model.diarize(samples, RATE as u32, 1)?;
        let seconds = |sample| sample as f64 / RATE as f64;
        Ok(segments
            .into_iter()
            .map(|s| Turn { from: seconds(s.start), to: seconds(s.end), voice: s.speaker_id })
            .collect())
    }
}

/// ONNX Runtime from the app bundle, or for development the one in `ORT_DYLIB_PATH`.
fn library() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("ORT_DYLIB_PATH") {
        return Ok(path.into());
    }
    let program = std::env::current_exe()?.canonicalize()?;
    let contents = program.parent().and_then(Path::parent).context("not inside the app")?;
    let library = contents.join("Frameworks/libonnxruntime.dylib");
    ensure!(library.exists(), "ONNX Runtime is missing. Build the app with scripts/bundle.sh");
    Ok(library)
}
