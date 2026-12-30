"""Compare assisted and unassisted translations. Only fixed sample sentences go to a loopback server."""
import argparse
import json
from pathlib import Path
import socket
from statistics import median
import subprocess
import time
from urllib import request, error

LANGS = dict(zip(
    "ko en ja zh-cn zh-tw es pt fr de fil vi ru pl id ms tr th".split(),
    "Korean|English|Japanese|Simplified Chinese|Traditional Chinese|Spanish|Portuguese|French|German|Filipino|Vietnamese|Russian|Polish|Indonesian|Malay|Turkish|Thai".split("|"),
    strict=True,
))
EN = ["Wait by the north gate until the guards change shifts.",
      "The bridge is gone. We need to find another way across the river.",
      "I left the key under the red lantern. Don't tell anyone."]
JA = ["見張りが交代するまで北門で待って。", "橋が落ちた。川を渡る別の道を探さないと。", "赤いランタンの下に鍵を置いた。誰にも言わないで。"]
CLIENT = request.build_opener(request.ProxyHandler({}))


def call(url, data=None):
    body = json.dumps(data).encode() if data else None
    req = request.Request(url, body, {"Content-Type": "application/json"})
    with CLIENT.open(req, timeout=40) as resp:
        return json.load(resp)


def measure(args, model, enabled):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    profile = model["profile"]
    base = f"http://127.0.0.1:{port}/v1"
    name = model["apiModelId"]
    main = args.main
    draft = args.draft
    files = (main, draft) if args.method == "draft-mtp" else (main,)
    for path, artifact in zip(files, model["artifacts"], strict=True):
        if path.stat().st_size != artifact["bytes"]:
            raise ValueError("Unexpected model size")
    cmd = [str(args.server), "--model", str(main), "--alias", name, "--port", str(port),
           "--host", "127.0.0.1", "--ctx-size", str(profile["defaultContext"]), "--parallel", "1",
           "--batch-size", "512", "--ubatch-size", "256", "--flash-attn", "on", "--lazy-mode", profile["lazy"],
           "--fit", "on", "--n-gpu-layers", "auto", "--cache-type-k", "q8_0", "--cache-type-v", "q8_0",
           "--jinja", "--reasoning", "off", "--spec-type", args.method if enabled else "none"]
    if model["architecture"] == "plamo3":
        cmd.append("--no-prefill-assistant")
    if enabled:
        cmd.extend(["--spec-draft-model", str(draft), "--spec-draft-n-max", str(args.tokens or profile["mtpDraftMax"]), "--spec-draft-ngl", "auto"])
    data = []
    with args.output.with_suffix(".log").open("ab") as log:
        proc = subprocess.Popen(cmd, creationflags=subprocess.CREATE_NO_WINDOW, stdin=subprocess.DEVNULL,
                                stdout=subprocess.DEVNULL, stderr=log, cwd=args.server.parent)
        try:
            passages = [(" ".join(EN), " ".join(JA))] if args.long else list(zip(EN, JA))
            start = time.monotonic()
            while True:
                if proc.poll() is not None or time.monotonic() - start > 120:
                    raise RuntimeError("Unexpected model startup failure")
                try:
                    if call(base + "/models")["data"][0]["id"] == name:
                        break
                except (error.URLError, OSError):
                    pass
                time.sleep(0.2)
            for i in range(-1, len(passages)):
                for code, lang in LANGS.items():
                    if model["architecture"] == "plamo3" and code in {"pt", "tr"}:
                        continue
                    source = passages[i][int(code == "en")] if i >= 0 else "Good morning."
                    prompt = f"Translate this game dialogue into {lang}. Output only the translation.\n{source}"
                    payload = {"messages": [{"role": "user", "content": prompt}], "model": name, "temperature": 0,
                               "seed": 42, "max_tokens": 192 if args.long else 64, "cache_prompt": False, "stream": False}
                    if model["architecture"] == "plamo3":
                        target = {"zh-cn":"zh-hans","zh-tw":"zh-hant","fil":"tl"}.get(code, code)
                        payload["chat_template_kwargs"] = {"source_lang":"ja" if code=="en" else "en",
                                                           "target_lang":target}
                        payload["messages"][0]["content"] = source
                        payload["stop"] = ["<|plamo:tag|>", "<|plamo:bos|>"]
                    then = time.perf_counter()
                    answer = call(base + "/chat/completions", payload)
                    ms = (time.perf_counter()-then)*1000
                    if i == -1:
                        break
                    timings = answer["timings"]
                    choice = answer["choices"][0]
                    data.append(dict(enabled=enabled, language=code, sample=i, wall_ms=round(ms, 2),
                                     translation=choice["message"]["content"], finish=choice["finish_reason"],
                                     timings=timings))
                if i >= 0:
                    print(name, args.method, enabled, "sample", i+1, "complete", flush=True)
        finally:
            if proc.poll() is None:
                proc.terminate()
            proc.wait(timeout=15)
    return data


def summarize(data):
    result = {}
    for lang in LANGS:
        off, on = [[r for r in data if r["language"] == lang and r["enabled"] == flag] for flag in (False, True)]
        if not off or not on:
            continue
        def stats(rows):
            return dict(median_ms=round(median(r["wall_ms"] for r in rows), 1),
                        tokens_per_s=round(sum(r["timings"]["predicted_n"] for r in rows)*1000 /
                                           sum(r["timings"]["predicted_ms"] for r in rows), 1))
        baseline, mtp = stats(off), stats(on)
        proposed = sum(r["timings"].get("draft_n", 0) for r in on)
        accepted = sum(r["timings"].get("draft_n_accepted", 0) for r in on)
        result[lang] = dict(off=baseline, on=mtp, proposed=proposed, accepted=accepted,
                            speedup=round(mtp["tokens_per_s"]/baseline["tokens_per_s"], 2),
                            identical=sum(x["translation"] == y["translation"] for x, y in zip(off, on)))
    return result


def main():
    parser = argparse.ArgumentParser()
    for key in ("server", "main", "draft", "output"):
        parser.add_argument("--"+key, type=lambda p: Path(p).resolve(), required=True)
    parser.add_argument("--id", default="translate-gemma4-sub-e2b-q4-k-xl")
    parser.add_argument("--draft-first", action="store_true")
    parser.add_argument("--long", action="store_true")
    parser.add_argument("--method", choices=["draft-mtp", "draft-simple"], default="draft-mtp")
    parser.add_argument("--tokens", type=int)
    args = parser.parse_args()
    if args.method == "draft-simple" and not args.tokens:
        parser.error("Give the maximum draft length for draft-simple via --tokens")
    catalog = json.loads((Path(__file__).resolve().parents[1]/"config/launcher-models.json").read_text("utf-8"))
    model = next(m for m in catalog["models"] if m["id"] == args.id and (args.method == "draft-simple" or m["profile"]["mtpDraftMax"] > 0))
    report = dict(id=args.id, method=args.method, draft=args.draft.name, tokens=args.tokens or model["profile"]["mtpDraftMax"], samples=[])
    for flag in (args.draft_first, not args.draft_first):
        report["samples"].extend(measure(args, model, flag))
        args.output.write_text(json.dumps(report, ensure_ascii=False, indent=2), "utf-8")
    report["results"] = summarize(report["samples"])
    args.output.write_text(json.dumps(report, ensure_ascii=False, indent=2), "utf-8")
    if not any(r["proposed"] for r in report["results"].values()):
        raise RuntimeError("No speculative tokens were proposed. Check the server log for incompatible vocabularies.")
    print(json.dumps(report["results"]))


if __name__ == "__main__":
    main()
