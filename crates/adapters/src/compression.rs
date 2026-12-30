//! Opus files, made and read with the converter that is part of macOS.

use anyhow::{Context, Result, bail, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use voice_to_text_core::SAMPLE_RATE;

pub const COMPRESSED: &str = "caf";
/// Clear speech at about a twentieth of the original size.
const BITS_PER_SECOND: &str = "32000";

/// Replaces a WAV file with an Opus one. The original goes only once the new file has
/// been read back and compared with it.
pub fn compress(wav: &Path) -> Result<()> {
    let (new, check) = (wav.with_extension("new.caf"), wav.with_extension("check.wav"));
    let result = convert(&["-f", "caff", "-d", "opus", "-b", BITS_PER_SECOND], wav, &new)
        .and_then(|()| decompress(&new, &check))
        .and_then(|()| compare(wav, &check));
    let _ = fs::remove_file(&check);
    if let Err(error) = result {
        let _ = fs::remove_file(&new);
        return Err(error.context(format!("cannot compress {}, the original is kept", wav.display())));
    }
    // On disk for certain before the original goes, even if the power fails.
    fs::File::open(&new)?.sync_all()?;
    fs::rename(&new, compressed(wav))?;
    Ok(fs::remove_file(wav)?)
}

pub fn compressed(wav: &Path) -> PathBuf {
    wav.with_extension(COMPRESSED)
}

pub fn decompress(from: &Path, to: &Path) -> Result<()> {
    convert(&["-f", "WAVE", "-d", "LEI16"], from, to)
}

fn convert(format: &[&str], from: &Path, to: &Path) -> Result<()> {
    let output = Command::new("/usr/bin/afconvert").args(format).arg(from).arg(to).output()?;
    if !output.status.success() {
        bail!("cannot convert {}: {}", from.display(), String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(())
}

/// Fails if the copy has another length or if sound is missing from it.
fn compare(original: &Path, copy: &Path) -> Result<()> {
    let (original, copy) = (loudness(original)?, loudness(copy)?);
    ensure!(original.len() == copy.len(), "the copy has another length");
    // Compression changes the sound a little, and faint noise a lot.
    let lost = |(a, b): (&f32, &f32)| *a > 0.0003 && !(a / 4.0..a * 4.0).contains(b);
    if let Some(second) = original.iter().zip(&copy).position(lost) {
        bail!("the copy sounds different at second {second}");
    }
    Ok(())
}

/// The average level of each second. Taken from the differences between samples, because
/// Opus leaves out rumble below speech, which can be most of what a microphone picks up.
fn loudness(wav: &Path) -> Result<Vec<f32>> {
    let mut reader = hound::WavReader::open(wav).with_context(|| format!("cannot open {}", wav.display()))?;
    let (mut levels, mut sum, mut last) = (Vec::new(), 0.0, 0.0);
    let samples = reader.duration();
    for (i, sample) in (1..=samples).zip(reader.samples::<i16>()) {
        let sample = sample? as f32 / 32768.0;
        sum += (sample - last).powi(2);
        last = sample;
        if i.is_multiple_of(SAMPLE_RATE) || i == samples {
            levels.push((std::mem::take(&mut sum) / SAMPLE_RATE as f32).sqrt());
        }
    }
    Ok(levels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, seconds: u32, sound: impl Fn(u32) -> f32) {
        write_tone(path, seconds, 440.0, sound);
    }

    fn write_tone(path: &Path, seconds: u32, frequency: f32, sound: impl Fn(u32) -> f32) {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: SAMPLE_RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec).unwrap();
        for i in 0..seconds * SAMPLE_RATE {
            let wave = (i as f32 * frequency / SAMPLE_RATE as f32 * std::f32::consts::TAU).sin();
            writer.write_sample((wave * sound(i / SAMPLE_RATE) * 32767.0) as i16).unwrap();
        }
        writer.finalize().unwrap();
    }

    #[test]
    fn replaces_the_original_with_a_small_copy() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("me.wav");
        write(&wav, 10, |second| if second < 5 { 0.3 } else { 0.0 });
        let before = fs::metadata(&wav).unwrap().len();
        compress(&wav).unwrap();
        let files: Vec<_> = fs::read_dir(dir.path()).unwrap().map(|f| f.unwrap().file_name()).collect();
        assert_eq!(files, ["me.caf"]);
        assert!(fs::metadata(compressed(&wav)).unwrap().len() < before / 10);
    }

    #[test]
    fn rumble_may_get_lost() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("me.wav");
        write_tone(&wav, 5, 10.0, |_| 0.05);
        compress(&wav).unwrap();
        assert!(compressed(&wav).exists());
    }

    #[test]
    fn keeps_an_original_that_cannot_be_converted() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("me.wav");
        fs::write(&wav, "not audio").unwrap();
        assert!(compress(&wav).is_err());
        let files: Vec<_> = fs::read_dir(dir.path()).unwrap().map(|f| f.unwrap().file_name()).collect();
        assert_eq!(files, ["me.wav"]);
    }

    #[test]
    fn notices_missing_sound_and_missing_time() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str| dir.path().join(name);
        write(&file("original"), 5, |_| 0.3);
        write(&file("gap"), 5, |second| if second == 3 { 0.0 } else { 0.3 });
        write(&file("short"), 4, |_| 0.3);
        assert!(compare(&file("original"), &file("original")).is_ok());
        assert!(compare(&file("original"), &file("gap")).unwrap_err().to_string().ends_with("second 3"));
        assert!(compare(&file("original"), &file("short")).is_err());
    }
}
