use crate::Frame;

/// Converts between sample rates by linear interpolation, which is enough for speech.
/// Needed because headsets can run at 16 or 24 kHz while the file has one fixed rate.
pub struct Resampler {
    step: f64,
    /// Position of the next output frame, counted from `previous`.
    position: f64,
    previous: Option<Frame>,
}

impl Resampler {
    pub fn new(from: f64, to: f64) -> Self {
        Self { step: from / to, position: 0.0, previous: None }
    }

    pub fn push(&mut self, input: &[Frame], output: &mut Vec<Frame>) {
        if self.step == 1.0 {
            return output.extend_from_slice(input);
        }
        for &next in input {
            let Some(previous) = self.previous.replace(next) else { continue };
            while self.position < 1.0 {
                let mix = |a: f32, b: f32| a + (b - a) * self.position as f32;
                output.push(Frame { me: mix(previous.me, next.me), others: mix(previous.others, next.others) });
                self.position += self.step;
            }
            self.position -= 1.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(n: usize) -> Vec<Frame> {
        (0..n).map(|i| Frame { me: i as f32, others: -(i as f32) }).collect()
    }

    fn convert(from: f64, to: f64, input: &[Frame], block: usize) -> Vec<Frame> {
        let (mut r, mut out) = (Resampler::new(from, to), Vec::new());
        input.chunks(block).for_each(|b| r.push(b, &mut out));
        out
    }

    #[test]
    fn keeps_duration_for_common_rates() {
        for from in [16_000.0, 24_000.0, 44_100.0, 48_000.0, 96_000.0] {
            let got = convert(from, 48_000.0, &ramp(from as usize), 441).len() as i64;
            assert!((got - 48_000).abs() <= 3, "{from} Hz gave {got} frames");
        }
    }

    #[test]
    fn interpolates_and_ignores_block_boundaries() {
        let whole = convert(24_000.0, 48_000.0, &ramp(100), 100);
        assert_eq!(whole[..4].iter().map(|f| f.me).collect::<Vec<_>>(), [0.0, 0.5, 1.0, 1.5]);
        assert_eq!(whole, convert(24_000.0, 48_000.0, &ramp(100), 7));
    }
}
