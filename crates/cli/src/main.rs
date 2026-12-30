use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use voice_to_text_adapters::{
    CoreAudio, FileStore, LlamaServer, Nemotron, SystemClock, Whisper, load_config, load_prompt,
};
use voice_to_text_core::{
    AudioCapture, Clock, Config, DEFAULT_PROMPT, Source, choose_source, record_meeting, summarize_meeting,
    transcribe_meeting,
};

/// Records meetings on this Mac.
#[derive(Parser)]
#[command(version)]
struct Arguments {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Record a meeting until Ctrl-C
    Record {
        /// Meeting app from the settings, or "all". Default: the one using the microphone
        #[arg(long)]
        app: Option<String>,
        /// Stop by itself after this many seconds
        #[arg(long)]
        seconds: Option<u64>,
    },
    /// Write the transcript of the given meeting folders, or of all that have none yet
    Transcribe { folders: Vec<PathBuf> },
    /// Write the summary of the given meeting folders, or of all transcripts that have none yet
    Summarize { folders: Vec<PathBuf> },
    /// Make the audio of the given meeting folders small, or of all that have a transcript
    Compress { folders: Vec<PathBuf> },
    /// List audio past its retention period and delete it if you agree
    DeleteOldAudio,
    /// Transcribe, summarize and compress
    Process { folders: Vec<PathBuf> },
    /// Print the built-in summary prompt, as a start for your own
    Prompt,
    /// Show the apps macOS knows as audio users, and who is using the microphone
    Apps,
}

fn main() -> Result<()> {
    let config = load_config()?;
    match Arguments::parse().command {
        Command::Record { app, seconds } => record(&config, app.as_deref(), seconds.map(Duration::from_secs)),
        Command::Transcribe { folders } => transcribe(&config, folders),
        Command::Summarize { folders } => summarize(&config, folders),
        Command::Process { folders } => {
            // One kind of model after the other, never both in memory. Meetings that
            // could be transcribed get their summary even if others failed.
            let results =
                [transcribe(&config, folders.clone()), summarize(&config, folders.clone()), compress(&config, folders)];
            results.into_iter().collect()
        }
        Command::Compress { folders } => compress(&config, folders),
        Command::DeleteOldAudio => delete_old_audio(&config),
        Command::Prompt => {
            print!("{DEFAULT_PROMPT}");
            Ok(())
        }
        Command::Apps => {
            for p in CoreAudio.processes()? {
                println!("{} {}", if p.uses_microphone { "mic" } else { "   " }, p.bundle_id);
            }
            Ok(())
        }
    }
}

fn record(config: &Config, app: Option<&str>, limit: Option<Duration>) -> Result<()> {
    let store = FileStore::new(&config.meetings_dir);
    for folder in store.recover_interrupted()? {
        println!("Recovered an interrupted recording: {}", folder.display());
    }
    let source = match app {
        None => choose_source(&config.meeting_apps, &CoreAudio.processes()?),
        Some(name) if name.eq_ignore_ascii_case("all") => Source::AllSound,
        Some(name) => {
            let known = config.meeting_apps.iter().find(|a| a.name.eq_ignore_ascii_case(name));
            Source::App(known.with_context(|| format!("{name} is not in the settings"))?.clone())
        }
    };
    let interrupted = Arc::new(AtomicBool::new(false));
    let flag = interrupted.clone();
    ctrlc::set_handler(move || flag.store(true, Ordering::Relaxed))?;

    println!("Recording {}. Press Ctrl-C to stop.", source.name());
    let mut last_warning = None;
    let folder = record_meeting(&CoreAudio, &store, &SystemClock::default(), source, |status| {
        if status.warning != last_warning {
            last_warning = status.warning.clone();
            eprintln!("{}", last_warning.as_deref().unwrap_or("Audio is back to normal"));
        }
        interrupted.load(Ordering::Relaxed) || limit.is_some_and(|limit| status.elapsed >= limit)
    })?;
    println!("Saved {}", folder.display());
    Ok(())
}

fn transcribe(config: &Config, mut folders: Vec<PathBuf>) -> Result<()> {
    let store = FileStore::new(&config.meetings_dir);
    if folders.is_empty() {
        folders = store.untranscribed()?;
    }
    let nemotron = Nemotron::new(config.speech_models.speakers.clone());
    let whisper = Whisper::new(config.speech_models.clone());
    for_each(&folders, |folder| {
        let transcript = transcribe_meeting(&store, &nemotron, &whisper, folder)?;
        Ok(format!("transcript in {:?}, {} lines", transcript.language, transcript.lines.len()))
    })
}

fn summarize(config: &Config, mut folders: Vec<PathBuf>) -> Result<()> {
    let store = FileStore::new(&config.meetings_dir);
    if folders.is_empty() {
        folders = store.unsummarized()?;
    }
    let prompt = load_prompt()?;
    let model = LlamaServer::new(&config.llama_server, config.summary_model.clone());
    for_each(&folders, |folder| {
        let summary = summarize_meeting(&store, &model, &prompt, folder)?;
        Ok(format!("summary in {:?}", summary.language))
    })
}

fn compress(config: &Config, mut folders: Vec<PathBuf>) -> Result<()> {
    let store = FileStore::new(&config.meetings_dir);
    if folders.is_empty() {
        folders = store.uncompressed()?;
    }
    for_each(&folders, |folder| store.compress_audio(folder).map(|()| "audio compressed".into()))
}

fn delete_old_audio(config: &Config) -> Result<()> {
    let store = FileStore::new(&config.meetings_dir);
    let old = store.old_audio(&SystemClock::default().today(), config.keep_audio_days)?;
    if old.is_empty() {
        println!("No audio is older than {} days.", config.keep_audio_days);
        return Ok(());
    }
    old.iter().for_each(|audio| println!("{audio}"));
    println!("\nTranscripts and summaries stay. The audio cannot be recovered.\nType \"delete\" to delete it:");
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    if answer.trim() != "delete" {
        println!("Nothing was deleted.");
        return Ok(());
    }
    old.iter().try_for_each(|audio| store.delete_audio(&audio.folder))?;
    println!("Deleted.");
    Ok(())
}

/// Reports each result. One broken meeting does not hold up the others.
fn for_each(folders: &[PathBuf], work: impl Fn(&Path) -> Result<String>) -> Result<()> {
    let mut failed = 0;
    for folder in folders {
        let started = std::time::Instant::now();
        match work(folder) {
            Ok(result) => println!("{}: {result}, {:.0} s", folder.display(), started.elapsed().as_secs_f64()),
            Err(error) => {
                eprintln!("{}: {error:#}", folder.display());
                failed += 1;
            }
        }
    }
    ensure!(failed == 0, "{failed} of {} meetings failed", folders.len());
    Ok(())
}
