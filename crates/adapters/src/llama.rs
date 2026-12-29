use crate::models;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    fs::File,
    net::TcpListener,
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use voice_to_text_core::{ModelFile, Notes, Summarizer};

/// Tokens for the instructions, one part of the text and the answer together.
const CONTEXT: usize = 16_384;
/// Without thinking first, the model kept outdated decisions when combining parts.
const LONGEST_THINKING: usize = 4_096;
const LONGEST_ANSWER: usize = LONGEST_THINKING + 4_096;
const START_LIMIT: Duration = Duration::from_secs(120);
const ANSWER_LIMIT: Duration = Duration::from_secs(600);

/// Runs a GGUF model with llama.cpp's server, reachable only from this Mac.
/// Starts on first use; dropping it frees the model's memory.
pub struct LlamaServer {
    program: PathBuf,
    model: ModelFile,
    running: RefCell<Option<Running>>,
}

struct Running {
    process: Child,
    url: String,
    http: ureq::Agent,
}

impl LlamaServer {
    pub fn new(program: impl Into<PathBuf>, model: ModelFile) -> Self {
        Self { program: program.into(), model, running: RefCell::default() }
    }

    fn start(&self) -> Result<Running> {
        let model = models::locate(&self.model)?;
        ensure!(
            self.program.is_file(),
            "{} is missing. Install it with: brew install llama.cpp",
            self.program.display()
        );
        let log_path = std::env::temp_dir().join("voice-to-text-llama-server.log");
        let log = File::create(&log_path)?;
        let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
        let process = Command::new(&self.program)
            .arg("--model")
            .arg(model)
            .args(["--host", "127.0.0.1", "--port", &port.to_string(), "--offline", "--no-ui"])
            .args(["--ctx-size", &CONTEXT.to_string(), "--parallel", "1", "--gpu-layers", "99"])
            // By default it keeps up to 8 GB of earlier texts, which we never ask about again.
            .args(["--cache-ram", "0", "--reasoning-budget", &LONGEST_THINKING.to_string()])
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .spawn()
            .with_context(|| format!("cannot start {}", self.program.display()))?;
        let http = ureq::Agent::config_builder().proxy(None).timeout_global(Some(ANSWER_LIMIT)).build().into();
        let mut running = Running { process, url: format!("http://127.0.0.1:{port}"), http };

        let started = Instant::now();
        while running.http.get(format!("{}/health", running.url)).call().is_err() {
            if running.process.try_wait()?.is_some() || started.elapsed() > START_LIMIT {
                bail!("the summary model did not start, see {}", log_path.display());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Ok(running)
    }
}

impl Summarizer for LlamaServer {
    fn summarize(&self, instructions: &str, text: &str) -> Result<Notes> {
        let mut running = self.running.borrow_mut();
        let server = match &mut *running {
            Some(server) => server,
            empty => empty.insert(self.start()?),
        };
        let request = json!({
            "messages": [{ "role": "system", "content": instructions }, { "role": "user", "content": text }],
            "temperature": 0,
            "max_tokens": LONGEST_ANSWER,
            "chat_template_kwargs": { "enable_thinking": true },
            "response_format": { "type": "json_schema", "json_schema": { "name": "notes", "schema": schema() } },
        });
        let answer: Value = server
            .http
            .post(format!("{}/v1/chat/completions", server.url))
            .send_json(request)
            .context("the summary model did not answer")?
            .body_mut()
            .read_json()?;
        read(&answer)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn read(answer: &Value) -> Result<Notes> {
    let choice = &answer["choices"][0];
    ensure!(choice["finish_reason"] != "length", "the summary model's answer was too long");
    let content = choice["message"]["content"].as_str().context("the summary model gave no answer")?;
    serde_json::from_str(content).context("the summary model gave an unreadable answer")
}

/// The shape of `Notes`. The server lets the model write nothing else.
fn schema() -> Value {
    let text = || json!({ "type": "string" });
    let object = |fields: Value| {
        let names: Vec<&String> = fields.as_object().into_iter().flat_map(|f| f.keys()).collect();
        json!({ "type": "object", "required": names, "properties": fields, "additionalProperties": false })
    };
    let list = |items: Value| json!({ "type": "array", "items": items });
    let time = || json!({ "type": "string", "pattern": "^[0-9]{2}:[0-9]{2}:[0-9]{2}$" });
    let note = || object(json!({ "text": text(), "at": time() }));
    object(json!({
        "overview": text(),
        "topics": { "type": "array", "items": text(), "maxItems": 8 },
        "decisions": list(note()),
        "action_items": list(object(json!({ "text": text(), "owner": text(), "due": text(), "at": time() }))),
        "open_questions": list(note()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An example with every required field of the schema.
    fn example(schema: &Value) -> Value {
        match schema["type"].as_str().unwrap() {
            "object" => {
                let fields = schema["properties"].as_object().unwrap();
                fields
                    .iter()
                    .map(|(name, field)| (name.clone(), example(field)))
                    .collect::<serde_json::Map<_, _>>()
                    .into()
            }
            "array" => json!([example(&schema["items"])]),
            _ => json!("x"),
        }
    }

    #[test]
    fn what_the_schema_allows_can_be_read() {
        let answer = |reason: &str| {
            let content = example(&schema()).to_string();
            json!({ "choices": [{ "finish_reason": reason, "message": { "content": content } }] })
        };
        let notes = read(&answer("stop")).unwrap();
        assert_eq!((notes.decisions.len(), notes.action_items[0].owner.as_str()), (1, "x"));
        assert!(read(&answer("length")).is_err());
    }
}
