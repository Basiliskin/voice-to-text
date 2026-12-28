use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use voice_to_text_adapters::{CoreAudio, FileStore, SystemClock, load_config};
use voice_to_text_core::{AudioCapture, Config, Source, choose_source, record_meeting};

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
    /// Show the apps macOS knows as audio users, and who is using the microphone
    Apps,
}

fn main() -> Result<()> {
    let config = load_config()?;
    match Arguments::parse().command {
        Command::Record { app, seconds } => record(&config, app.as_deref(), seconds.map(Duration::from_secs)),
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
