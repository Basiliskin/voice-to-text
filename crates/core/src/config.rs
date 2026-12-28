use crate::MeetingApp;
use serde::Deserialize;
use std::path::PathBuf;

/// User settings. Every field is optional in the file.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// A leading `~/` means the home folder.
    pub meetings_dir: PathBuf,
    /// In order of preference, when several use the microphone at once.
    pub meeting_apps: Vec<MeetingApp>,
}

impl Default for Config {
    fn default() -> Self {
        let app =
            |name: &str, bundle_prefix: &str| MeetingApp { name: name.into(), bundle_prefix: bundle_prefix.into() };
        Self {
            meetings_dir: "~/Meetings".into(),
            meeting_apps: vec![
                app("Zoom", "us.zoom."),
                app("Teams", "com.microsoft.teams"),
                app("Slack", "com.tinyspeck.slackmacgap"),
                app("WhatsApp", "net.whatsapp.WhatsApp"),
                app("Telegram", "com.tdesktop.Telegram"),
                app("Chrome", "com.google.Chrome"),
            ],
        }
    }
}
