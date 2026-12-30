# Playbook

What to do in each situation. For installation, see the [README](../README.md).

The command line tool is inside the app. To call it `voice-to-text`, as below, run
this in the repository folder, or add it to `~/.zshrc` with the full path:

    alias voice-to-text="'$PWD/build/Voice to Text.app/Contents/MacOS/voice-to-text'"

`FOLDER` is a meeting folder. Names contain spaces, so quote them:
`"$HOME/Meetings/2026-12-29 1430 Zoom"`.

## Before the first real meeting

1. Start a recording, talk for a minute while a video plays, and stop.
2. Wait for `summary.md` in the new folder in `~/Meetings`.
3. Check that `transcript.md` has your words as "Me" and the video as "Speaker 1" and so on.

Wear headphones if you can. On speakers the microphone also hears the others. Lines
that repeat them are removed, but this has only been tested with simulated echo.

## During a meeting

| The menu bar shows | Meaning |
|---|---|
| 🔴 and the time | Recording |
| ⚠️ and the time | Still recording, but something is wrong. Open the menu to see what |
| ◌ | Starting or saving |
| ◉ | Not recording. Open the menu to see whether it is processing |

A few seconds after a meeting app starts using the microphone, a window asks whether to
record. **Not Now** is remembered until that app's next call.

About 10 seconds after the app lets go of the microphone, the window asks whether to stop.
Without an answer, recording stops a minute later. Some apps may also let go of the
microphone while you are muted: choose **Keep Recording** then.

**Ctrl-Option-Command-R** starts and stops recording from any app. It is the R key's place on
the keyboard that counts, so it also works while typing Russian or Hebrew. The menu bar
shows whether it is recording.

If you start from the menu or with the hotkey instead, wait until the meeting app is using the microphone.
Before that, the app cannot tell which one it is and records all sound. A recording of all
sound is only stopped by hand.

## Fixing results

| Problem | What to do |
|---|---|
| Wrong words or names | Correct `transcript.md`, then `voice-to-text summarize FOLDER` |
| Names instead of "Speaker 1" | In `transcript.md`, replace every `Speaker 1:` with `Anna:`, then `voice-to-text summarize FOLDER` |
| One person got two numbers | Replace one with the other in `transcript.md`, then `voice-to-text summarize FOLDER` |
| Wrong language | Add `language = "hebrew"` to `meeting.toml`, then `voice-to-text process FOLDER` |
| Summary in another language | Add `summary_language = "russian"` to `meeting.toml`, then `voice-to-text summarize FOLDER` |
| Item marked "unverified" | The transcript has no line at that time. Do not rely on the item |

In `meeting.toml`, put these lines **above** `source`. The languages are `english`,
`russian` and `hebrew`.

These commands **replace** the earlier file, including your corrections: `summarize`
replaces the summary, `transcribe` the transcript, and `process` both.

## When something goes wrong

| Problem | What to do |
|---|---|
| "a model is missing" | Run the `hf download` command from the message, then choose **Process Waiting Meetings** |
| "llama-server is missing" | `brew install llama.cpp`, or set `llama_server` in the settings |
| "the summary model did not start" | Read the log file named in the message. Often there is too little free memory: close large apps and try again |
| "Processing waits" | The battery is low or memory is short. It starts by itself once that changes. **Process Waiting Meetings** starts it now |
| "Hotkey … is used by another app" | Set another `hotkey` in the settings |
| Processing failed | The menu shows the reason. **Process Waiting Meetings** tries again |
| A track is silent | Check System Settings > Privacy & Security > Microphone, and Screen & System Audio Recording |
| Both tracks are silent | Select a normal microphone, not an aggregate device |
| The app or Mac crashed | Start the app again. The recording is marked `interrupted`, and all but about the last second is kept and processed |
| No question when a call begins, or the wrong app was recorded | Run `voice-to-text apps` during a call. Add the app's ID to `meeting_apps` |

To see the full error of one meeting, run `voice-to-text process FOLDER`.

## Settings

Optional, in `~/.config/voice-to-text/config.toml`. Restart the app after a change.
These are the defaults, except that the list of apps is shortened. Setting
`meeting_apps` replaces the whole built-in list.

    meetings_dir = "~/Meetings"
    keep_audio_days = 90
    hotkey = "Ctrl+Alt+Cmd+R"       # "" for none
    min_battery_percent = 30        # processing waits below this, unless plugged in
    min_free_memory_gb = 6.0        # processing waits below this
    meeting_apps = [{ name = "Zoom", bundle_prefix = "us.zoom." }]
    summary_model = { repo = "unsloth/gemma-4-E4B-it-GGUF", file = "gemma-4-E4B-it-Q4_K_M.gguf" }
    llama_server = "/opt/homebrew/bin/llama-server"

    [speech_models]
    general = { repo = "ggerganov/whisper.cpp", file = "ggml-large-v3-turbo-q8_0.bin" }
    hebrew = { repo = "ivrit-ai/whisper-large-v3-turbo-ggml", file = "ggml-model.bin" }
    detector = { repo = "ggml-org/whisper-vad", file = "ggml-silero-v6.2.0.bin" }
    speakers = { repo = "altunenes/parakeet-rs", file = "nemotron-3-diarization/nemotron3_diar_v3.onnx" }

To change what the summary model is told, edit a copy of the built-in prompt. Keep
`{language}` in it:

    mkdir -p ~/.config/voice-to-text
    voice-to-text prompt > ~/.config/voice-to-text/summary-prompt.txt

## Recording from the command line

    voice-to-text record                 # the app using the microphone, or all sound
    voice-to-text record --app zoom      # one app from the settings
    voice-to-text record --app all --seconds 60

Stop with Ctrl-C. macOS asks for audio access for the terminal instead of the app.

## Freeing disk space

Audio takes about 700 MB per hour while recording. Once a transcript exists, it is
compressed to roughly 30 MB per hour. The original goes only after the compressed copy
was read back and compared with it.

Audio older than 90 days is never deleted by itself. The menu then shows **Delete Old
Audio**, which lists the meetings and asks first. `voice-to-text delete-old-audio` does
the same in a terminal. Transcripts and summaries stay, and a meeting without a
transcript is never offered. Without its audio, a meeting cannot be transcribed again.

To keep the audio of one meeting for good, add `keep = true` above `source` in its
`meeting.toml`. To change the 90 days, set `keep_audio_days` in the settings.

## Updating

    git pull
    ./scripts/bundle.sh

Quit the app before and open it again after. Permissions stay as long as the same
certificate signs it.

## Removing everything

Quit the app, then delete the repository folder, `~/.config/voice-to-text` and, if
you no longer need the meetings, `~/Meetings`. The models are in
`~/.cache/huggingface/hub`, which other programs may use too.
