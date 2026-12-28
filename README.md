# voice-to-text

A menu bar app that records meetings on this Mac. Transcripts and summaries, made
entirely on the Mac, come next: see [docs/spec.md](docs/spec.md). Terms are defined
in [GLOSSARY.md](GLOSSARY.md).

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
| `meeting.toml` | Start, duration, source and status |

After a crash, the next start marks the recording `interrupted` and keeps its audio.

## Settings

Optional, in `~/.config/voice-to-text/config.toml`. Setting `meeting_apps` replaces
the built-in list (Zoom, Teams, Slack, WhatsApp, Telegram, Chrome).

    meetings_dir = "~/Meetings"
    meeting_apps = [{ name = "Zoom", bundle_prefix = "us.zoom." }]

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
