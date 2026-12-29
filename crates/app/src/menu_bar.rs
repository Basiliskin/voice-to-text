use crate::{
    old_audio,
    processor::Processor,
    prompt::{Prompt, Question},
    recorder::{Recorder, State},
};
use anyhow::{Context, Result};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem,
    NSVariableStatusItemLength,
};
use objc2_foundation::{NSNotification, NSRunLoop, NSRunLoopCommonModes, NSString, NSTimer};
use std::{
    cell::{Cell, RefCell},
    time::{Duration, Instant},
};
use voice_to_text_adapters::{CoreAudio, FileStore, OldAudio, SystemClock};
use voice_to_text_core::{AudioCapture, Clock, MeetingDetector, Source, Suggestion};

const DETECTION_INTERVAL: Duration = Duration::from_secs(1);
const OLD_AUDIO_INTERVAL: Duration = Duration::from_secs(60 * 60);

pub fn run(recorder: Recorder) -> Result<()> {
    let main_thread = MainThreadMarker::new().context("must run on the main thread")?;
    let app = NSApplication::sharedApplication(main_thread);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let delegate = Delegate::new(main_thread, recorder);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    app.run();
    Ok(())
}

struct Widgets {
    icon: Retained<NSStatusItem>,
    status: Retained<NSMenuItem>,
    toggle: Retained<NSMenuItem>,
    /// Hidden while there is no old audio.
    delete_old_audio: Retained<NSMenuItem>,
}

struct Ivars {
    recorder: Recorder,
    processor: RefCell<Processor>,
    /// Process as soon as nothing is being recorded.
    wants_processing: Cell<bool>,
    detector: RefCell<MeetingDetector>,
    started: Instant,
    last_detection: Cell<Option<Instant>>,
    prompt: RefCell<Option<Prompt>>,
    last_look_for_old_audio: Cell<Option<Instant>>,
    widgets: Widgets,
    shown: RefCell<Option<Labels>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _: &NSNotification) {
            self.ivars().processor.borrow_mut().cancel();
            self.ivars().recorder.shut_down();
        }
    }

    impl Delegate {
        #[unsafe(method(toggleRecording:))]
        fn toggle_recording(&self, _: Option<&AnyObject>) {
            let recorder = &self.ivars().recorder;
            match recorder.state() {
                State::Idle { .. } => recorder.start(None),
                _ => recorder.stop(),
            }
            self.show_state();
        }

        #[unsafe(method(answerYes:))]
        fn answer_yes(&self, _: Option<&AnyObject>) {
            let ivars = self.ivars();
            match ivars.prompt.take().map(|prompt| prompt.question().clone()) {
                Some(Question::Start(app)) => ivars.recorder.start(Some(Source::App(app))),
                Some(Question::Stop(_)) => ivars.recorder.stop(),
                None => {}
            }
            self.show_state();
        }

        #[unsafe(method(answerNo:))]
        fn answer_no(&self, _: Option<&AnyObject>) {
            if let Some(prompt) = self.ivars().prompt.take() {
                let (Question::Start(app) | Question::Stop(app)) = prompt.question();
                self.ivars().detector.borrow_mut().dismiss(app);
            }
        }

        #[unsafe(method(process:))]
        fn process(&self, _: Option<&AnyObject>) {
            self.ivars().wants_processing.set(true);
            self.show_state();
        }

        #[unsafe(method(openMeetings:))]
        fn open_meetings(&self, _: Option<&AnyObject>) {
            let folder = &self.ivars().recorder.config().meetings_dir;
            let _ = std::fs::create_dir_all(folder);
            let _ = std::process::Command::new("/usr/bin/open").arg(folder).spawn();
        }

        #[unsafe(method(deleteOldAudio:))]
        fn delete_old_audio(&self, _: Option<&AnyObject>) {
            let store = FileStore::new(&self.ivars().recorder.config().meetings_dir);
            old_audio::offer_to_delete(self.mtm(), &store, &self.old_audio());
            self.ivars().last_look_for_old_audio.set(None);
            self.look_for_old_audio();
        }

        #[unsafe(method(tick:))]
        fn tick(&self, _: Option<&AnyObject>) {
            self.detect_meetings();
            self.look_for_old_audio();
            self.show_state();
        }
    }
);

