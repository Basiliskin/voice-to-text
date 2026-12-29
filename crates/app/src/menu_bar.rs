use crate::{
    processor::Processor,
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
    time::Duration,
};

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
}

struct Ivars {
    recorder: Recorder,
    processor: RefCell<Processor>,
    /// Process as soon as nothing is being recorded.
    wants_processing: Cell<bool>,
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
            self.ivars().recorder.toggle();
            self.show_state();
        }

        #[unsafe(method(process:))]
        fn process(&self, _: Option<&AnyObject>) {
            self.ivars().wants_processing.set(true);
            self.show_state();
        }

        #[unsafe(method(openMeetings:))]
        fn open_meetings(&self, _: Option<&AnyObject>) {
            let folder = self.ivars().recorder.meetings_dir();
            let _ = std::fs::create_dir_all(folder);
            let _ = std::process::Command::new("/usr/bin/open").arg(folder).spawn();
        }

        #[unsafe(method(tick:))]
        fn tick(&self, _: Option<&AnyObject>) {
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
        // No target: the app itself handles it.
        let quit = item("Quit", Some(sel!(terminate:)), "q");

        let menu = NSMenu::new(main_thread);
        for entry in [&status, &toggle, &NSMenuItem::separatorItem(main_thread), &process, &open, &quit] {
            menu.addItem(entry);
        }
        let icon = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        icon.setMenu(Some(&menu));

        let widgets = Widgets { icon, status, toggle: toggle.clone() };
        let this = Self::alloc(main_thread).set_ivars(Ivars {
            recorder,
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
            let timer =
                NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(0.5, &this, sel!(tick:), None, true);
            // Common modes keep the time running while the menu is open.
            NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
        }
        this.show_state();
        this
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
        let Widgets { icon, status, toggle } = &ivars.widgets;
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
                    None => labels(&format!("🔴 {time}"), &format!("Recording {source}"), "Stop Recording"),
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
            Labels::new(&State::Recording { source: "Zoom".into(), status }, Processing::Off)
        };
        assert_eq!((recording(None).icon.as_str(), recording(None).status.as_str()), ("🔴 1:02:05", "Recording Zoom"));
        assert_eq!(recording(Some("No sound")).status, "No sound");
        assert_eq!(clock_time(Duration::from_secs(65)), "1:05");
    }
}
