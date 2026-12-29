use std::{
    io::Read,
    os::unix::process::CommandExt,
    process::{Child, Command, Stdio},
};

/// Runs the bundled command line tool, which transcribes and summarizes every waiting meeting.
/// A separate process gives all model memory back when done, and cannot crash the recorder.
#[derive(Default)]
pub struct Processor {
    worker: Option<Child>,
    problem: Option<String>,
}

impl Processor {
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
                .arg("process")
                // A group of its own, so that cancelling also stops the model server it starts.
                .process_group(0)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
        });
        match worker {
            Ok(worker) => self.worker = Some(worker),
            Err(error) => self.problem = Some(format!("Cannot start processing: {error}")),
        }
    }

    /// Safe at any time: results are saved only when complete, and the meeting waits.
    pub fn cancel(&mut self) {
        if let Some(mut worker) = self.worker.take() {
            // SAFETY: plain system call. The worker was not waited for yet, so its ID is still its own.
            unsafe { libc::killpg(worker.id() as i32, libc::SIGKILL) };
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
            self.problem = Some(format!("Processing failed: {cause}"));
        }
        self.worker = None;
        false
    }

    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }
}
