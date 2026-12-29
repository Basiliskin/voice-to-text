use crate::{AudioProcess, MeetingApp, Source};
use std::time::Duration;

/// Shorter use of the microphone, such as a sound check, is not a Meeting.
const BEGUN: Duration = Duration::from_secs(3);
/// Apps let go of the microphone for a moment, for example when it is switched.
const ENDED: Duration = Duration::from_secs(10);
/// How long the question whether to stop waits for an answer.
const ANSWER: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Suggestion {
    AskToStart(MeetingApp),
    AskToStop(MeetingApp),
    /// Nobody answered whether to stop.
    Stop,
}

/// Notices from the use of the microphone when Meetings begin and end.
pub struct MeetingDetector {
    apps: Vec<Watched>,
    was_recording: bool,
    asked_to_stop: Option<Duration>,
}

struct Watched {
    app: MeetingApp,
    /// Start and latest moment of the current use of the microphone.
    in_use: Option<(Duration, Duration)>,
    /// The user has decided about the current use, or about its end.
    settled: bool,
}

impl MeetingDetector {
    pub fn new(apps: Vec<MeetingApp>) -> Self {
        let apps = apps.into_iter().map(|app| Watched { app, in_use: None, settled: false }).collect();
        Self { apps, was_recording: false, asked_to_stop: None }
    }

    /// Call about once a second with what is running and what is being recorded.
    /// A question stands for as long as it is returned.
    pub fn update(
        &mut self,
        now: Duration,
        running: &[AudioProcess],
        recording: Option<&Source>,
    ) -> Option<Suggestion> {
        for watched in &mut self.apps {
            watched.look(now, running);
        }
        let just_changed = std::mem::replace(&mut self.was_recording, recording.is_some()) != recording.is_some();
        if just_changed {
            self.asked_to_stop = None;
            // Whoever stops during a call does not want to be asked about it again.
            // Neither does whoever has just started recording it.
            self.apps.iter_mut().for_each(|w| w.settled = w.in_use.is_some());
        }
        match recording {
            None => self.apps.iter().find(|w| w.has_begun(now)).map(|w| Suggestion::AskToStart(w.app.clone())),
            Some(Source::AllSound) => None, // no app whose end could be noticed
            Some(Source::App(app)) => self.suggest_stop(now, app),
        }
    }

    fn suggest_stop(&mut self, now: Duration, recorded: &MeetingApp) -> Option<Suggestion> {
        let watched = self.apps.iter().find(|w| w.app == *recorded)?;
        if watched.in_use.is_some() || watched.settled {
            self.asked_to_stop = None;
            return None;
        }
        let asked = *self.asked_to_stop.get_or_insert(now);
        Some(if now - asked >= ANSWER { Suggestion::Stop } else { Suggestion::AskToStop(recorded.clone()) })
    }

    /// The user answered "no": not to be asked again until the app's next use of the microphone.
    pub fn dismiss(&mut self, app: &MeetingApp) {
        if let Some(watched) = self.apps.iter_mut().find(|w| w.app == *app) {
            watched.settled = true;
        }
    }
}

impl Watched {
    fn look(&mut self, now: Duration, running: &[AudioProcess]) {
        if self.app.uses_microphone(running) {
            if self.in_use.is_none() {
                self.settled = false;
            }
            self.in_use = Some((self.in_use.map_or(now, |(start, _)| start), now));
        } else if self.in_use.is_some_and(|(_, latest)| now - latest >= ENDED) {
            self.in_use = None;
            self.settled = false;
        }
    }

