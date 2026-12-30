use crate::Language;
use std::{collections::HashMap, fmt};

/// Something said on one track, with times in seconds from the start of the Meeting.
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub from: f64,
    pub to: f64,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speaker {
    Me,
    /// One of the others, counted from 1.
    Numbered(usize),
    /// Someone else, not known who.
    Others,
}

impl fmt::Display for Speaker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Me => f.write_str("Me"),
            Self::Numbered(number) => write!(f, "Speaker {number}"),
            Self::Others => f.write_str("Others"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub speaker: Speaker,
    pub segment: Segment,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Transcript {
    pub language: Language,
    pub lines: Vec<Line>,
}

/// Recognition times are not exact, so an echo may seem to start a little earlier or later.
const ECHO_SLACK: f64 = 2.0;
/// Share of a line's words that must also be in the simultaneous speech of others.
const ECHO_SIMILARITY: f64 = 0.7;

impl Transcript {
    /// Joins both tracks in time order, without "Me" lines that only echo the others.
    pub fn merge(language: Language, me: Vec<Segment>, others: Vec<(Speaker, Segment)>) -> Self {
        let mut lines: Vec<Line> = me
            .into_iter()
            .filter(|segment| !is_echo(segment, &others))
            .map(|segment| Line { speaker: Speaker::Me, segment })
            .collect();
        lines.extend(others.into_iter().map(|(speaker, segment)| Line { speaker, segment }));
        lines.retain(|line| !line.segment.text.trim().is_empty());
        lines.sort_by(|a, b| a.segment.from.total_cmp(&b.segment.from));
        Self { language, lines }
    }
}

impl fmt::Display for Transcript {
    /// Markdown. Blank lines keep every line a paragraph of its own.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "# Transcript\n\nLanguage: {:?}", self.language)?;
        if self.lines.is_empty() {
            writeln!(f, "\nNo speech was found.")?;
        }
        for Line { speaker, segment } in &self.lines {
            let s = segment.from.max(0.0) as u64;
            let (hours, minutes, seconds) = (s / 3600, s / 60 % 60, s % 60);
            writeln!(f, "\n[{hours:02}:{minutes:02}:{seconds:02}] **{speaker}:** {}", segment.text.trim())?;
        }
        Ok(())
    }
}

fn is_echo(me: &Segment, others: &[(Speaker, Segment)]) -> bool {
    let mut heard: HashMap<String, usize> = HashMap::new();
    for other in others.iter().map(|(_, o)| o).filter(|o| o.from - ECHO_SLACK < me.to && o.to + ECHO_SLACK > me.from) {
        words(&other.text).for_each(|w| *heard.entry(w).or_default() += 1);
    }
    let (mut total, mut repeated) = (0, 0);
    for word in words(&me.text) {
        total += 1;
        if let Some(left @ 1..) = heard.get_mut(&word) {
            *left -= 1;
            repeated += 1;
        }
    }
    // A single word such as "yes" is often a genuine reply that others also said.
    total >= 2 && repeated as f64 >= total as f64 * ECHO_SIMILARITY
}

fn words(text: &str) -> impl Iterator<Item = String> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(from: f64, to: f64, text: &str) -> Segment {
        Segment { from, to, text: text.into() }
    }

    fn merged(me: Vec<Segment>, others: Vec<Segment>) -> Vec<(Speaker, String)> {
        let others = others.into_iter().map(|segment| (Speaker::Others, segment)).collect();
        let lines = Transcript::merge(Language::English, me, others).lines;
        lines.into_iter().map(|l| (l.speaker, l.segment.text)).collect()
    }

    #[test]
    fn drops_echoes_but_keeps_real_speech() {
        let others = vec![say(10.0, 14.0, "Let's move the release to Wednesday."), say(15.0, 16.0, "Yes.")];
        let me = vec![
            say(10.4, 14.1, "let's move the released to Wednesday"), // echo, slightly misheard
            say(15.0, 16.0, "Yes."),
            say(60.0, 64.0, "Let's move the release to Wednesday."), // repeated later on purpose
        ];
        assert_eq!(
            merged(me, others),
            [
                (Speaker::Others, "Let's move the release to Wednesday.".into()),
                (Speaker::Me, "Yes.".into()),
                (Speaker::Others, "Yes.".into()),
                (Speaker::Me, "Let's move the release to Wednesday.".into()),
            ]
        );
    }

    #[test]
    fn an_echo_split_differently_is_still_dropped() {
        let others = vec![say(0.0, 3.0, "Сервер почти заполнен,"), say(3.0, 6.0, "логи никто не чистит.")];
        assert_eq!(merged(vec![say(0.1, 6.1, "Сервер почти заполнен логи никто не чистит")], others).len(), 2);
    }

    #[test]
    fn renders_markdown() {
        let others = vec![(Speaker::Numbered(2), say(3730.0, 3731.0, "כן"))];
        let transcript = Transcript::merge(Language::Hebrew, vec![say(3725.9, 3727.0, " שלום ")], others);
        assert_eq!(
            transcript.to_string(),
            "# Transcript\n\nLanguage: Hebrew\n\n[01:02:05] **Me:** שלום\n\n[01:02:10] **Speaker 2:** כן\n"
        );
        assert!(Transcript::merge(Language::English, vec![], vec![]).to_string().contains("No speech"));
    }
}