impl Delegate {
    fn new(main_thread: MainThreadMarker, recorder: Recorder) -> Retained<Self> {
        let item = |title: &str, action: Option<Sel>, key: &str| unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(main_thread),
                &NSString::from_str(title),
                action,
                &NSString::from_str(key),
            )
        };
        let status = item("", None, "");
        let toggle = item("", Some(sel!(toggleRecording:)), "r");
        let process = item("Process Waiting Meetings", Some(sel!(process:)), "p");
        let open = item("Open Meetings Folder", Some(sel!(openMeetings:)), "o");
        let delete_old_audio = item("", Some(sel!(deleteOldAudio:)), "");
        delete_old_audio.setHidden(true);
        // No target: the app itself handles it.
        let quit = item("Quit", Some(sel!(terminate:)), "q");

        let menu = NSMenu::new(main_thread);
        for entry in
            [&status, &toggle, &NSMenuItem::separatorItem(main_thread), &process, &open, &delete_old_audio, &quit]
        {
            menu.addItem(entry);
        }
        let icon = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        icon.setMenu(Some(&menu));

        let widgets = Widgets { icon, status, toggle: toggle.clone(), delete_old_audio: delete_old_audio.clone() };
        let detector = RefCell::new(MeetingDetector::new(recorder.config().meeting_apps.clone()));
        let this = Self::alloc(main_thread).set_ivars(Ivars {
            recorder,
            detector,
            started: Instant::now(),
            last_detection: Cell::default(),
            prompt: RefCell::default(),
            last_look_for_old_audio: Cell::default(),
            processor: RefCell::default(),
            wants_processing: Cell::new(true), // meetings left over from last time
            widgets,
            shown: RefCell::default(),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        unsafe {
            toggle.setTarget(Some(&this));
            process.setTarget(Some(&this));
            open.setTarget(Some(&this));
            delete_old_audio.setTarget(Some(&this));
            let timer =
                NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(0.5, &this, sel!(tick:), None, true);
            // Common modes keep the time running while the menu is open.
            NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
        }
        this.show_state();
        this
    }

    /// Asks whether to record when a meeting begins, and whether to stop when it ends.
    fn detect_meetings(&self) {
        let ivars = self.ivars();
        if ivars.last_detection.get().is_some_and(|last| last.elapsed() < DETECTION_INTERVAL) {
            return;
        }
        ivars.last_detection.set(Some(Instant::now()));
        let state = ivars.recorder.state();
        let recording = match &state {
            State::Idle { .. } => None,
            State::Recording { source, .. } => Some(source),
            State::Starting | State::Saving => return drop(ivars.prompt.take()),
        };
        // Without an answer from macOS nothing is known to have changed.
        let Ok(running) = CoreAudio.processes() else { return };
        let suggestion = ivars.detector.borrow_mut().update(ivars.started.elapsed(), &running, recording);
        let question = match suggestion {
            Some(Suggestion::AskToStart(app)) => Some(Question::Start(app)),
            Some(Suggestion::AskToStop(app)) => Some(Question::Stop(app)),
            Some(Suggestion::Stop) => {
                ivars.recorder.stop();
                None
            }
            None => None,
        };
        if ivars.prompt.borrow().as_ref().map(Prompt::question) != question.as_ref() {
            drop(ivars.prompt.take());
            ivars.prompt.replace(question.map(|question| Prompt::show(self.mtm(), question, self)));
        }
    }

    fn old_audio(&self) -> Vec<OldAudio> {
        let config = self.ivars().recorder.config();
        let store = FileStore::new(&config.meetings_dir);
        store.old_audio(&SystemClock::default().today(), config.keep_audio_days).unwrap_or_default()
    }

    /// Only shows the menu item. Deleting takes a click and a confirmation.
    fn look_for_old_audio(&self) {
        let ivars = self.ivars();
        if ivars.last_look_for_old_audio.get().is_some_and(|last| last.elapsed() < OLD_AUDIO_INTERVAL) {
            return;
        }
        ivars.last_look_for_old_audio.set(Some(Instant::now()));
        let count = self.old_audio().len();
        let item = &ivars.widgets.delete_old_audio;
        item.setTitle(&NSString::from_str(&format!("Delete Old Audio ({count})…")));
        item.setHidden(count == 0);
    }

    /// Recording always goes first: it cannot be repeated, processing can.
    fn drive_processor(&self, state: &State) -> Processing {
        let ivars = self.ivars();
        let mut processor = ivars.processor.borrow_mut();
        if !matches!(state, State::Idle { .. }) {
            processor.cancel();
            ivars.wants_processing.set(true);
            return Processing::Off;
        }
        if ivars.wants_processing.take() {
            processor.start();
        }
        if processor.is_running() {
            return Processing::Running;
        }
        processor.problem().map_or(Processing::Off, |problem| Processing::Failed(problem.into()))
    }

    fn show_state(&self) {
        let ivars = self.ivars();
        let state = ivars.recorder.state();
        let labels = Labels::new(&state, self.drive_processor(&state));
        if ivars.shown.borrow().as_ref() == Some(&labels) {
            return;
        }
        let Widgets { icon, status, toggle, .. } = &ivars.widgets;
        if let Some(button) = icon.button(self.mtm()) {
            button.setTitle(&NSString::from_str(&labels.icon));
        }
        status.setTitle(&NSString::from_str(&labels.status));
        toggle.setTitle(&NSString::from_str(labels.toggle));
        ivars.shown.replace(Some(labels));
    }
}

