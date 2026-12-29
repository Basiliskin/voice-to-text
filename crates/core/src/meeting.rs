use crate::{AudioProcess, Language};
use jiff::ZonedDateTime;
use serde::{Deserialize, Serialize};

/// A program whose microphone use suggests a Meeting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingApp {
    pub name: String,
    /// Matches the app and its helper processes, which often play the sound.
    pub bundle_prefix: String,
}

impl MeetingApp {
    pub fn uses_microphone(&self, running: &[AudioProcess]) -> bool {
        running.iter().any(|p| p.uses_microphone && p.bundle_id.starts_with(&self.bundle_prefix))
    }
}

/// What the Others Track records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    App(MeetingApp),
    AllSound,
}

impl Source {
    pub fn name(&self) -> &str {
        match self {
            Source::App(app) => &app.name,
            Source::AllSound => "All sound",
        }
    }
}

/// The first configured app that is using the microphone, or all sound if none is.
pub fn choose_source(apps: &[MeetingApp], running: &[AudioProcess]) -> Source {
    apps.iter().find(|app| app.uses_microphone(running)).map_or(Source::AllSound, |app| Source::App(app.clone()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeetingStatus {
    Recording,
    Recorded,
    /// The app stopped unexpectedly; the audio up to that point is kept.
    Interrupted,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Meeting {
    pub status: MeetingStatus,
    pub started_at: ZonedDateTime,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<u64>,
    /// Set by the user when detection gets it wrong.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<Language>,
    /// English unless the user sets another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_language: Option<Language>,
    /// Set by the user to never have the audio offered for deletion.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep: bool,
    pub source: Source,
}

impl Meeting {
    pub fn begin(source: Source, started_at: ZonedDateTime) -> Self {
        Self {
            status: MeetingStatus::Recording,
            started_at,
            duration_seconds: None,
            language: None,
            summary_language: None,
            keep: false,
            source,
        }
    }

    pub fn finish(&mut self, duration_seconds: u64) {
        self.status = MeetingStatus::Recorded;
        self.duration_seconds = Some(duration_seconds);
    }

    /// Whether the audio is older than the retention period.
    pub fn is_expired(&self, now: &ZonedDateTime, keep_days: u32) -> bool {
        let age = now.timestamp().as_second() - self.started_at.timestamp().as_second();
        !self.keep && age > i64::from(keep_days) * 24 * 60 * 60
    }

    /// For example "2026-12-27 1430 Zoom".
    pub fn folder_name(&self) -> String {
        format!("{} {}", self.started_at.strftime("%Y-%m-%d %H%M"), self.source.name().replace(['/', ':'], "-"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Config;

    fn process(bundle_id: &str, uses_microphone: bool) -> AudioProcess {
        AudioProcess { bundle_id: bundle_id.into(), uses_microphone }
    }

    #[test]
    fn picks_the_app_that_uses_the_microphone() {
        let running = [process("us.zoom.xos", false), process("com.google.Chrome.helper", true)];
        assert_eq!(choose_source(&Config::default().meeting_apps, &running).name(), "Chrome");
    }

    #[test]
    fn falls_back_to_all_sound() {
        let running = [process("us.zoom.xos", false), process("com.apple.VoiceMemos", true)];
        assert_eq!(choose_source(&Config::default().meeting_apps, &running), Source::AllSound);
    }

    #[test]
    fn audio_expires_unless_kept() {
        let at = |time: &str| format!("{time}T14:30:00+02:00[Asia/Jerusalem]").parse::<ZonedDateTime>().unwrap();
        let mut meeting = Meeting::begin(Source::AllSound, at("2026-01-01"));
        assert!(!meeting.is_expired(&at("2026-01-31"), 30));
        assert!(meeting.is_expired(&at("2026-02-01"), 30));
        meeting.keep = true;
        assert!(!meeting.is_expired(&at("2027-01-01"), 30));
    }

    #[test]
    fn folder_name_is_safe_and_readable() {
        let app = MeetingApp { name: "A/B: C".into(), bundle_prefix: "x".into() };
        let meeting = Meeting::begin(Source::App(app), "2026-12-27T14:30:59+02:00[Asia/Jerusalem]".parse().unwrap());
        assert_eq!(meeting.folder_name(), "2026-12-27 1430 A-B- C");
    }
}
