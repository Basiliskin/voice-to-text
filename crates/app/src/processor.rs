use crate::interval::Interval;
use std::{
    io::{Read, Result},
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::Duration,
};
use voice_to_text_adapters::{FileStore, current_conditions};
use voice_to_text_core::{Conditions, Config, Obstacle};

const CHECK_INTERVAL: Duration = Duration::from_secs(10);

#[derive(Debug, PartialEq)]
pub enum Processing {
    Off,
    Waiting(Obstacle),
    Running,
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Request {
    /// Once the Mac has battery and memory to spare.
    WhenPossible,
    /// The user asked, so whatever the conditions are.
    Now,
}

struct Worker {
    process: Child,
    request: Request,
}

/// Runs the bundled command line tool, which transcribes and summarizes every waiting meeting.
/// A separate process gives all model memory back when done, and cannot crash the recorder.
pub struct Processor {
    config: Config,
    tool: Result<PathBuf>,
    conditions: fn() -> Option<Conditions>,
    check: Interval,
    request: Option<Request>,
    obstacle: Option<Obstacle>,
    worker: Option<Worker>,
    problem: Option<String>,
}

impl Processor {
    /// Begins with the meetings left over from last time.
    pub fn new(config: Config) -> Self {
        Self {
            config,
            tool: std::env::current_exe().map(|exe| exe.with_file_name("voice-to-text")),
            // Unknown conditions are no reason to never process.
            conditions: || current_conditions().ok(),
            check: Interval::new(CHECK_INTERVAL),
            request: Some(Request::WhenPossible),
            obstacle: None,
            worker: None,
            problem: None,
        }
    }

    pub fn request_now(&mut self) {
        self.request = Some(Request::Now);
    }

    /// Starts, stops or holds back the work. Called again and again.
    pub fn update(&mut self, recording: bool) -> Processing {
        // Recording always goes first: it cannot be repeated, processing can.
        if recording {
            self.cancel();
            self.request.get_or_insert(Request::WhenPossible);
            self.obstacle = None;
            self.check.reset();
            return Processing::Off;
        }
        if self.is_running() {
            self.stop_on_low_battery();
        } else {
            self.start_if_requested();
        }
        match (&self.worker, self.obstacle, &self.problem) {
            (Some(_), ..) => Processing::Running,
            (None, Some(obstacle), _) => Processing::Waiting(obstacle),
            (None, None, Some(problem)) => Processing::Failed(problem.clone()),
            (None, None, None) => Processing::Off,
        }
    }

    /// Safe at any time: results are saved only when complete, and the meeting waits.
    pub fn cancel(&mut self) {
        if let Some(Worker { mut process, .. }) = self.worker.take() {
            // SAFETY: plain system call. The worker was not waited for yet, so its ID is still its own.
            unsafe { libc::killpg(process.id() as i32, libc::SIGKILL) };
            let _ = process.wait();
        }
    }

    fn stop_on_low_battery(&mut self) {
        // While it runs, another request changes nothing but its urgency.
        let running = self.worker.as_mut().map(|worker| &mut worker.request);
        if let (Some(running), Some(Request::Now)) = (running, self.request) {
            *running = Request::Now;
            self.request = None;
        }
        let automatic = self.worker.as_ref().is_some_and(|worker| worker.request == Request::WhenPossible);
        if !automatic || !self.check.is_due() {
            return;
        }
        self.obstacle = (self.conditions)().and_then(|conditions| conditions.low_battery(&self.config));
        if self.obstacle.is_some() {
            self.cancel();
            self.request = Some(Request::WhenPossible);
        }
    }

    fn start_if_requested(&mut self) {
        let Some(request) = self.request else { return };
        if request == Request::WhenPossible {
            if !self.check.is_due() {
                return;
            }
            // If the folder cannot be read, the tool reports why.
            let waiting = FileStore::new(&self.config.meetings_dir).has_unprocessed().unwrap_or(true);
            self.obstacle =
                (self.conditions)().filter(|_| waiting).and_then(|conditions| conditions.obstacle(&self.config));
            if !waiting {
                self.request = None;
                self.problem = None;
            }
            if !waiting || self.obstacle.is_some() {
                return;
            }
        }
        self.request = None;
        self.obstacle = None;
        self.problem = None;
        match self.spawn() {
            Ok(process) => self.worker = Some(Worker { process, request }),
            Err(error) => self.problem = Some(format!("Cannot start processing: {error}")),
        }
    }

