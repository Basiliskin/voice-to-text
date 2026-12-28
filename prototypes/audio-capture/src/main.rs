//! THROWAWAY prototype. Question it answers: can Rust record the microphone and
//! one app's sound as two tracks that stay in sync, with stable permissions?
//!
//! The microphone and the process tap are put in ONE private aggregate device, so
//! a single callback delivers both on the same clock.

mod hal;

use anyhow::{Context, Result, bail};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

enum Source {
    AppPrefix(String),
    Pid(i32),
    All,
}

struct RecordArgs {
    source: Source,
    seconds: u64,
    out: PathBuf,
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("list") => list(),
        Some("record") => record(parse_record(&args[1..])?),
        _ => bail!(
            "usage: list | record (--app BUNDLE_PREFIX | --pid PID | --all) --seconds N --out DIR"
        ),
    }
}

fn parse_record(args: &[String]) -> Result<RecordArgs> {
    let (mut source, mut seconds, mut out) = (None, None, None);
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let mut value = || it.next().with_context(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--app" => source = Some(Source::AppPrefix(value()?.clone())),
            "--pid" => source = Some(Source::Pid(value()?.parse()?)),
            "--all" => source = Some(Source::All),
            "--seconds" => seconds = Some(value()?.parse()?),
            "--out" => out = Some(PathBuf::from(value()?)),
            other => bail!("unknown flag {other}"),
        }
    }
    Ok(RecordArgs {
        source: source.context("choose --app, --pid or --all")?,
        seconds: seconds.context("--seconds is required")?,
        out: out.context("--out is required")?,
    })
}

fn list() -> Result<()> {
    println!("{:>7}  {:<5} {:<6} bundle", "pid", "mic", "sound");
    for p in hal::processes()? {
        println!("{:>7}  {:<5} {:<6} {}", p.pid, p.uses_input, p.uses_output, p.bundle_id);
    }
    Ok(())
}

fn record(args: RecordArgs) -> Result<()> {
    println!("build 2 | microphone permission: {}", hal::request_microphone());
    std::fs::create_dir_all(&args.out)?;

    let all = hal::processes()?;
    let targets: Vec<_> = match &args.source {
        Source::All => vec![],
        Source::Pid(pid) => all.iter().filter(|p| p.pid == *pid).collect(),
        Source::AppPrefix(b) => all.iter().filter(|p| p.bundle_id.starts_with(b)).collect(),
    };
    let ids = match args.source {
        Source::All => None,
        _ if targets.is_empty() => bail!("no matching process is known to Core Audio"),
        _ => Some(targets.iter().map(|p| p.object).collect::<Vec<_>>()),
    };
    for p in &targets {
        println!("tapping pid {} {}", p.pid, p.bundle_id);
    }

    let mut capture = hal::Capture::start(ids.as_deref())?;
    let rate = capture.sample_rate;
    println!("input device: {} | sample rate: {rate} | streams: {}", capture.input_name, capture.layout);

    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: rate as u32,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut me = Track::create(args.out.join("me.wav"), spec)?;
    let mut others = Track::create(args.out.join("others.wav"), spec)?;

    let started = Instant::now();
    let mut last_flush = Instant::now();
    let mut frames = 0u64;
    while started.elapsed() < Duration::from_secs(args.seconds) {
        std::thread::sleep(Duration::from_millis(50));
        while let Some([mic, tap]) = capture.pop() {
            me.write(mic)?;
            others.write(tap)?;
            frames += 1;
        }
        // Rewrites the WAV header, so a crash loses at most about a second.
        if last_flush.elapsed() > Duration::from_secs(1) {
            me.writer.flush()?;
            others.writer.flush()?;
            last_flush = Instant::now();
        }
    }
    let stats = capture.stop();
    let wall = started.elapsed().as_secs_f64();
    println!("frames: {frames} = {:.3}s audio over {wall:.3}s wall", frames as f64 / rate);
    println!("callbacks: {} | clock gaps: {} | dropped frames: {}", stats.callbacks, stats.gaps, stats.dropped);
    me.finish("me")?;
    others.finish("others")
}

struct Track {
    writer: hound::WavWriter<std::io::BufWriter<std::fs::File>>,
    peak: f32,
    sum_squares: f64,
    count: u64,
}

impl Track {
    fn create(path: PathBuf, spec: hound::WavSpec) -> Result<Self> {
        let writer = hound::WavWriter::create(path, spec)?;
        Ok(Self { writer, peak: 0.0, sum_squares: 0.0, count: 0 })
    }

    fn write(&mut self, s: f32) -> Result<()> {
        self.peak = self.peak.max(s.abs());
        self.sum_squares += (s as f64).powi(2);
        self.count += 1;
        Ok(self.writer.write_sample((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)?)
    }

    fn finish(self, name: &str) -> Result<()> {
        let rms = (self.sum_squares / self.count.max(1) as f64).sqrt();
        let verdict = if self.peak == 0.0 { "  <- pure silence: permission denied or nothing played" } else { "" };
        println!("{name}: peak {:.4} rms {rms:.5}{verdict}", self.peak);
        Ok(self.writer.finalize()?)
    }
}
