# voice-to-text: specification

A macOS menu bar app, written in Rust, that records meetings and turns them
into a transcript and a summary entirely on the Mac. Agreed on 2026-12-27.
Terms are defined in [GLOSSARY.md](../GLOSSARY.md).

## Constraints

- Built and signed on each Mac it runs on. The source is public; there is no ready-made download.
- Apple silicon with **16 GB RAM** is the design target.
- macOS 14.4 or later (Core Audio process taps).
- No network use except a model download the user starts.

## Decisions

| Area | Decision |
|---|---|
| Start and stop | When a listed app starts using the microphone, ask whether to record. When it stops, ask whether to stop; with no answer in about a minute, stop. Manual controls and a global hotkey (Ctrl-Option-Command-R by default) always work. |
| Capture | Microphone and meeting app on two separate tracks. All system sound is a selectable fallback. |
| Echo | Raw tracks are never altered. "Me" lines that nearly repeat a simultaneous "Others" line are dropped. An adaptive echo canceller was built and removed: in simulated meetings it never helped, and with loud echo it muted real speech. |
| Languages | English, Russian, Hebrew. One main language per meeting, detected automatically, with a manual override. |
| Speech model | Whisper large-v3-turbo (q8) for English and Russian, ivrit-ai's turbo fine-tune for Hebrew, through whisper.cpp in a separate worker process. The general model picks the language once per meeting, from speech only, among the three. |
| Speech preparation | Even out loudness, detect speech, transcribe only the detected parts. Required: without it Whisper invents text during silence and quiet speakers are lost. |
| Speakers | "Me" plus numbered speakers, named by hand in `transcript.md`. NVIDIA's Nemotron 3 Diarization (up to 8 voices) finds who speaks when on the Others Track, through ONNX Runtime inside the app bundle. Audio is cut where the speaker changes before it is transcribed, so a line belongs to one person. |
| Summary model | Gemma 4 E4B, 4-bit GGUF, run by a `llama-server` child process bound to localhost, with output forced into a JSON schema. It thinks before answering: without that it kept outdated decisions when merging. |
| Summary format | Overview, topics, decisions, action items (owner, due date, timestamp), open questions. English by default, override per meeting. The prompt is an editable file. |
| Summary safety | Every decision and action item cites a timestamp. One that does not exist is marked "unverified". Missing owners and dates are "not stated". Empty sections say "none". |
| Long meetings | Summarized in parts of about 15 minutes, then merged. |
| Processing | Starts automatically when nothing is recording, at least 6 GB of memory is free and the battery, if in use, is at 30% or more. Stops if the battery falls below that. "Process Waiting Meetings" in the menu starts at once whatever the conditions, and also retries failed ones. |
| Memory | Speech and summary models never run together; each is unloaded after its job. |
| Storage | One plain folder per meeting in `~/Meetings`, with a metadata file. No database. |
| Retention | Audio becomes Opus (32 kbit/s, in CAF files, by macOS's own converter) after processing; the original goes only once the Opus file is verified readable. After 90 days audio is listed as expired and deleted **only after the user confirms**. "Keep" exempts a meeting. Transcripts and summaries stay. |
| Configuration | One TOML file: paths, models, app list, hotkey, limits. |

## Processing steps

`separate speakers -> transcribe -> summarize -> compress`

The first two make one result, the transcript.

Each step saves its result in the meeting folder. A restart continues after the
last finished step, and a re-run repeats only the steps that depend on what
changed. A failed step never deletes audio.

## Structure

| Crate | Contains |
|---|---|
| `core` | Domain, use cases, and the interfaces they need. No macOS or model code. |
| `adapters` | Core Audio, meeting detection, Whisper, speaker separation, `llama-server`, files |
| `app` | Menu bar app |
| `cli` | Command line tool, including re-running a step with another model |

An interface exists only for something we expect to swap (models) or that tests
must replace (audio, clock, files).

## Order of work

1. Prototype: audio capture (`prototypes/audio-capture`).
2. Prototype: model quality in all three languages within 16 GB.
3. Recorder. 4. Transcript. 5. Summary. 6. Detection, retention, full CLI.
7. Numbered speakers.

## Out of scope

Live captions, calendar access, built-in viewer, summary templates, app-level
encryption, ready-made downloads. Later, maybe: recognizing speakers across
meetings.