    fn spawn(&self) -> Result<Child> {
        let tool = self.tool.as_ref().map_err(|error| std::io::Error::new(error.kind(), error.to_string()))?;
        // Low priority, so the Mac stays responsive.
        Command::new("/usr/bin/nice")
            .args(["-n", "10"])
            .arg(tool)
            .arg("process")
            // A group of its own, so that cancelling also stops the model server it starts.
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
    }

    fn is_running(&mut self) -> bool {
        let Some(Worker { process, .. }) = &mut self.worker else { return false };
        let Ok(Some(result)) = process.try_wait() else { return true };
        let mut output = String::new();
        if let Some(mut stderr) = process.stderr.take() {
            let _ = stderr.read_to_string(&mut output);
        }
        if !result.success() {
            // The first line names the cause; later ones only count failures.
            let cause = output.lines().next().unwrap_or("unknown error");
            self.problem = Some(format!("Processing failed: {cause}"));
        }
        self.worker = None;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt, path::Path};

    const GOOD: fn() -> Option<Conditions> = || Some(Conditions { free_memory_gb: 20.0, battery_percent: None });
    const LOW_BATTERY: fn() -> Option<Conditions> =
        || Some(Conditions { free_memory_gb: 20.0, battery_percent: Some(5) });
    const LOW_MEMORY: fn() -> Option<Conditions> = || Some(Conditions { free_memory_gb: 1.0, battery_percent: None });

    /// A tool that never finishes, and one meeting to work on.
    fn processor(dir: &Path, conditions: fn() -> Option<Conditions>) -> Processor {
        let tool = dir.join("tool");
        fs::write(&tool, "#!/bin/sh\nexec sleep 60\n").unwrap();
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        let meetings_dir = dir.join("Meetings");
        fs::create_dir_all(meetings_dir.join("one")).unwrap();
        fs::write(
            meetings_dir.join("one/meeting.toml"),
            "started_at = \"2026-12-29T14:30:00+02:00[Asia/Jerusalem]\"\nstatus = \"recorded\"\nsource = \"all_sound\"\n",
        )
        .unwrap();
        let config = Config { meetings_dir, ..Config::default() };
        let check = Interval::new(Duration::ZERO);
        Processor { tool: Ok(tool), conditions, check, ..Processor::new(config) }
    }

    #[test]
    fn waits_for_good_conditions_unless_the_user_asks() {
        let dir = tempfile::tempdir().unwrap();
        let mut processor = processor(dir.path(), LOW_MEMORY);
        assert_eq!(processor.update(false), Processing::Waiting(Obstacle::Memory { free_gb: 1.0 }));
        processor.conditions = GOOD;
        assert_eq!(processor.update(false), Processing::Running);
        // The models use memory themselves.
        processor.conditions = LOW_MEMORY;
        assert_eq!(processor.update(false), Processing::Running);
        processor.conditions = LOW_BATTERY;
        assert_eq!(processor.update(false), Processing::Waiting(Obstacle::Battery { percent: 5 }));
        processor.request_now();
        assert_eq!(processor.update(false), Processing::Running);
        assert_eq!(processor.update(false), Processing::Running);
        processor.cancel();
    }

    #[test]
    fn recording_interrupts_and_processing_resumes() {
        let dir = tempfile::tempdir().unwrap();
        let mut processor = processor(dir.path(), GOOD);
        assert_eq!(processor.update(false), Processing::Running);
        assert_eq!(processor.update(true), Processing::Off);
        assert!(processor.worker.is_none());
        assert_eq!(processor.update(false), Processing::Running);
        processor.cancel();
    }

    #[test]
    fn nothing_starts_or_waits_without_meetings() {
        let dir = tempfile::tempdir().unwrap();
        let mut processor = processor(dir.path(), LOW_BATTERY);
        fs::remove_dir_all(dir.path().join("Meetings")).unwrap();
        assert_eq!(processor.update(false), Processing::Off);
        assert_eq!(processor.request, None);
    }
}
