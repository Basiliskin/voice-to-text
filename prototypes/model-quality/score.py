"""Runs one speech model over the voice-note corpus and prints error rates.

usage: score.py NAME MODEL [LANG...]   (language is detected; set FIXED=1 to state it instead)
WER = share of words wrong, CER = share of characters wrong. Lower is better.
"any order" ignores word order: in several Hebrew clips the speaker read the clauses
in a different order from the reference text.
"""
import json, os, pathlib, re, subprocess, sys, unicodedata
from collections import Counter

CORPUS = pathlib.Path.home() / "workspace/Projects/voice-note/corpus"
name, model, langs = sys.argv[1], sys.argv[2], sys.argv[3:] or ["en", "ru", "he"]

def normal(text):
    text = unicodedata.normalize("NFKD", text.lower().replace("ё", "е"))
    text = "".join(c for c in text if not unicodedata.combining(c))
    text = re.sub(r"(?<=\w)['’\"״׳](?=\w)", "", text)
    return re.sub(r"[^\w]+", " ", text).split()

def distance(a, b):
    row = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        previous, row[0] = row[0], i
        for j, y in enumerate(b, 1):
            previous, row[j] = row[j], min(row[j] + 1, row[j - 1] + 1, previous + (x != y))
    return row[-1]

target = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--no-deps"]))["target_directory"]
for lang in langs:
    clips = [json.loads(l) for l in (CORPUS / lang / "manifest.jsonl").open() if l.strip()]
    run = subprocess.run(
        ["/usr/bin/time", "-l", f"{target}/release/model-quality-prototype", model, lang if os.environ.get("FIXED") else "auto"]
        + [str(CORPUS / lang / c["wav"]) for c in clips],
        capture_output=True, text=True)
    if run.returncode: sys.exit(run.stderr[-2000:])
    out = [json.loads(l) for l in run.stdout.splitlines()]
    we = wn = ce = cn = bag = 0; details = []
    for clip, got in zip(clips, out, strict=True):
        text = " ".join(s["text"] for s in got["segments"])
        a, b = normal(clip["expected"]), normal(text)
        e = distance(a, b); we += e; wn += len(a)
        common = sum((Counter(a) & Counter(b)).values()); bag += max(len(a), len(b)) - common
        ce += distance("".join(a), "".join(b)); cn += len("".join(a))
        details.append((e / len(a), clip["id"], got["language"], text, clip["expected"]))
    peak = int(re.search(r"(\d+)\s+peak memory footprint", run.stderr)[1]) / 1e9
    speed = sum(o["audio_seconds"] for o in out) / sum(o["seconds"] for o in out)
    detected = sum(o["language"] == lang for o in out)
    print(f"{name:<12} {lang}  WER {we/wn:6.1%}  any order {bag/wn:6.1%}  CER {ce/cn:6.1%}  language {detected}/{len(out)}  {speed:5.1f}x real time  peak {peak:.1f} GB")
    pathlib.Path("results").mkdir(exist_ok=True)
    with open(f"results/{name}-{lang}.txt", "w") as f:
        for wer, id, language, text, expected in sorted(details, reverse=True):
            f.write(f"{id} [{language}] WER {wer:.0%}\n  got:      {text}\n  expected: {expected}\n")
