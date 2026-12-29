use crate::{Language, MeetingLibrary, Notes, Summarizer, Summary, summary::spoken_lines};
use anyhow::{Result, ensure};
use std::path::Path;

/// What the summary model is told. `{language}` is replaced by the language of the notes.
pub const DEFAULT_PROMPT: &str = include_str!("summary_prompt.txt");

const MERGE: &str = "\n\nThe input is not a transcript but the notes of consecutive parts of one meeting, in order. \
    Combine them into the notes of the whole meeting. Join items that say the same. When a later part changes, \
    answers or settles something, keep only the final state: an action item that a later part shows as done is left out. \
    Do not drop any other decision or action item. Join related topics into at most eight.";

/// Bytes of text the model reads at once: about 15 minutes of speech. A small model
/// overlooks things in longer texts, and more would need more memory.
const PART: usize = 16_000;

/// Creates the Summary of one Meeting, replacing an earlier one.
pub fn summarize_meeting(
    library: &dyn MeetingLibrary,
    summarizer: &dyn Summarizer,
    prompt: &str,
    folder: &Path,
) -> Result<Summary> {
    let language = library.load(folder)?.summary_language.unwrap_or(Language::English);
    let transcript = library.transcript(folder)?;
    let speech: Vec<&str> = spoken_lines(&transcript).collect();
    let notes = if speech.is_empty() {
        // A model asked about nothing would invent something.
        Notes { overview: "No speech was found.".into(), ..Notes::default() }
    } else {
        summarize(summarizer, &prompt.replace("{language}", &format!("{language:?}")), &speech)?
    };
    let summary = Summary::check(language, notes, &transcript);
    library.save_summary(folder, &summary)?;
    Ok(summary)
}

fn summarize(summarizer: &dyn Summarizer, prompt: &str, speech: &[&str]) -> Result<Notes> {
    let mut parts = split(speech.iter().copied());
    let mut instructions = prompt.to_owned();
    while parts.len() > 1 {
        let notes: Vec<String> = parts
            .iter()
            .map(|part| Ok(summarizer.summarize(&instructions, part)?.to_string()))
            .collect::<Result<_>>()?;
        let merged = split(notes.iter().flat_map(|n| n.lines()));
        ensure!(merged.len() < parts.len(), "the notes of the parts are too long to combine");
        parts = merged;
        instructions = format!("{prompt}{MERGE}");
    }
    summarizer.summarize(&instructions, &parts[0])
}

/// Joins lines into parts of limited size. Never cuts a line.
fn split<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    for line in lines {
        match parts.last_mut() {
            Some(part) if part.len() + line.len() < PART => {
                part.push('\n');
                part.push_str(line);
            }
            _ => parts.push(line.to_owned()),
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Note;
    use std::cell::RefCell;

    /// Notes the first timestamp of what it is given.
    #[derive(Default)]
    struct Fake {
        asked: RefCell<Vec<(bool, usize)>>,
    }

    impl Summarizer for Fake {
        fn summarize(&self, instructions: &str, text: &str) -> Result<Notes> {
            self.asked.borrow_mut().push((instructions.contains(MERGE), text.len()));
            let at = text.split_once('[').unwrap().1[..8].to_owned();
            Ok(Notes { decisions: vec![Note { text: "x".into(), at }], ..Notes::default() })
        }
    }

    #[test]
    fn a_short_meeting_is_read_once() {
        let fake = Fake::default();
        summarize(&fake, "", &["[00:00:01] **Me:** Hi", "[00:00:02] **Others:** Hi"]).unwrap();
        assert_eq!(fake.asked.into_inner(), [(false, 47)]);
    }

    #[test]
    fn a_long_meeting_is_read_in_parts_and_then_combined() {
        let fake = Fake::default();
        let line = format!("[00:00:01] **Me:** {}", "слово ".repeat(100));
        let notes = summarize(&fake, "", &vec![line.as_str(); 30]).unwrap();
        let asked = fake.asked.into_inner();
        assert!(asked.iter().all(|(_, size)| *size <= PART));
        assert_eq!(asked.iter().map(|(merging, _)| *merging).collect::<Vec<_>>(), [false, false, false, true]);
        assert_eq!(notes.decisions[0].at, "00:00:01");
    }
}
