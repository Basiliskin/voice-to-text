use crate::{
    AudioCapture, CaptureStream, Clock, Frame, Meeting, MeetingStore, Source, TrackWriter, resample::Resampler,
};
use anyhow::Result;
use std::{path::PathBuf, time::Duration};

/// Rate of the stored tracks, whatever the devices use.
pub const SAMPLE_RATE: u32 = 48_000;

const TICK: Duration = Duration::from_millis(50);
const HOUSEKEEPING: Duration = Duration::from_secs(1);
/// A stream that delivers nothing for this long is considered dead.
const STALL: Duration = Duration::from_secs(5);
/// A working microphone is never perfectly silent for this long.
const DEAD_SILENCE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq)]
pub struct RecordingStatus {
    pub elapsed: Duration,
    pub warning: Option<String>,
}

/// Records one Meeting until `should_stop` says so. Returns its folder.
///
/// `should_stop` gets the current status many times a second.
pub fn record_meeting(
    capture: &dyn AudioCapture,
    store: &dyn MeetingStore,
    clock: &dyn Clock,
    source: Source,
    mut should_stop: impl FnMut(RecordingStatus) -> bool,
) -> Result<PathBuf> {
    // Opened before the folder exists, so a missing permission leaves nothing behind.
    let stream = capture.open(&source)?;
    let mut meeting = Meeting::begin(source.clone(), clock.today());
    let (folder, tracks) = store.create(&meeting)?;
    let mut recording = Recording::new(capture, clock, source, stream, tracks);

    let result = loop {
        if let Err(error) = recording.tick() {
            break Err(error);
        }
        if should_stop(recording.status()) {
            break recording.finish();
        }
        clock.sleep(TICK);
    };
    // Also after an error: what was written so far is a valid recording.
    meeting.finish(recording.written / SAMPLE_RATE as u64);
    drop(recording);
    store.save(&folder, &meeting)?;
    result.map(|()| folder)
}

struct Open {
    stream: Box<dyn CaptureStream>,
    resampler: Resampler,
    opened: Duration,
    /// `None` until the device delivers its first audio.
    last_audio: Option<Duration>,
}

impl Open {
    fn new(stream: Box<dyn CaptureStream>, now: Duration) -> Self {
        let resampler = Resampler::new(stream.sample_rate(), SAMPLE_RATE as f64);
        Self { stream, resampler, opened: now, last_audio: None }
    }

    fn has_stalled(&self, now: Duration) -> bool {
        now - self.last_audio.unwrap_or(self.opened) >= STALL
    }
}

struct Recording<'a> {
    capture: &'a dyn AudioCapture,
    clock: &'a dyn Clock,
    source: Source,
    tracks: Box<dyn TrackWriter>,
    /// `None` while the audio devices are unavailable; opening is retried.
    open: Option<Open>,
    problem: Option<String>,
    started: Duration,
    last_housekeeping: Duration,
    last_microphone_sound: Duration,
    written: u64,
    captured: Vec<Frame>,
    converted: Vec<Frame>,
}

impl<'a> Recording<'a> {
    fn new(
        capture: &'a dyn AudioCapture,
        clock: &'a dyn Clock,
        source: Source,
        stream: Box<dyn CaptureStream>,
        tracks: Box<dyn TrackWriter>,
    ) -> Self {
        let now = clock.elapsed();
        Self {
            capture,
            clock,
            source,
            tracks,
            open: Some(Open::new(stream, now)),
            problem: None,
            started: now,
            last_housekeeping: now,
            last_microphone_sound: now,
            written: 0,
            captured: Vec::new(),
            converted: Vec::new(),
        }
    }

    fn tick(&mut self) -> Result<()> {
        let now = self.clock.elapsed();
        self.copy_audio(now)?;
        if now - self.last_housekeeping >= HOUSEKEEPING {
            self.last_housekeeping = now;
            self.tracks.flush()?;
            self.keep_stream_open(now);
        }
        Ok(())
    }

