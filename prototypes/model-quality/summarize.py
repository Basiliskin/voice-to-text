"""Summarizes the fictional meetings with one GGUF model. usage: summarize.py NAME MODEL [LANGUAGE]"""
import json, pathlib, re, subprocess, sys, time, urllib.request

name, model, language = sys.argv[1], sys.argv[2], (sys.argv[3:] or ["English"])[0]
PORT = 18473
text = {"type": "string"}
def items(**fields):
    return {"type": "array", "items": {"type": "object", "properties": fields, "required": list(fields), "additionalProperties": False}}
fields = {"overview": text, "topics": {"type": "array", "items": text}, "decisions": items(text=text, at=text),
          "action_items": items(text=text, owner=text, due=text, at=text), "open_questions": items(text=text, at=text)}
schema = {"type": "object", "properties": fields, "required": list(fields), "additionalProperties": False}

def call(path, body=None):
    request = urllib.request.Request(f"http://127.0.0.1:{PORT}{path}", json.dumps(body).encode() if body else None, {"Content-Type": "application/json"})
    return json.load(urllib.request.urlopen(request, timeout=90))

log = open("results/server.log", "w")
server = subprocess.Popen(["llama-server", "-m", model, "--host", "127.0.0.1", "--port", str(PORT), "-c", "16384", "-np", "1", "-ngl", "99"], stdout=log, stderr=log)
try:
    started = time.time()
    while True:
        try: call("/health"); break
        except OSError:
            if server.poll() is not None or time.time() - started > 60: sys.exit("server did not start, see results/server.log")
            time.sleep(0.3)
    print(f"=== {name}, notes in {language}; loaded in {time.time() - started:.1f}s")
    for path in sorted(pathlib.Path("meetings").glob("*.txt")):
        transcript = path.read_text(); started = time.time()
        answer = call("/v1/chat/completions", {
            "messages": [{"role": "system", "content": pathlib.Path("prompt.txt").read_text().format(language=language)}, {"role": "user", "content": transcript}],
            "temperature": 0, "max_tokens": 2000, "chat_template_kwargs": {"enable_thinking": False},
            "response_format": {"type": "json_schema", "json_schema": {"name": "notes", "schema": schema}}})
        notes = json.loads(answer["choices"][0]["message"]["content"])
        known = set(re.findall(r"^\[(.*?)\]", transcript, re.M))
        mark = lambda i: i["at"].strip("[]") + ("" if i["at"].strip("[]") in known else " UNVERIFIED")
        print(f"\n--- {path.stem} ({time.time() - started:.1f}s)\n{notes['overview']}")
        for d in notes["decisions"]: print(f"  DECISION {d['text']} [{mark(d)}]")
        for a in notes["action_items"]: print(f"  ACTION   {a['text']} | {a['owner']} | {a['due']} [{mark(a)}]")
        for q in notes["open_questions"]: print(f"  OPEN     {q['text']} [{mark(q)}]")
    footprint = subprocess.run(["footprint", str(server.pid)], capture_output=True, text=True).stdout
    print("\nmemory:", *re.findall(r"(?:phys_footprint(?:_peak)?|Footprint): .*?(?= \(|$)", footprint, re.M))
finally:
    server.terminate(); server.wait()
