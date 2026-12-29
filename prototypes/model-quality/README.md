# Prototype 2: model quality (throwaway)

**Question:** are local speech and summary models good enough in English, Russian
and Hebrew on a 16 GB Mac?

    VAD=<silero.bin> GAP=1000 python3 score.py NAME MODEL [LANG...]
    python3 summarize.py NAME MODEL [LANGUAGE]

Speech was scored on the 24 FLEURS clips of the `voice-note` project: short, read
aloud, no crosstalk. The summaries used three short fictional meetings. **No real
meeting has been tested yet.**

## Speech findings (2026-12-28, M1 Max)

Word errors ignoring word order. "Raw" is plain Whisper; "prepared" adds loudness
levelling and speech detection.

| Model | en raw / prepared | ru raw / prepared | he raw / prepared | Peak memory |
|---|---|---|---|---|
| large-v3-turbo q8 | 9.2% / 9.9% | 6.9% / 7.6% | 30.6% / 29.9% | 1.2 GB |
| ivrit-ai turbo | not tested | not tested | 15.0% / 19.7% | 2.0 GB |

English and Russian raw figures are plain WER. In 3 of 8 Hebrew clips the speaker
read the clauses in another order than the reference, so plain Hebrew WER is
misleading. With 8 clips per language, differences of a few points mean little.

- **Hebrew needs the ivrit-ai model.** The general models make about twice the errors.
- **Speech detection is required.** On a mostly silent track plain Whisper produced
  250 invented words for 79 real ones; with detection, 11.
- whisper.cpp's `enable_vad` has no effect through whisper-rs 0.16, which calls
  `whisper_full_with_state`. Use `WhisperVadContext` and transcribe each chunk.
- **Loudness levelling is required before detection**, or quiet speakers are skipped.
- Detect the language once per meeting, from speech only, among en/ru/he only.
  One 4-second Hebrew clip was still taken for English by the general model.
- Speed with preparation: roughly 12-14x real time on dense speech.

## TinyASR compared (2026-12-29)

60 FLEURS test clips per language, plain WER. "Noisy" adds noise at 10 dB and 16 kbps
Opus. Whisper is what the app uses: turbo for en/ru, ivrit-ai for he.

| Clips | TinyASR en / ru / he | Whisper en / ru / he |
|---|---|---|
| Clean | 6.6% / 6.6% / 22.1% | 5.0% / 4.0% / 18.9% |
| Noisy | 15.5% / 11.6% / 34.5% | 8.4% / 9.8% / 31.2% |

All gaps except noisy Russian are larger than chance (95% bootstrap range).
TinyASR did the 20-minute recording in 11 s using 0.4 GB (Whisper: 93 s, 1.4 GB).

**Kept Whisper**, since accuracy matters more than speed after a meeting. TinyASR also
wrote speaker echo as my words, often misheard, so the repeated-line filter can miss
it, and turned 400,000 into 4000 in Hebrew. Reconsider it for live captions or if
Whisper is too heavy on 16 GB. It is GPL-3.0.

## Summary findings

Both models handled changed dates, rejected ideas and tasks without an owner in all
three languages, with notes in English. JSON output was enforced with a schema.

| Model | File | Result |
|---|---|---|
| **Gemma 4 E4B Q4_K_M** | 5.0 GB | All decisions and tasks right, exact timestamps; listed two settled items as open too |
| Qwen3.5-9B Q4_K_M | 5.7 GB | One undecided item filed as a decision, one timestamp off by a line |

A wrong timestamp that exists in the transcript is not caught by the "unverified" check.

## Not yet proven

- Real meetings: crosstalk, accents, jargon, mixed languages.
- Notes for a one-hour transcript (summarize in sections, then merge).
- Notes written in Hebrew or Russian.
- Behaviour on an actual 16 GB Mac.