    fn copy_audio(&mut self, now: Duration) -> Result<()> {
        let Some(open) = &mut self.open else { return Ok(()) };
        self.captured.clear();
        self.converted.clear();
        open.stream.read(&mut self.captured);
        if self.captured.is_empty() {
            return Ok(());
        }
        let after_a_break = open.last_audio.replace(now).is_none();
        if self.captured.iter().any(|f| f.me != 0.0) {
            self.last_microphone_sound = now;
        }
        open.resampler.push(&self.captured, &mut self.converted);
        if after_a_break {
            // Fill the break with silence, so timestamps keep matching real time.
            let missing = self.frames_due(now).saturating_sub(self.written + self.converted.len() as u64);
            self.write_silence(missing)?;
        }
        self.tracks.write(&self.converted)?;
        self.written += self.converted.len() as u64;
        Ok(())
    }

    fn keep_stream_open(&mut self, now: Duration) {
        if let Some(open) = &mut self.open {
            if !open.has_stalled(now) && open.stream.refresh() {
                return;
            }
            // Closed before reopening: two streams would compete for the device.
            self.open = None;
        }
        match self.capture.open(&self.source) {
            Ok(stream) => {
                self.open = Some(Open::new(stream, now));
                self.problem = None;
                self.last_microphone_sound = now;
            }
            Err(error) => self.problem = Some(format!("Audio is unavailable, retrying: {error:#}")),
        }
    }

    fn finish(&mut self) -> Result<()> {
        let now = self.clock.elapsed();
        self.copy_audio(now)?;
        self.tracks.flush()
    }

    fn status(&self) -> RecordingStatus {
        let now = self.clock.elapsed();
        let silent = now - self.last_microphone_sound >= DEAD_SILENCE;
        let warning = self.problem.clone().or_else(|| silent.then(|| "The microphone delivers only silence".into()));
        RecordingStatus { elapsed: now - self.started, warning }
    }

    fn frames_due(&self, now: Duration) -> u64 {
        ((now - self.started).as_secs_f64() * SAMPLE_RATE as f64) as u64
    }

