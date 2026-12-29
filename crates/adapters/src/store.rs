use anyhow::{Context, Result, bail};
use std::{
    fs::{self, File, TryLockError},
    io::BufWriter,
    path::{Path, PathBuf},
};
use voice_to_text_core::{
    Frame, Meeting, MeetingLibrary, MeetingStatus, MeetingStore, SAMPLE_RATE, Summary, TrackFiles, TrackWriter,
    Transcript,
};

const MEETING_FILE: &str = "meeting.toml";
const ME: &str = "me.wav";
const OTHERS: &str = "others.wav";
const TRANSCRIPT: &str = "transcript.md";
const SUMMARY: &str = "summary.md";

/// One plain folder per Meeting.
pub struct FileStore {
    root: PathBuf,
}

impl FileStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Marks recordings cut off by a crash as interrupted. Returns their folders.
    pub fn recover_interrupted(&self) -> Result<Vec<PathBuf>> {
        if !self.root.exists() {
            return Ok(vec![]);
        }
        // While another process records, its Meeting is not interrupted.
        let Some(_lock) = self.lock()? else { return Ok(vec![]) };
        let mut recovered = Vec::new();
        for (folder, mut meeting) in self.meetings()? {
            if meeting.status == MeetingStatus::Recording {
                meeting.status = MeetingStatus::Interrupted;
                let audio = hound::WavReader::open(folder.join(ME)).ok();
                meeting.duration_seconds = audio.map(|a| (a.duration() / SAMPLE_RATE) as u64);
                self.save(&folder, &meeting)?;
                recovered.push(folder);
            }
        }
        Ok(recovered)
    }

    /// Finished recordings without a transcript, oldest first.
    pub fn untranscribed(&self) -> Result<Vec<PathBuf>> {
        self.finished_without(TRANSCRIPT)
    }

    /// Meetings with a transcript but no summary, oldest first.
    pub fn unsummarized(&self) -> Result<Vec<PathBuf>> {
        let mut folders = self.finished_without(SUMMARY)?;
        folders.retain(|folder| folder.join(TRANSCRIPT).exists());
        Ok(folders)
    }

    fn finished_without(&self, file: &str) -> Result<Vec<PathBuf>> {
        let pending = |(folder, meeting): (PathBuf, Meeting)| {
            let waiting = meeting.status != MeetingStatus::Recording && !folder.join(file).exists();
            waiting.then_some(folder)
        };
        Ok(self.meetings()?.into_iter().filter_map(pending).collect())
    }

    /// Folders that are not ours, or were edited by hand into something else, are left out.
    fn meetings(&self) -> Result<Vec<(PathBuf, Meeting)>> {
        if !self.root.exists() {
            return Ok(vec![]);
        }
        let mut meetings = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let folder = entry?.path();
            if let Ok(meeting) = self.load(&folder) {
                meetings.push((folder, meeting));
            }
        }
        meetings.sort_by(|a, b| a.1.started_at.cmp(&b.1.started_at));
        Ok(meetings)
    }

    /// Held while recording. The system releases it even if the process crashes.
    fn lock(&self) -> Result<Option<File>> {
        let file = File::create(self.root.join(".recording.lock"))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(e)) => Err(e.into()),
        }
    }

    fn create_folder(&self, name: &str) -> Result<PathBuf> {
        for n in 1.. {
            let folder = self.root.join(if n == 1 { name.to_owned() } else { format!("{name} ({n})") });
            match fs::create_dir(&folder) {
                Ok(()) => return Ok(folder),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e).with_context(|| format!("cannot create {}", folder.display())),
            }
        }
        unreachable!()
    }
}

impl MeetingStore for FileStore {
    fn create(&self, meeting: &Meeting) -> Result<(PathBuf, Box<dyn TrackWriter>)> {
        fs::create_dir_all(&self.root).with_context(|| format!("cannot create {}", self.root.display()))?;
        let Some(lock) = self.lock()? else { bail!("another recording is already running") };
        let folder = self.create_folder(&meeting.folder_name())?;
        self.save(&folder, meeting)?;
        let tracks = WavTracks { me: wav(&folder.join(ME))?, others: wav(&folder.join(OTHERS))?, _lock: lock };
        Ok((folder, Box::new(tracks)))
    }

    fn save(&self, folder: &Path, meeting: &Meeting) -> Result<()> {
        replace(&folder.join(MEETING_FILE), &toml::to_string(meeting)?)
    }
}

impl MeetingLibrary for FileStore {
    fn load(&self, folder: &Path) -> Result<Meeting> {
        let path = folder.join(MEETING_FILE);
        let text = fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("invalid contents in {}", path.display()))
    }

    fn tracks(&self, folder: &Path) -> TrackFiles {
        TrackFiles { me: folder.join(ME), others: folder.join(OTHERS) }
    }

    fn save_transcript(&self, folder: &Path, transcript: &Transcript) -> Result<()> {
        replace(&folder.join(TRANSCRIPT), &transcript.to_string())
    }

    fn transcript(&self, folder: &Path) -> Result<String> {
        let path = folder.join(TRANSCRIPT);
        fs::read_to_string(&path).with_context(|| format!("no transcript: cannot read {}", path.display()))
    }

    fn save_summary(&self, folder: &Path, summary: &Summary) -> Result<()> {
        replace(&folder.join(SUMMARY), &summary.to_string())
    }
}

