# Prototype 1: audio capture (throwaway)

**Question:** can Rust record the microphone and one app's sound as two tracks
that stay in sync, with permissions that survive a rebuild?

    ./bundle.sh
    ./run.sh list
    ./run.sh record --app us.zoom --seconds 60 --out "$PWD/recordings/zoom"

## Findings (2026-12-27, M1 Max, macOS 27.2)

- One private aggregate device holding the microphone and a process tap delivers
  both tracks in the same callback.
- 59 s of clicks through the built-in speakers: all 59 found on both tracks,
  constant 45.40 ms delay, no measurable drift, no gaps, no dropped frames.
  Built-in microphone and speakers only, probably the easiest case for sync.
- The tap records at full level even when the Mac is muted.
- Permissions survived a rebuild that changed the code hash, signed with the
  same Apple Development certificate.
- The system audio prompt appears only when capture starts, separately from
  the microphone prompt.
- Chrome's sound comes from helper processes, so match by bundle ID prefix.

## Not yet proven

- A real meeting app (Zoom, Chrome).
- Bluetooth or USB headset, with its own clock and sample rate.
- One hour of continuous recording.
- Switching the audio device during a recording: not handled here.
- App processes started after recording begins: not handled here.
