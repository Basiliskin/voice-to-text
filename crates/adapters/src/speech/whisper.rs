use super::audio::{self, RATE};
use crate::models;
use anyhow::{Context, Result};
use std::{ops::Range, path::Path};
use voice_to_text_core::{Language, RecognizedSpeech, Segment, SpeechModels, SpeechRecognizer, TrackFiles};
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState, WhisperVadContext,
    WhisperVadContextParams, WhisperVadParams,
};

const THREADS: i32 = 6;
/// Whisper listens to 30 s at a time; staying under it keeps a chunk to one pass.
const MAX_CHUNK: usize = 28 * RATE;
/// Shorter pauses do not split a chunk, so Whisper keeps the context of a sentence.
const MAX_PAUSE: usize = RATE;
/// Above this Whisper itself doubts that anyone spoke.
const NOT_SPEECH: f32 = 0.6;

/// Runs Whisper models through whisper.cpp.
pub struct Whisper {
    models: SpeechModels,
}

/// Samples of one track and where in it someone speaks.
struct Speech {
    samples: Vec<f32>,
    chunks: Vec<Range<usize>>,
}

impl Whisper {
    pub fn new(models: SpeechModels) -> Self {
        whisper_rs::install_logging_hooks(); // whisper.cpp prints a lot otherwise
        Self { models }
    }
}

impl SpeechRecognizer for Whisper {
    fn recognize(&self, tracks: &TrackFiles, changes: &[f64], language: Option<Language>) -> Result<RecognizedSpeech> {
        // All models are looked up first, so a missing one is reported before the long work.
        let general = models::locate(&self.models.general)?;
        let hebrew = models::locate(&self.models.hebrew)?;
        let detector = models::locate(&self.models.detector)?;

        let mut detector = WhisperVadContext::new(path(&detector)?, WhisperVadContextParams::default())?;
        let me = Speech::find(&mut detector, audio::load(&tracks.me)?, &[])?;
        let others = Speech::find(&mut detector, audio::load(&tracks.others)?, changes)?;

        let mut model = Model::load(&general)?;
        let language = match language {
            Some(language) => language,
            None => model.detect_language(&[&others, &me])?,
        };
        if language == Language::Hebrew {
            drop(model); // never two models in memory
            model = Model::load(&hebrew)?;
        }
        Ok(RecognizedSpeech {
            language,
            me: model.transcribe(&me, language)?,
            others: model.transcribe(&others, language)?,
        })
    }
}

impl Speech {
    fn find(detector: &mut WhisperVadContext, mut samples: Vec<f32>, changes: &[f64]) -> Result<Self> {
        if samples.is_empty() {
            return Ok(Self { samples, chunks: vec![] });
        }
        audio::level(&mut samples);
        let mut params = WhisperVadParams::new();
        params.set_speech_pad(200);
        params.set_max_speech_duration((MAX_CHUNK / RATE) as f32);
        let found = detector.segments_from_samples(params, &samples)?;
        let position = |centiseconds: f32| ((centiseconds as f64 / 100.0 * RATE as f64) as usize).min(samples.len());
        let spoken = (0..found.num_segments())
            .filter_map(|i| found.get_segment(i))
            .map(|segment| position(segment.start)..position(segment.end));
        let cuts: Vec<usize> = changes.iter().map(|seconds| (seconds * RATE as f64) as usize).collect();
        let chunks = join(spoken, &cuts);
        Ok(Self { samples, chunks })
    }
}

/// Joins stretches of speech separated by short pauses, up to the size of a chunk.
/// Never across one of the cuts, which are in order.
fn join(spoken: impl Iterator<Item = Range<usize>>, cuts: &[usize]) -> Vec<Range<usize>> {
    let mut chunks: Vec<Range<usize>> = Vec::new();
    for next in spoken.flat_map(|range| split(range, cuts)).filter(|range| !range.is_empty()) {
        match chunks.last_mut() {
            Some(last)
                if !cuts.iter().any(|cut| (last.end..=next.start).contains(cut))
                    && next.start < last.end + MAX_PAUSE
                    && next.end - last.start <= MAX_CHUNK =>
            {
                last.end = next.end
            }
            _ => chunks.push(next),
        }
    }
    chunks
}

fn split(range: Range<usize>, cuts: &[usize]) -> Vec<Range<usize>> {
    let inside = cuts.iter().copied().filter(|cut| range.contains(cut));
    let ends = inside.clone().chain([range.end]);
    [range.start].into_iter().chain(inside).zip(ends).map(|(from, to)| from..to).collect()
}

