use anyhow::{Context, Result};
use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
};
use voice_to_text_core::{Config, DEFAULT_PROMPT};

const FOLDER: &str = ".config/voice-to-text";

/// Reads `~/.config/voice-to-text/config.toml`; a missing file means the defaults.
pub fn load_config() -> Result<Config> {
    let home = std::env::home_dir().context("no home folder")?;
    read(&home.join(FOLDER).join("config.toml"), &home)
}

/// The user's own summary prompt from `summary-prompt.txt` next to the settings, or the built-in one.
pub fn load_prompt() -> Result<String> {
    let path = std::env::home_dir().context("no home folder")?.join(FOLDER).join("summary-prompt.txt");
    match std::fs::read_to_string(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(DEFAULT_PROMPT.into()),
        prompt => prompt.with_context(|| format!("cannot read {}", path.display())),
    }
}

fn read(path: &Path, home: &Path) -> Result<Config> {
    let mut config: Config = match std::fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).with_context(|| format!("invalid settings in {}", path.display()))?,
        Err(e) if e.kind() == ErrorKind::NotFound => Config::default(),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
    };
    config.meetings_dir = expand(&config.meetings_dir, home);
    Ok(config)
}

fn expand(path: &Path, home: &Path) -> PathBuf {
    path.strip_prefix("~").map_or_else(|_| path.to_owned(), |rest| home.join(rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_defaults_and_set_fields_win() {
        let dir = tempfile::tempdir().unwrap();
        let (path, home) = (dir.path().join("config.toml"), Path::new("/Users/x"));
        assert_eq!(read(&path, home).unwrap().meetings_dir, Path::new("/Users/x/Meetings"));

        std::fs::write(&path, "meetings_dir = \"/data\"").unwrap();
        let config = read(&path, home).unwrap();
        assert_eq!(config.meetings_dir, Path::new("/data"));
        assert_eq!(config.meeting_apps, Config::default().meeting_apps);

        std::fs::write(&path, "meeting_dir = \"/typo\"").unwrap();
        assert!(read(&path, home).is_err());
    }
}
