use anyhow::Result;
use std::{
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use voice_to_text_adapters::{CoreAudio, FileStore, SystemClock};
use voice_to_text_core::{AudioCapture, Config, MeetingApp, RecordingStatus, Source, choose_source, record_meeting};

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Idle { message: Option<String> },
    Starting,
    Recording { source: Source, status: RecordingStatus },
    Saving,
}

/// Runs recordings on their own thread, so the menu never blocks.
pub struct Recorder {
    config: Config,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Recorder {
    pub fn new(config: Config) -> Self {
        let message = match FileStore::new(&config.meetings_dir).recover_interrupted() {
            Ok(folders) if folders.is_empty() => None,
            Ok(folders) => Some(format!("Recovered {} interrupted recording(s)", folders.len())),
            Err(error) => Some(format!("Cannot check earlier recordings: {error:#}")),
        };
        Self {
            config,
            state: Arc::new(Mutex::new(State::Idle { message })),
            stop: Arc::default(),
            thread: Mutex::default(),
        }
    }

    pub fn state(&self) -> State {
        lock(&self.state).clone()
    }

    pub fn meetings_dir(&self) -> &Path {
        &self.config.meetings_dir
    }

    pub fn meeting_apps(&self) -> &[MeetingApp] {
        &self.config.meeting_apps
    }

    /// Does nothing unless idle. Without a source, takes the app that is using the microphone.
    pub fn start(&self, source: Option<Source>) {
        let mut state = lock(&self.state);
        if !matches!(*state, State::Idle { .. }) {
            return;
        }
        *state = State::Starting;
        self.stop.store(false, Ordering::Relaxed);
        let (config, state, stop) = (self.config.clone(), self.state.clone(), self.stop.clone());
        *lock(&self.thread) = Some(thread::spawn(move || {
            let message = match record(&config, source, &state, &stop) {
                Ok(message) => message,
                Err(error) => format!("{error:#}"),
            };
            *lock(&state) = State::Idle { message: Some(message) };
        }));
    }

    /// Does nothing unless recording.
    pub fn stop(&self) {
        let mut state = lock(&self.state);
        if matches!(*state, State::Recording { .. }) {
            *state = State::Saving;
            self.stop.store(true, Ordering::Relaxed);
        }
    }

    /// Completes a running recording before the app quits.
    pub fn shut_down(&self) {
        self.stop.store(true, Ordering::Relaxed);
        let Some(thread) = lock(&self.thread).take() else { return };
        // Bounded, because the thread may be waiting for a permission prompt.
        let started = Instant::now();
        while !thread.is_finished() && started.elapsed() < Duration::from_secs(5) {
            thread::sleep(Duration::from_millis(20));
        }
    }
}

fn record(config: &Config, source: Option<Source>, state: &Mutex<State>, stop: &AtomicBool) -> Result<String> {
    let source = match source {
        Some(source) => source,
        None => choose_source(&config.meeting_apps, &CoreAudio.processes()?),
    };
    let store = FileStore::new(&config.meetings_dir);
    let folder = record_meeting(&CoreAudio, &store, &SystemClock::default(), source.clone(), |status| {
        let stopping = stop.load(Ordering::Relaxed);
        if !stopping {
            *lock(state) = State::Recording { source: source.clone(), status };
        }
        stopping
    })?;
    Ok(format!("Saved {}", folder.file_name().unwrap_or_default().to_string_lossy()))
}

/// A panic elsewhere must not take the menu down with it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}