struct Model {
    state: WhisperState,
}

impl Model {
    fn load(file: &Path) -> Result<Self> {
        let context = WhisperContext::new_with_params(path(file)?, WhisperContextParameters::default())
            .with_context(|| format!("cannot load the speech model {}", file.display()))?;
        Ok(Self { state: context.create_state()? })
    }

    /// Listens to three samples of speech from across the meeting, so small talk in
    /// another language at the start does not decide. Considers only our languages.
    fn detect_language(&mut self, tracks: &[&Speech]) -> Result<Language> {
        const SAMPLE: usize = 30 * RATE;
        let speech: Vec<f32> =
            tracks.iter().flat_map(|t| t.chunks.iter().flat_map(|c| &t.samples[c.clone()])).copied().collect();
        let mut scores = [0.0; Language::ALL.len()];
        for third in 0..3 {
            let start = third * speech.len() / 3;
            let sample = &speech[start..(start + SAMPLE).min(speech.len())];
            if sample.len() < RATE {
                continue;
            }
            self.state.pcm_to_mel(sample, THREADS as usize)?;
            let (_, probabilities) = self.state.lang_detect(0, THREADS as usize)?;
            for (score, language) in scores.iter_mut().zip(Language::ALL) {
                let id = whisper_rs::get_lang_id(language.code()).context("language unknown to the speech model")?;
                *score += probabilities[id as usize];
            }
        }
        let best = (0..scores.len()).max_by(|a, b| scores[*a].total_cmp(&scores[*b])).unwrap_or(0);
        Ok(Language::ALL[best])
    }

    fn transcribe(&mut self, speech: &Speech, language: Language) -> Result<Vec<Segment>> {
        let mut segments = Vec::new();
        for chunk in &speech.chunks {
            let mut params = FullParams::new(SamplingStrategy::BeamSearch { beam_size: 5, patience: -1.0 });
            params.set_language(Some(language.code()));
            params.set_n_threads(THREADS);
            params.set_print_progress(false);
            // Otherwise one wrong line can repeat through the rest of the meeting.
            params.set_no_context(true);
            self.state.full(params, &speech.samples[chunk.clone()])?;
            let (start, end) = (chunk.start as f64 / RATE as f64, chunk.end as f64 / RATE as f64);
            for segment in self.state.as_iter().filter(|s| s.no_speech_probability() < NOT_SPEECH) {
                let text = segment.to_str_lossy()?.trim().to_owned();
                if describes_a_sound(&text) {
                    continue;
                }
                let time = |centiseconds: i64| (start + centiseconds as f64 / 100.0).min(end);
                segments.push(Segment {
                    from: time(segment.start_timestamp()),
                    to: time(segment.end_timestamp()),
                    text,
                });
            }
        }
        Ok(segments)
    }
}

/// Whisper writes noises as "*thud*", "[music]" or "(laughs)".
fn describes_a_sound(text: &str) -> bool {
    [('*', '*'), ('[', ']'), ('(', ')'), ('♪', '♪')].iter().any(|(open, close)| {
        let inside = text.strip_prefix(*open).and_then(|t| t.strip_suffix(*close));
        inside.is_some_and(|t| !t.contains([*open, *close]))
    })
}

fn path(file: &Path) -> Result<&str> {
    file.to_str().with_context(|| format!("unsupported characters in {}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_lines_can_be_sounds() {
        assert!(["*thud*", "[MUSIC]", "(laughs)"].iter().all(|t| describes_a_sound(t)));
        assert!(!["(a) first and (b)", "Send it (today)", "*", ""].iter().any(|t| describes_a_sound(t)));
    }

    #[test]
    fn short_pauses_do_not_split_but_long_speech_does() {
        let s = |from: f32, to: f32| (from * RATE as f32) as usize..(to * RATE as f32) as usize;
        let spoken = [s(0.0, 2.0), s(2.5, 4.0), s(10.0, 30.0), s(30.5, 40.0)];
        assert_eq!(join(spoken.clone().into_iter(), &[]), [s(0.0, 4.0), s(10.0, 30.0), s(30.5, 40.0)]);
        let cuts = [2 * RATE, 7 * RATE, 20 * RATE];
        let cut = [s(0.0, 2.0), s(2.5, 4.0), s(10.0, 20.0), s(20.0, 40.0)];
        assert_eq!(join(spoken.into_iter(), &cuts), cut);
    }
}
