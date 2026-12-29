use crate::compression::{COMPRESSED, decompress};
use anyhow::{Context, Result, ensure};
use std::path::Path;
use voice_to_text_core::SAMPLE_RATE;

/// What the speech models expect.
pub const RATE: usize = 16_000;
const FACTOR: usize = SAMPLE_RATE as usize / RATE;

/// Loads a stored track at 16 kHz.
pub fn load(path: &Path) -> Result<Vec<f32>> {
    if path.extension().is_none_or(|extension| extension != COMPRESSED) {
        return load_wav(path);
    }
    let folder = tempfile::tempdir()?;
    let wav = folder.path().join("track.wav");
    decompress(path, &wav)?;
    load_wav(&wav)
}

/// Converts while reading, because an hour at the full
/// rate would take 700 MB of memory.
fn load_wav(path: &Path) -> Result<Vec<f32>> {
    let mut reader = hound::WavReader::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    let spec = reader.spec();
    ensure!(
        spec.sample_rate == SAMPLE_RATE && spec.channels == 1 && spec.bits_per_sample == 16,
        "{} is not a track made by this app",
        path.display()
    );
    let filter = low_pass();
    let mut output = Vec::with_capacity(reader.len() as usize / FACTOR + 1);
    // A delay line stored twice, so the latest samples are always one slice.
    let (mut recent, mut position) = (vec![0.0f32; 2 * filter.len()], 0);
    let delay = filter.len() / 2;
    let tail = std::iter::repeat_with(|| Ok(0i16)).take(delay);
    for (i, sample) in reader.samples::<i16>().chain(tail).enumerate() {
        let sample = sample? as f32 / 32768.0;
        recent[position] = sample;
        recent[position + filter.len()] = sample;
        position = (position + 1) % filter.len();
        if i >= delay && (i - delay).is_multiple_of(FACTOR) {
            output.push(recent[position..position + filter.len()].iter().zip(&filter).map(|(s, f)| s * f).sum());
        }
    }
    Ok(output)
}

/// Windowed sinc that removes what 16 kHz cannot represent.
fn low_pass() -> Vec<f32> {
    const HALF: i32 = 48;
    let cutoff = 7_200.0 / SAMPLE_RATE as f64;
    let taps: Vec<f64> = (-HALF..=HALF)
        .map(|n| {
            let x = 2.0 * std::f64::consts::PI * cutoff * n as f64;
            let sinc = if n == 0 { 1.0 } else { x.sin() / x };
            sinc * (0.54 + 0.46 * (std::f64::consts::PI * n as f64 / HALF as f64).cos())
        })
        .collect();
    let sum: f64 = taps.iter().sum();
    taps.iter().map(|t| (t / sum) as f32).collect()
}

/// Evens out loudness, so a distant speaker is not lost next to a close one.
/// The gain follows the average level of the surrounding 3 s.
pub fn level(samples: &mut [f32]) {
    const BLOCK: usize = RATE / 10;
    const REACH: usize = 15; // blocks on each side
    const TARGET: f32 = 0.05;
    const MAX_GAIN: f32 = 150.0;
    let power: Vec<f32> =
        samples.chunks(BLOCK).map(|b| b.iter().map(|s| s * s).sum::<f32>() / b.len() as f32).collect();
    let gain = |block: usize| {
        let block = block.min(power.len() - 1);
        let near = &power[block.saturating_sub(REACH)..(block + REACH + 1).min(power.len())];
        let rms = (near.iter().sum::<f32>() / near.len() as f32).sqrt();
        (TARGET / rms.max(1e-6)).min(MAX_GAIN)
    };
    for (index, block) in samples.chunks_mut(BLOCK).enumerate() {
        let (from, to) = (gain(index), gain(index + 1));
        for (i, sample) in block.iter_mut().enumerate() {
            *sample = (*sample * (from + (to - from) * i as f32 / BLOCK as f32)).clamp(-1.0, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frequency: f32, amplitude: f32) -> Vec<f32> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for i in 0..48_000 {
            let phase = 2.0 * std::f32::consts::PI * frequency * i as f32 / 48_000.0;
            writer.write_sample((phase.sin() * amplitude * 32767.0) as i16).unwrap();
        }
        writer.finalize().unwrap();
        load(&path).unwrap()
    }

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    }

    #[test]
    fn keeps_speech_and_removes_what_would_alias() {
        assert_eq!(tone(1_000.0, 0.5).len(), RATE);
        assert!((rms(&tone(1_000.0, 0.5)) - 0.3535).abs() < 0.005);
        assert!(rms(&tone(10_000.0, 0.5)[200..15_800]) < 0.002);
    }

    #[test]
    fn levelling_brings_quiet_speech_up() {
        let mut samples = [tone(500.0, 0.5).repeat(5), tone(500.0, 0.005).repeat(5)].concat();
        level(&mut samples);
        let (loud, quiet) = (rms(&samples[RATE..RATE * 3]), rms(&samples[RATE * 7..RATE * 9]));
        assert!((loud / quiet - 1.0).abs() < 0.1, "{loud} {quiet}");
    }
}
