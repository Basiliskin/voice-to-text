use crate::{Segment, Speaker};

/// A stretch of one voice on the Others Track, in seconds from the start of the Meeting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Turn {
    pub from: f64,
    pub to: f64,
    /// Tells voices apart. Means nothing beyond that.
    pub voice: usize,
}

/// The moments when someone else takes over. Interjections do not count: they would
/// only break up the sentence they fall into.
pub fn changes(turns: &[Turn]) -> Vec<f64> {
    const INTERJECTION: f64 = 1.0;
    let mut long: Vec<Turn> = Vec::new();
    // Pauses inside a sentence also end a turn.
    for turn in turns {
        match long.iter_mut().rev().find(|t| t.voice == turn.voice) {
            Some(last) if turn.from - last.to < 0.5 => last.to = last.to.max(turn.to),
            _ => long.push(*turn),
        }
    }
    long.retain(|turn| turn.to - turn.from >= INTERJECTION);
    long.sort_by(|a, b| a.from.total_cmp(&b.from));
    let mut changes = Vec::new();
    let mut current: Option<Turn> = None;
    for next in long {
        match current {
            // Said while the current speaker went on.
            Some(turn) if next.to <= turn.to => continue,
            Some(turn) if next.voice != turn.voice => changes.push((turn.to + next.from) / 2.0),
            _ => {}
        }
        current = Some(next);
    }
    changes
}

/// Says who spoke each line. Numbers follow the order in which people first appear.
pub fn attribute(lines: Vec<Segment>, turns: &[Turn]) -> Vec<(Speaker, Segment)> {
    let mut heard: Vec<usize> = Vec::new();
    let mut speaker = |line: &Segment| {
        let Some(voice) = voice_of(line, turns) else { return Speaker::Others };
        let index = heard.iter().position(|v| *v == voice).unwrap_or_else(|| {
            heard.push(voice);
            heard.len() - 1
        });
        Speaker::Numbered(index + 1)
    };
    lines.into_iter().map(|line| (speaker(&line), line)).collect()
}

/// The voice heard longest during the line, or else the nearest one.
fn voice_of(line: &Segment, turns: &[Turn]) -> Option<usize> {
    let mut heard: Vec<(usize, f64)> = Vec::new();
    for turn in turns {
        let shared = turn.to.min(line.to) - turn.from.max(line.from);
        if shared > 0.0 {
            match heard.iter_mut().find(|(voice, _)| *voice == turn.voice) {
                Some((_, total)) => *total += shared,
                None => heard.push((turn.voice, shared)),
            }
        }
    }
    let longest = heard.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|(voice, _)| voice);
    let distance = |turn: &Turn| (turn.from - line.to).max(line.from - turn.to);
    longest.or_else(|| turns.iter().min_by(|a, b| distance(a).total_cmp(&distance(b))).map(|turn| turn.voice))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interjections_and_pauses_are_not_changes() {
        let turn = |from, to, voice| Turn { from, to, voice };
        let turns = [
            turn(0.0, 2.0, 0),
            turn(2.2, 6.0, 0),  // after a pause
            turn(3.0, 3.4, 1),  // "yes"
            turn(6.5, 9.0, 1),  // takes over
            turn(8.0, 12.0, 0), // interrupts
        ];
        assert_eq!(changes(&turns), [6.25, 8.5]);
    }

    #[test]
    fn numbers_people_in_order_of_appearance() {
        let line = |from, to| Segment { from, to, text: String::new() };
        let turn = |from, to, voice| Turn { from, to, voice };
        let turns = [turn(0.0, 4.0, 7), turn(3.5, 9.0, 2), turn(9.0, 9.5, 7), turn(9.6, 12.0, 2)];
        let lines = vec![line(0.0, 4.0), line(4.0, 12.0), line(20.0, 21.0), line(1.0, 2.0)];
        let speakers: Vec<_> = attribute(lines, &turns).into_iter().map(|(speaker, _)| speaker).collect();
        assert_eq!(speakers, [1, 2, 2, 1].map(Speaker::Numbered));
        assert_eq!(attribute(vec![line(0.0, 1.0)], &[])[0].0, Speaker::Others);
    }
}
