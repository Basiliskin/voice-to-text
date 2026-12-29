use serde::{Deserialize, Serialize};

/// The main language of a Meeting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    English,
    Russian,
    Hebrew,
}

impl Language {
    pub const ALL: [Self; 3] = [Self::English, Self::Russian, Self::Hebrew];

    /// ISO 639-1.
    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Russian => "ru",
            Self::Hebrew => "he",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.code() == code)
    }
}
