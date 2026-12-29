use std::{
    io::Read,
    process::{Child, Command, Stdio},
};

/// Runs the bundled command line tool, which transcribes every waiting meeting.
/// A separate process gives all model memory back when done, and cannot crash the recorder.
#[derive(Default)]
pub struct Transcriber {
    worker: Option<Child>,
    problem: Option<String>,
}

impl Transcriber {
    pub fn start(&mut self) {
        if self.worker.is_some() {
            return;
        }
        self.problem = None;
        let tool = std::env::current_exe().map(|exe| exe.with_file_name("voice-to-text"));
        let worker = tool.and_then(|tool| {
            // Low priority, so the Mac stays responsive.
            Command::new("/usr/bin/nice")
                .args(["-n", "10"])
                .arg(tool)
                .arg("transcribe")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
        });
        match worker {
            Ok(worker) => self.worker = Some(worker),
            Err(error) => self.problem = Some(format!("Cannot start transcription: {error}")),
        }
    }

    /// Safe at any time: a transcript is saved only when complete, and the meeting waits.
    pub fn cancel(&mut self) {
        if let Some(mut worker) = self.worker.take() {
            let _ = worker.kill();
            let _ = worker.wait();
        }
    }

    pub fn is_running(&mut self) -> bool {
        let Some(worker) = &mut self.worker else { return false };
        let Ok(Some(result)) = worker.try_wait() else { return true };
        let mut output = String::new();
        if let Some(mut stderr) = worker.stderr.take() {
            let _ = stderr.read_to_string(&mut output);
        }
        if !result.success() {
            // The first line names the cause; later ones only count failures.
            let cause = output.lines().next().unwrap_or("unknown error");
            self.problem = Some(format!("Transcription failed: {cause}"));
        }
        self.worker = None;
        false
    }

    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }
}
