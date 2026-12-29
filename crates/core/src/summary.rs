use crate::Language;
use serde::Deserialize;
use std::{collections::HashSet, fmt};

/// Notes about a Meeting, or about one part of a long one.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct Notes {
    pub overview: String,
    pub topics: Vec<String>,
    pub decisions: Vec<Note>,
    pub action_items: Vec<ActionItem>,
    pub open_questions: Vec<Note>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Note {
    pub text: String,
    /// Timestamp of the Transcript line that supports it.
    pub at: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ActionItem {
    pub text: String,
    pub owner: String,
    pub due: String,
    pub at: String,
}

/// The finished notes of a Meeting, with every timestamp checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub language: Language,
    pub notes: Notes,
}

impl Summary {
    /// Marks each timestamp that is not in the Transcript as unverified.
    pub fn check(language: Language, mut notes: Notes, transcript: &str) -> Self {
        let known: HashSet<&str> = spoken_lines(transcript).filter_map(timestamp).collect();
        let decisions = notes.decisions.iter_mut().map(|n| &mut n.at);
        let actions = notes.action_items.iter_mut().map(|a| &mut a.at);
        let questions = notes.open_questions.iter_mut().map(|n| &mut n.at);
        for at in decisions.chain(actions).chain(questions) {
            if !known.contains(at.as_str()) {
                at.push_str(", unverified");
            }
        }
        Self { language, notes }
    }
}

/// The lines of a Transcript that hold speech, without its heading.
pub fn spoken_lines(transcript: &str) -> impl Iterator<Item = &str> {
    transcript.lines().map(str::trim).filter(|line| timestamp(line).is_some())
}

/// "00:01:02" from "[00:01:02] **Me:** Hello".
fn timestamp(line: &str) -> Option<&str> {
    let (time, _) = line.strip_prefix('[')?.split_once(']')?;
    let is_time = time.len() == 8 && time.split(':').all(|part| part.len() == 2 && part.parse::<u8>().is_ok());
    is_time.then_some(time)
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "# Summary\n\n{}", self.notes)
    }
}

impl fmt::Display for Notes {
    /// Markdown.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "{}", self.overview.trim())?;
        let note = |n: &Note| format!("{} [{}]", n.text.trim(), n.at);
        let action = |a: &ActionItem| {
            format!("[ ] {} (owner: {}, due: {}) [{}]", a.text.trim(), a.owner.trim(), a.due.trim(), a.at)
        };
        section(f, "Topics", self.topics.iter().map(|t| t.trim().to_owned()))?;
        section(f, "Decisions", self.decisions.iter().map(note))?;
        section(f, "Action items", self.action_items.iter().map(action))?;
        section(f, "Open questions", self.open_questions.iter().map(note))
    }
}

fn section(f: &mut fmt::Formatter<'_>, title: &str, items: impl ExactSizeIterator<Item = String>) -> fmt::Result {
    writeln!(f, "\n## {title}\n")?;
    if items.len() == 0 {
        writeln!(f, "None.")?;
    }
    for item in items {
        writeln!(f, "- {item}")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_timestamps_that_are_not_in_the_transcript() {
        let note = |at: &str| Note { text: "Ship".into(), at: at.into() };
        let action =
            ActionItem { text: "Test".into(), owner: "Me".into(), due: "not stated".into(), at: "00:00:09".into() };
        let notes = Notes {
            overview: "Release.".into(),
            decisions: vec![note("00:00:05"), note("00:00:06")],
            action_items: vec![action],
            ..Notes::default()
        };
        let transcript = "# Transcript\n\n[00:00:05] **Me:** Ship it at [00:00:06]\n\n[00:00:09] **Others:** Ok";
        assert_eq!(
            Summary::check(Language::English, notes, transcript).to_string(),
            "# Summary\n\nRelease.\n\n## Topics\n\nNone.\n\n## Decisions\n\n- Ship [00:00:05]\n\
             - Ship [00:00:06, unverified]\n\n## Action items\n\n\
             - [ ] Test (owner: Me, due: not stated) [00:00:09]\n\n## Open questions\n\nNone.\n"
        );
    }

    #[test]
    fn only_timestamped_lines_are_speech() {
        let text = "# Transcript\n\nLanguage: English\n\n[00:00:05] **Me:** Hi\n[note] mine\n";
        assert_eq!(spoken_lines(text).collect::<Vec<_>>(), ["[00:00:05] **Me:** Hi"]);
    }
}
