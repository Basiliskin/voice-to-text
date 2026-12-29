"""Builds a fake two-person meeting from the voice-note corpus, with REAL room echo.

usage: fake_meeting.py LANG OUT_FOLDER [overlap]   (needs numpy and prototype 1's recordings/sync)
"Me" speaks the even clips, "Others" the odd ones. The echo path (speakers to microphone)
is measured from the clicks that were played in the room.
With "overlap", both talk at the same time throughout.
"""
import json, os, pathlib, sys, wave, numpy as np
R = 48000; lang, out = sys.argv[1], pathlib.Path(sys.argv[2]); here = pathlib.Path(__file__).parent
def load(p):
    w = wave.open(str(p)); return np.frombuffer(w.readframes(w.getnframes()), "<i2") / 32768, w.getframerate()
sync = here.parent / "audio-capture/recordings/sync"
mic, ref = load(sync / "me.wav")[0], load(sync / "others.wav")[0]
N = len(mic); M, F = np.fft.rfft(mic), np.fft.rfft(ref); power = np.abs(F) ** 2
room = np.fft.irfft(M * np.conj(F) / (power + 0.01 * power.max()), N)[: int(0.3 * R)]
corpus = pathlib.Path.home() / "workspace/Projects/voice-note/corpus" / lang
clips = sorted((json.loads(l) for l in (corpus / "manifest.jsonl").open() if l.strip()), key=lambda c: c["wav"])
me, others, t, script = [], [], 1.0, []
total = int(R * 200); me, others = np.zeros(total), np.zeros(total)
for i, c in enumerate(clips):
    x, r = load(corpus / c["wav"]); x = np.interp(np.arange(len(x) * 3) / 3, np.arange(len(x)), x); x *= 0.06 / np.sqrt((x**2).mean())
    a = int(t * R); (others if i % 2 else me)[a : a + len(x)] += np.clip(x, -1, 1)
    script.append(f"[{t:5.1f}] {'Others' if i % 2 else 'Me'}: {c['expected']}")
    if "overlap" in sys.argv: t += 0.8 if i % 2 == 0 else max(len(x) / R, length) + 1.0
    else: t += len(x) / R + (-1.5 if i == 3 else 1.0)   # one interruption
    length = len(x) / R
end = int((t + 1) * R); me, others = me[:end], others[:end]
echo = np.convolve(others, room)[:end] if end < 1 else np.fft.irfft(np.fft.rfft(others, 2 * end) * np.fft.rfft(room, 2 * end), 2 * end)[:end]
echo *= float(os.environ.get("ECHO", 0.03)) / np.sqrt((echo[others != 0] ** 2).mean())
heard = me + echo + np.random.default_rng(1).normal(0, 0.0005, end)
out.mkdir(parents=True, exist_ok=True)
for name, x in (("me", heard), ("others", others)):
    w = wave.open(str(out / f"{name}.wav"), "wb"); w.setparams((1, 2, R, 0, "NONE", "")); w.writeframes((np.clip(x, -1, 1) * 32767).astype("<i2").tobytes())
(out / "meeting.toml").write_text('status = "recorded"\nstarted_at = "2026-12-28T10:00:00+02:00[Asia/Jerusalem]"\nsource = "all_sound"\n')
(out / "script.txt").write_text("\n".join(script) + "\n"); print(out, f"{end/R:.0f}s")