    fn has_begun(&self, now: Duration) -> bool {
        !self.settled && self.in_use.is_some_and(|(start, latest)| latest - start >= BEGUN && now - latest < BEGUN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Suggestion::*;

    fn app(name: &str) -> MeetingApp {
        MeetingApp { name: name.into(), bundle_prefix: format!("test.{name}") }
    }

    /// Calls the detector once a second, with the named apps using the microphone.
    struct Test {
        detector: MeetingDetector,
        now: u64,
    }

    impl Test {
        fn new() -> Self {
            Self { detector: MeetingDetector::new(vec![app("zoom"), app("chrome")]), now: 0 }
        }

        /// The last suggestion after `seconds`.
        fn run(&mut self, seconds: u64, using: &[&str], recording: Option<&Source>) -> Option<Suggestion> {
            let running: Vec<_> = ["zoom", "chrome", "music"]
                .map(|name| AudioProcess {
                    bundle_id: format!("test.{name}.helper"),
                    uses_microphone: using.contains(&name),
                })
                .into();
            let mut last = None;
            for _ in 0..seconds {
                self.now += 1;
                last = self.detector.update(Duration::from_secs(self.now), &running, recording);
            }
            last
        }
    }

    #[test]
    fn asks_once_a_meeting_app_really_uses_the_microphone() {
        let mut t = Test::new();
        assert_eq!(t.run(60, &["music"], None), None);
        assert_eq!(t.run(2, &["zoom"], None), None, "a sound check");
        assert_eq!(t.run(20, &[], None), None);
        assert_eq!(t.run(5, &["zoom"], None), Some(AskToStart(app("zoom"))));
        assert_eq!(t.run(600, &["zoom"], None), Some(AskToStart(app("zoom"))), "still unanswered");
        assert_eq!(t.run(5, &[], None), None, "the call ended");
    }

    #[test]
    fn no_is_remembered_until_the_next_call() {
        let mut t = Test::new();
        t.run(5, &["chrome"], None);
        t.detector.dismiss(&app("chrome"));
        assert_eq!(t.run(60, &["chrome"], None), None);
        assert_eq!(t.run(5, &["chrome", "zoom"], None), Some(AskToStart(app("zoom"))), "another app still asks");
        t.run(20, &[], None);
        assert_eq!(t.run(5, &["chrome"], None), Some(AskToStart(app("chrome"))));
    }

    #[test]
    fn asks_to_stop_and_then_stops_by_itself() {
        let (mut t, zoom) = (Test::new(), Source::App(app("zoom")));
        t.run(5, &["zoom"], None);
        assert_eq!(t.run(600, &["zoom"], Some(&zoom)), None);
        assert_eq!(t.run(8, &[], Some(&zoom)), None, "a short break");
        assert_eq!(t.run(600, &["zoom"], Some(&zoom)), None);
        assert_eq!(t.run(15, &[], Some(&zoom)), Some(AskToStop(app("zoom"))));
        assert_eq!(t.run(5, &["zoom"], Some(&zoom)), None, "the call went on");
        assert_eq!(t.run(65, &[], Some(&zoom)), Some(AskToStop(app("zoom"))));
        assert_eq!(t.run(10, &[], Some(&zoom)), Some(Stop));
        assert_eq!(t.run(60, &[], None), None);
    }

    #[test]
    fn keep_recording_is_respected() {
        let (mut t, zoom) = (Test::new(), Source::App(app("zoom")));
        t.run(5, &["zoom"], None);
        t.run(5, &["zoom"], Some(&zoom));
        assert_eq!(t.run(15, &[], Some(&zoom)), Some(AskToStop(app("zoom"))));
        t.detector.dismiss(&app("zoom"));
        assert_eq!(t.run(3600, &[], Some(&zoom)), None);
    }

    #[test]
    fn stopping_during_a_call_does_not_bring_the_question_back() {
        let (mut t, zoom) = (Test::new(), Source::App(app("zoom")));
        t.run(5, &["zoom"], None);
        t.run(60, &["zoom"], Some(&zoom));
        assert_eq!(t.run(600, &["zoom"], None), None);
    }

    #[test]
    fn all_sound_is_only_stopped_by_hand() {
        let mut t = Test::new();
        assert_eq!(t.run(600, &["zoom"], Some(&Source::AllSound)), None);
        assert_eq!(t.run(600, &[], Some(&Source::AllSound)), None);
    }
}