    fn write_silence(&mut self, mut frames: u64) -> Result<()> {
        let silence = [Frame::default(); 4096];
        self.written += frames;
        while frames > 0 {
            let n = frames.min(silence.len() as u64);
            self.tracks.write(&silence[..n as usize])?;
            frames -= n;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AudioProcess, MeetingStatus};
    use anyhow::bail;
    use std::{
        cell::{Cell, RefCell},
        path::Path,
        rc::Rc,
    };

    /// Shared by all fakes. Time moves only when the use case sleeps.
    #[derive(Default)]
    struct World {
        now: Cell<Duration>,
        /// Seconds during which the stream reports that it must be reopened.
        broken: Cell<Option<(f64, f64)>>,
        /// Seconds during which opening fails.
        unavailable: Cell<Option<(f64, f64)>>,
        silent_microphone: Cell<bool>,
        disk_full_after: Cell<Option<usize>>,
        rate: Cell<f64>,
        opened: Cell<usize>,
        frames: RefCell<Vec<Frame>>,
        saved: RefCell<Option<Meeting>>,
    }

    impl World {
        fn new() -> Rc<Self> {
            let world = Self::default();
            world.rate.set(48_000.0);
            Rc::new(world)
        }
        fn within(&self, span: &Cell<Option<(f64, f64)>>) -> bool {
            let t = self.now.get().as_secs_f64();
            span.get().is_some_and(|(from, to)| (from..to).contains(&t))
        }
    }

    struct Fake(Rc<World>);
    struct FakeStream(Rc<World>, Duration);

    impl AudioCapture for Fake {
        fn processes(&self) -> Result<Vec<AudioProcess>> {
            Ok(vec![])
        }
        fn open(&self, _: &Source) -> Result<Box<dyn CaptureStream>> {
            if self.0.within(&self.0.unavailable) {
                bail!("no microphone");
            }
            self.0.opened.set(self.0.opened.get() + 1);
            Ok(Box::new(FakeStream(self.0.clone(), self.0.now.get())))
        }
    }

    impl CaptureStream for FakeStream {
        fn sample_rate(&self) -> f64 {
            self.0.rate.get()
        }
        fn read(&mut self, into: &mut Vec<Frame>) {
            let now = self.0.now.get();
            let frames = ((now - self.1).as_secs_f64() * self.0.rate.get()).round() as usize;
            self.1 = now;
            let me = if self.0.silent_microphone.get() { 0.0 } else { 0.5 };
            into.extend(std::iter::repeat_n(Frame { me, others: 0.25 }, frames));
        }
        fn refresh(&mut self) -> bool {
            !self.0.within(&self.0.broken)
        }
    }

    impl MeetingStore for Fake {
        fn create(&self, meeting: &Meeting) -> Result<(PathBuf, Box<dyn TrackWriter>)> {
            Ok((meeting.folder_name().into(), Box::new(Fake(self.0.clone()))))
        }
        fn save(&self, _: &Path, meeting: &Meeting) -> Result<()> {
            *self.0.saved.borrow_mut() = Some(meeting.clone());
            Ok(())
        }
    }

    impl TrackWriter for Fake {
        fn write(&mut self, frames: &[Frame]) -> Result<()> {
            let mut all = self.0.frames.borrow_mut();
            if self.0.disk_full_after.get().is_some_and(|limit| all.len() + frames.len() > limit) {
                bail!("disk full");
            }
            all.extend_from_slice(frames);
            Ok(())
        }
        fn flush(&mut self) -> Result<()> {
            Ok(())
        }
    }

    impl Clock for Fake {
        fn today(&self) -> jiff::ZonedDateTime {
            "2026-12-27T14:30:00+00:00[UTC]".parse().unwrap()
        }
        fn elapsed(&self) -> Duration {
            self.0.now.get()
        }
        fn sleep(&self, duration: Duration) {
            self.0.now.set(self.0.now.get() + duration);
        }
    }

    fn record(world: &Rc<World>, seconds: u64) -> (Result<PathBuf>, Vec<String>) {
        let fake = Fake(world.clone());
        let mut warnings = Vec::new();
        let result = record_meeting(&fake, &fake, &fake, Source::AllSound, |status| {
            warnings.extend(status.warning.filter(|w| warnings.last() != Some(w)));
            status.elapsed >= Duration::from_secs(seconds)
        });
        (result, warnings)
    }

    fn seconds_recorded(world: &World) -> f64 {
        world.frames.borrow().len() as f64 / SAMPLE_RATE as f64
    }

    #[test]
    fn records_everything_and_saves_the_meeting() {
        let world = World::new();
        let (result, warnings) = record(&world, 10);
        assert_eq!(result.unwrap(), PathBuf::from("2026-12-27 1430 All sound"));
        assert_eq!(seconds_recorded(&world), 10.0);
        assert!(warnings.is_empty());
        let saved = world.saved.borrow().clone().unwrap();
        assert_eq!((saved.status, saved.duration_seconds), (MeetingStatus::Recorded, Some(10)));
    }

    #[test]
    fn switching_the_microphone_keeps_the_timeline() {
        let world = World::new();
        world.broken.set(Some((3.0, 4.0)));
        world.unavailable.set(Some((3.0, 6.0)));
        let (result, warnings) = record(&world, 10);
        result.unwrap();
        assert_eq!(world.opened.get(), 2);
        assert!((seconds_recorded(&world) - 10.0).abs() < 0.01, "{}", seconds_recorded(&world));
        assert_eq!(world.frames.borrow()[SAMPLE_RATE as usize * 5], Frame::default());
        assert_eq!(warnings, ["Audio is unavailable, retrying: no microphone"]);
    }

    #[test]
    fn stores_one_rate_whatever_the_device_uses() {
        let world = World::new();
        world.rate.set(24_000.0);
        record(&world, 10).0.unwrap();
        assert!((seconds_recorded(&world) - 10.0).abs() < 0.01);
    }

    #[test]
    fn warns_about_a_dead_microphone() {
        let world = World::new();
        world.silent_microphone.set(true);
        assert_eq!(record(&world, 10).1, ["The microphone delivers only silence"]);
    }

    #[test]
    fn a_full_disk_keeps_what_was_recorded() {
        let world = World::new();
        world.disk_full_after.set(Some(SAMPLE_RATE as usize * 4));
        assert!(record(&world, 10).0.is_err());
        assert_eq!(world.saved.borrow().clone().unwrap().status, MeetingStatus::Recorded);
        assert!(seconds_recorded(&world) > 3.9);
    }

    #[test]
    fn nothing_is_created_when_audio_cannot_be_opened() {
        let world = World::new();
        world.unavailable.set(Some((0.0, 1.0)));
        assert!(record(&world, 10).0.is_err());
        assert!(world.saved.borrow().is_none());
    }
}
