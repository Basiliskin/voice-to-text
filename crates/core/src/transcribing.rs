use crate::{
    Language, MeetingLibrary, MeetingStatus, Segment, SpeakerSeparator, SpeechRecognizer, Transcript,
    speakers::{attribute, changes},
};
use anyhow::{Result, ensure};
use std::path::Path;

/// Both tracks of one Meeting as text.
#[derive(Debug, Clone, PartialEq)]
pub struct RecognizedSpeech {
    pub language: Language,
    pub me: Vec<Segment>,
    pub others: Vec<Segment>,
}

/// Creates the Transcript of one Meeting, replacing an earlier one.
pub fn transcribe_meeting(
    library: &dyn MeetingLibrary,
    separator: &dyn SpeakerSeparator,
    recognizer: &dyn SpeechRecognizer,
    folder: &Path,
) -> Result<Transcript> {
    let meeting = library.load(folder)?;
    ensure!(meeting.status != MeetingStatus::Recording, "this meeting is still being recorded");
    let tracks = library.tracks(folder);
    let turns = separator.separate(&tracks.others)?;
    let speech = recognizer.recognize(&tracks, &changes(&turns), meeting.language)?;
    let transcript = Transcript::merge(speech.language, speech.me, attribute(speech.others, &turns));
    library.save_transcript(folder, &transcript)?;
    Ok(transcript)
}