enum Processing {
    Off,
    Running,
    Failed(String),
}

/// Everything the menu bar shows for one state.
#[derive(Debug, PartialEq)]
struct Labels {
    icon: String,
    status: String,
    toggle: &'static str,
}

impl Labels {
    fn new(state: &State, processing: Processing) -> Self {
        let labels = |icon: &str, status: &str, toggle| Self { icon: icon.into(), status: status.into(), toggle };
        match state {
            State::Idle { .. } if let Processing::Running = processing => labels("◉", "Processing…", "Start Recording"),
            State::Idle { .. } if let Processing::Failed(problem) = &processing => {
                labels("◉", problem, "Start Recording")
            }
            State::Idle { message } => labels("◉", message.as_deref().unwrap_or("Ready"), "Start Recording"),
            State::Starting => labels("◌", "Starting…", "Start Recording"),
            State::Saving => labels("◌", "Saving…", "Stop Recording"),
            State::Recording { source, status } => {
                let time = clock_time(status.elapsed);
                match &status.warning {
                    Some(warning) => labels(&format!("⚠️ {time}"), warning, "Stop Recording"),
                    None => labels(&format!("🔴 {time}"), &format!("Recording {}", source.name()), "Stop Recording"),
                }
            }
        }
    }
}

fn clock_time(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voice_to_text_core::RecordingStatus;

    #[test]
    fn a_warning_replaces_the_recording_label() {
        let recording = |warning: Option<&str>| {
            let status = RecordingStatus { elapsed: Duration::from_secs(3725), warning: warning.map(Into::into) };
            Labels::new(&State::Recording { source: Source::AllSound, status }, Processing::Off)
        };
        assert_eq!(
            (recording(None).icon.as_str(), recording(None).status.as_str()),
            ("🔴 1:02:05", "Recording All sound")
        );
        assert_eq!(recording(Some("No sound")).status, "No sound");
        assert_eq!(clock_time(Duration::from_secs(65)), "1:05");
    }
}
