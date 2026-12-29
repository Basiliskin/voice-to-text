# voice-to-text

A menu bar app that records meetings and transcribes them, entirely on this Mac.
Summaries come next: see [docs/spec.md](docs/spec.md). Terms are defined
in [GLOSSARY.md](GLOSSARY.md).

## Set up

The app never uses the network. Download the speech models (2.5 GB) once:

    hf download ggerganov/whisper.cpp ggml-large-v3-turbo-q8_0.bin
    hf download ivrit-ai/whisper-large-v3-turbo-ggml ggml-model.bin
    hf download ggml-org/whisper-vad ggml-silero-v6.2.0.bin

## Use

    ./scripts/bundle.sh
    open "build/Voice to Text.app"

Click the icon in the menu bar and choose Start Recording. The app records your
microphone and the Meeting App that is using the microphone, or all sound if there
is none. The first recording asks for microphone and system audio access.

Each Meeting is a folder in `~/Meetings`:

| File | Contents |
|---|---|
| `me.wav` | Your microphone |
| `others.wav` | The Meeting App's sound |
| `transcript.md` | What was said, by "Me" and "Others" |
| `meeting.toml` | Start, duration, source and status |

Transcription starts by itself when nothing is being recorded, and pauses for a new
recording. English, Russian and Hebrew are detected. If the detection is wrong, add
`language = "hebrew"` above the `source` lines in `meeting.toml` and run
`voice-to-text transcribe FOLDER`.

After a crash, the next start marks the recording `interrupted` and keeps its audio.

## Settings

Optional, in `~/.config/voice-to-text/config.toml`. Setting `meeting_apps` replaces
the built-in list (Zoom, Teams, Slack, WhatsApp, Telegram, Chrome).

    meetings_dir = "~/Meetings"
    meeting_apps = [{ name = "Zoom", bundle_prefix = "us.zoom." }]

The `voice-to-text` tool is in `build/Voice to Text.app/Contents/MacOS/`.
`voice-to-text apps` prints the bundle IDs of running apps that use audio.

## Development

    cargo test --workspace
    cargo clippy --workspace --all-targets

`core` holds the domain and use cases, `adapters` the macOS and file code, `app` the
menu bar app, `cli` the command line tool.

## Known limits

- If the selected microphone is itself an aggregate device (made in Audio MIDI
  Setup), both tracks stay silent. The app shows a warning.
- Uncompressed audio takes about 700 MB per hour until compression is added.
- With Chrome, sound from every tab is recorded, not only the meeting.
