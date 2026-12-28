//! THROWAWAY prototype. Transcribes 16 kHz mono WAV files with one model and
//! prints one JSON line per file, so models can be scored against each other.
//!
//! usage: model-quality-prototype MODEL LANGUAGE|auto FILE.wav...
//! With VAD=<silero model file>, only detected speech is transcribed. whisper.cpp's own
//! `enable_vad` does nothing here: whisper-rs calls whisper_full_with_state, which ignores it.

use anyhow::{Context, Result, ensure};
use std::{ops::Range, time::Instant};
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState,
    WhisperVadContext, WhisperVadContextParams, WhisperVadParams,
};

const RATE: usize = 16_000;
const THREADS: i32 = 6;
const LANGUAGES: [&str; 3] = ["en", "ru", "he"];
/// Whisper sees 30 s at a time; staying under it keeps each chunk to one pass.
const MAX_CHUNK: usize = 28 * RATE;

/// Tuning knob from the environment, in milliseconds.
fn knob(name: &str, default: usize) -> usize {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [model, language, files @ ..] = args.as_slice() else {
        anyhow::bail!("usage: MODEL LANGUAGE|auto FILE.wav...");
    };
    whisper_rs::install_logging_hooks(); // silences whisper.cpp's own output
    let mut vad = match std::env::var("VAD") {
        Ok(path) => Some(WhisperVadContext::new(&path, WhisperVadContextParams::default())?),
        Err(_) => None,
    };
    let context = WhisperContext::new_with_params(model, WhisperContextParameters::default())?;
    let mut state = context.create_state()?;

    for file in files {
        let samples = level(&read(file)?);
        let started = Instant::now();
        let chunks = match &mut vad {
            Some(vad) => speech_chunks(vad, &samples)?,
            None => vec![0..samples.len()],
        };
        let language = match language.as_str() {
            "auto" => detect_language(&mut state, &samples, &chunks)?,
            fixed => fixed,
        };
        let mut segments = Vec::new();
        for chunk in &chunks {
            let mut params = FullParams::new(SamplingStrategy::BeamSearch { beam_size: 5, patience: -1.0 });
            params.set_language(Some(language));
            params.set_n_threads(THREADS);
            params.set_print_progress(false);
            state.full(params, &samples[chunk.clone()])?;
            let offset = chunk.start as f64 / RATE as f64;
            for segment in state.as_iter() {
                segments.push(serde_json::json!({
                    "from": offset + segment.start_timestamp() as f64 / 100.0,
                    "to": offset + segment.end_timestamp() as f64 / 100.0,
                    "text": segment.to_str_lossy()?.trim(),
                }));
            }
        }
        println!(
            "{}",
            serde_json::json!({
                "file": file,
                "language": language,
                "audio_seconds": samples.len() as f64 / RATE as f64,
                "seconds": started.elapsed().as_secs_f64(),
                "chunks": chunks.len(),
                "segments": segments,
            })
        );
    }
    Ok(())
}

fn speech_chunks(vad: &mut WhisperVadContext, samples: &[f32]) -> Result<Vec<Range<usize>>> {
    let mut params = WhisperVadParams::new();
    params.set_speech_pad(knob("PAD", 200) as i32);
    params.set_max_speech_duration(28.0);
    let found = vad.segments_from_samples(params, samples)?;
    // Shorter pauses do not split a chunk, so Whisper keeps the context of a sentence.
    let merge_gap = knob("GAP", 2000) * RATE / 1000;
    let mut chunks: Vec<Range<usize>> = Vec::new();
    for i in 0..found.num_segments() {
        let segment = found.get_segment(i).context("segment out of range")?;
        let at = |centiseconds: f32| ((centiseconds as f64 / 100.0 * RATE as f64) as usize).min(samples.len());
        let (start, end) = (at(segment.start), at(segment.end));
        match chunks.last_mut() {
            Some(last) if start.saturating_sub(last.end) < merge_gap && end - last.start <= MAX_CHUNK => last.end = end,
            _ => chunks.push(start..end),
        }
    }
    Ok(chunks)
}

/// Judges the first 30 s of actual speech, and only among the languages we support.
fn detect_language(state: &mut WhisperState, samples: &[f32], chunks: &[Range<usize>]) -> Result<&'static str> {
    let speech: Vec<f32> = chunks.iter().flat_map(|c| &samples[c.clone()]).copied().take(30 * RATE).collect();
    if speech.is_empty() {
        return Ok(LANGUAGES[0]);
    }
    state.pcm_to_mel(&speech, THREADS as usize)?;
    let (_, probabilities) = state.lang_detect(0, THREADS as usize)?;
    let score = |l: &str| whisper_rs::get_lang_id(l).map_or(0.0, |id| probabilities[id as usize]);
    Ok(LANGUAGES.into_iter().max_by(|a, b| score(a).total_cmp(&score(b))).unwrap())
}

/// Evens out loudness, so a distant speaker is not lost next to a close one.
/// The gain follows the average level of the surrounding 3 s.
fn level(samples: &[f32]) -> Vec<f32> {
    const BLOCK: usize = RATE / 10;
    const REACH: usize = 15; // blocks on each side
    const TARGET: f32 = 0.05;
    const MAX_GAIN: f32 = 150.0;
    let power: Vec<f32> = samples.chunks(BLOCK).map(|b| b.iter().map(|s| s * s).sum::<f32>() / b.len() as f32).collect();
    let gains: Vec<f32> = (0..power.len())
        .map(|i| {
            let near = &power[i.saturating_sub(REACH)..(i + REACH + 1).min(power.len())];
            let rms = (near.iter().sum::<f32>() / near.len() as f32).sqrt();
            (TARGET / rms.max(1e-6)).min(MAX_GAIN)
        })
        .collect();
    samples
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let (block, part) = (i / BLOCK, (i % BLOCK) as f32 / BLOCK as f32);
            let next = gains[(block + 1).min(gains.len() - 1)];
            (s * (gains[block] * (1.0 - part) + next * part)).clamp(-1.0, 1.0)
        })
        .collect()
}

fn read(path: &str) -> Result<Vec<f32>> {
    let mut reader = hound::WavReader::open(path).with_context(|| path.to_string())?;
    let spec = reader.spec();
    ensure!(
        spec.sample_rate == 16_000 && spec.channels == 1 && spec.bits_per_sample == 16,
        "{path}: need 16 kHz mono 16-bit"
    );
    reader.samples::<i16>().map(|s| Ok(s? as f32 / 32768.0)).collect()
}