/// Written aside and renamed, so a crash cannot leave half a file.
fn replace(path: &Path, contents: &str) -> Result<()> {
    let temporary = path.with_extension("new");
    fs::write(&temporary, contents)?;
    fs::rename(&temporary, path).with_context(|| format!("cannot write {}", path.display()))
}

type Wav = hound::WavWriter<BufWriter<File>>;

/// Dropping it completes both files.
struct WavTracks {
    me: Wav,
    others: Wav,
    _lock: File,
}

fn wav(path: &Path) -> Result<Wav> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    hound::WavWriter::create(path, spec).with_context(|| format!("cannot create {}", path.display()))
}

impl TrackWriter for WavTracks {
    fn write(&mut self, frames: &[Frame]) -> Result<()> {
        let to_i16 = |s: f32| (s.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
        for frame in frames {
            self.me.write_sample(to_i16(frame.me))?;
            self.others.write_sample(to_i16(frame.others))?;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<()> {
        // Also rewrites the header, which makes the file readable up to here.
        self.me.flush()?;
        Ok(self.others.flush()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voice_to_text_core::Source;

    fn meeting() -> Meeting {
        Meeting::begin(Source::AllSound, "2026-12-27T14:30:00+02:00[Asia/Jerusalem]".parse().unwrap())
    }

    fn load(folder: &Path) -> Meeting {
        FileStore::new("").load(folder).unwrap()
    }

    #[test]
    fn a_meeting_waits_for_a_transcript_and_then_a_summary() {
        let root = tempfile::tempdir().unwrap();
        let store = FileStore::new(root.path());
        fs::create_dir(root.path().join("not a meeting")).unwrap();
        let (folder, _tracks) = store.create(&meeting()).unwrap();
        assert!(store.untranscribed().unwrap().is_empty(), "still recording");
        let mut finished = meeting();
        finished.finish(5);
        store.save(&folder, &finished).unwrap();
        assert_eq!(store.untranscribed().unwrap(), std::slice::from_ref(&folder));
        assert!(store.unsummarized().unwrap().is_empty(), "nothing to summarize yet");
        let transcript = Transcript::merge(voice_to_text_core::Language::English, vec![], vec![]);
        store.save_transcript(&folder, &transcript).unwrap();
        assert!(store.untranscribed().unwrap().is_empty());
        assert_eq!(store.unsummarized().unwrap(), std::slice::from_ref(&folder));
        let summary = Summary::check(voice_to_text_core::Language::English, Default::default(), "");
        store.save_summary(&folder, &summary).unwrap();
        assert!(store.unsummarized().unwrap().is_empty());
    }

    #[test]
    fn writes_both_tracks_and_the_meeting() {
        let root = tempfile::tempdir().unwrap();
        let store = FileStore::new(root.path().join("Meetings"));
        let (folder, mut tracks) = store.create(&meeting()).unwrap();
        tracks.write(&[Frame { me: 1.0, others: -0.5 }; 10]).unwrap();
        drop(tracks);
        let samples = |name| -> Vec<i16> {
            hound::WavReader::open(folder.join(name)).unwrap().into_samples().map(Result::unwrap).collect()
        };
        assert_eq!((samples(ME), samples(OTHERS)), (vec![32767; 10], vec![-16384; 10]));
        assert_eq!(load(&folder), meeting());
    }

    #[test]
    fn two_meetings_in_one_minute_get_two_folders() {
        let root = tempfile::tempdir().unwrap();
        let store = FileStore::new(root.path());
        let (first, _) = store.create(&meeting()).unwrap();
        let (second, _) = store.create(&meeting()).unwrap();
        assert_ne!(first, second);
        assert!(second.ends_with("2026-12-27 1430 All sound (2)"));
    }

    #[test]
    fn only_one_recording_at_a_time() {
        let root = tempfile::tempdir().unwrap();
        let store = FileStore::new(root.path());
        let (folder, _tracks) = store.create(&meeting()).unwrap();
        assert!(store.create(&meeting()).is_err());
        assert!(store.recover_interrupted().unwrap().is_empty());
        assert_eq!(load(&folder).status, MeetingStatus::Recording);
    }

    #[test]
    fn a_crash_keeps_the_flushed_audio() {
        let root = tempfile::tempdir().unwrap();
        let store = FileStore::new(root.path());
        let (folder, mut tracks) = store.create(&meeting()).unwrap();
        tracks.write(&vec![Frame { me: 0.5, others: 0.5 }; SAMPLE_RATE as usize * 3]).unwrap();
        tracks.flush().unwrap();
        // What a crash leaves behind: the files as they are now, without the final header.
        let crashed = FileStore::new(root.path().join("crashed"));
        let copy = crashed.root().join("meeting");
        fs::create_dir_all(&copy).unwrap();
        for file in [MEETING_FILE, ME, OTHERS] {
            fs::copy(folder.join(file), copy.join(file)).unwrap();
        }
        assert_eq!(crashed.recover_interrupted().unwrap(), std::slice::from_ref(&copy));
        assert_eq!(load(&copy).status, MeetingStatus::Interrupted);
        assert_eq!(load(&copy).duration_seconds, Some(3));
        assert!(crashed.recover_interrupted().unwrap().is_empty());
    }
}
