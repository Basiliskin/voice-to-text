# voice-to-text

A macOS menu bar app that records meetings and turns them into a transcript and a
summary, entirely on your Mac. No account, no cloud. Written in Rust.

- Notices when a meeting app starts using the microphone, and asks whether to record.
- Records your microphone and the meeting app's sound as two separate tracks, so the
  transcript knows what you said and what the others said.
- Tells up to eight others apart as Speaker 1, Speaker 2 and so on. You can name them.
- Transcribes English, Russian and Hebrew with Whisper.
- Writes a summary with decisions, action items and open questions, each with the
  time it was said, using Gemma through llama.cpp.
- Keeps everything as plain files in `~/Meetings`.

**Status: early.** It has been tested with simulated meetings and played audio, not
yet with long real calls. The plan is in [docs/spec.md](docs/spec.md).

> **Ask before you record.** In many places, recording a conversation without
> everyone's consent is illegal. The app does not tell the other participants.

## Requirements

- An Apple silicon Mac with macOS 14.4 or later. 16 GB of memory is the design
  target, but so far it has only been run on an M1 Max with 32 GB.
- [Rust](https://rustup.rs) 1.89 or later, Xcode command line tools, and:
  `brew install cmake llama.cpp`
- The `hf` tool, to download models: `brew install hf`
- An "Apple Development" certificate, free with any Apple ID: in Xcode, open
  Settings > Accounts > Manage Certificates. macOS ties the audio permissions to it.

## Install

There is no ready-made download; you build the app yourself. The models take 8 GB:

    hf download ggerganov/whisper.cpp ggml-large-v3-turbo-q8_0.bin
    hf download ivrit-ai/whisper-large-v3-turbo-ggml ggml-model.bin
    hf download ggml-org/whisper-vad ggml-silero-v6.2.0.bin
    hf download altunenes/parakeet-rs nemotron-3-diarization/nemotron3_diar_v3.onnx
    hf download unsloth/gemma-4-E4B-it-GGUF gemma-4-E4B-it-Q4_K_M.gguf

Then:

    ./scripts/bundle.sh
    open "build/Voice to Text.app"

## Use

When a call begins, a small window asks whether to record it. When the call ends, it
asks whether to stop, and stops after a minute without an answer. You can also start and
stop at any time from ◉ in the menu bar, or with Ctrl-Option-Command-R in any app. The first time, macOS asks for access to the
microphone and to system audio. The transcript and summary follow by themselves.

The app records the meeting app that is using the microphone (Zoom, Teams, Slack,
WhatsApp, Telegram or Chrome), or all sound if there is none. Each meeting is a folder:

| File | Contents |
|---|---|
| `summary.md` | Overview, topics, decisions, action items, open questions |
| `transcript.md` | What was said, by "Me", "Speaker 1", "Speaker 2" and so on |
| `me.caf`, `others.caf` | Your microphone, and the meeting app's sound. `.wav` until processed |
| `meeting.toml` | Start, duration, source and status |

An hour of speech takes roughly 6 minutes to transcribe and 2 to summarize on an
M1 Max. A new recording interrupts this work, and it starts again afterwards.

**Check important items against the transcript.** Speech recognition mishears, and
those mistakes carry into the summary. Hebrew is the least accurate of the three.

Corrections, settings, the command line tool and troubleshooting are in the
[playbook](docs/playbook.md).

## Privacy

The app sends nothing over the network. Models are downloaded only by the commands
above. The summary model runs in a local server that only this Mac can reach.
Recordings are **not encrypted** by the app, so turn on FileVault.

## Known limits

- If the selected microphone is itself an aggregate device (made in Audio MIDI
  Setup), both tracks stay silent. The app shows a warning.
- Audio takes about 700 MB per hour while recording. After the transcript is written it
  is compressed to roughly 30 MB. Audio older than 90 days is deleted only when you
  confirm it.
- With Chrome, sound from every tab is recorded, not only the meeting.
- One main language per meeting.

## Development

    cargo test --workspace
    cargo clippy --workspace --all-targets

| Crate | Contains |
|---|---|
| `core` | Domain and use cases. No macOS, file or model code |
| `adapters` | Core Audio, Whisper, llama.cpp, files |
| `app` | Menu bar app |
| `cli` | Command line tool |

Terms are defined in [GLOSSARY.md](GLOSSARY.md). `prototypes/` holds the throwaway
experiments behind the main decisions, with their findings. Some of their scripts
need test recordings that are not included.

## License

[MIT](LICENSE). The models are separate downloads with their own licenses.
