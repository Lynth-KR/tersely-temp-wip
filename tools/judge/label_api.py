"""Labels a batch with a model that serves the chat API of OpenAI, such as a local model behind vLLM or llama.cpp.

Usage: `python3 tools/judge/label_api.py --batch FILE --out FILE --url URL --model NAME [--key KEY] [--chunk N]`.

The model receives `spec.md` as its instructions and `N` items of the batch in each request, at a temperature of 0.
The command checks that the answer assigns one known label to each item of the request, and asks once more otherwise.
It writes `id<TAB>label<TAB>note` for each item, as `merge.py` reads it.
"""

import argparse
import itertools
import json
import re
import urllib.request
from pathlib import Path

import common

ITEM = re.compile(r"^### (\d+)$", re.MULTILINE)
ANSWER = re.compile(r"^\s*(\d+)\t(\w+)(?:\t(.*))?$")


def ask(url: str, model: str, key: str | None, system: str, prompt: str) -> str:
    """Returns the answer of the model to `prompt`, with `system` as its instructions."""
    body = {
        "model": model,
        "temperature": 0,
        "messages": [{"role": "system", "content": system}, {"role": "user", "content": prompt}],
    }
    request = urllib.request.Request(url.rstrip("/") + "/chat/completions", json.dumps(body).encode(), method="POST")
    request.add_header("Content-Type", "application/json")
    if key:
        request.add_header("Authorization", f"Bearer {key}")
    with urllib.request.urlopen(request, timeout=600) as response:
        return json.load(response)["choices"][0]["message"]["content"]


def main() -> None:
    """Runs the command line."""
    parser = argparse.ArgumentParser()
    parser.add_argument("--batch", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--url", required=True)
    parser.add_argument("--model", required=True)
    parser.add_argument("--key")
    parser.add_argument("--chunk", type=int, default=20)
    args = parser.parse_args()
    system = (Path(__file__).parent / "spec.md").read_text()
    system += "\nAnswer only with the output lines, one for each item: number, tab, label, tab, note.\n"
    text = args.batch.read_text()
    starts = [match.start() for match in ITEM.finditer(text)] + [len(text)]
    parts = [text[a:b] for a, b in itertools.pairwise(starts)]
    lines = []
    for at in range(0, len(parts), args.chunk):
        chunk = parts[at : at + args.chunk]
        wanted = [int(ITEM.match(part).group(1)) for part in chunk]
        for _ in range(2):
            got = {}
            for line in ask(args.url, args.model, args.key, system, "".join(chunk)).splitlines():
                match = ANSWER.match(line)
                if match and match.group(2) in (*common.LABELS, "unsure"):
                    got[int(match.group(1))] = (match.group(2), match.group(3) or "")
            if all(number in got for number in wanted):
                break
        lines += [f"{number}\t{got[number][0]}\t{got[number][1]}" for number in wanted if number in got]
        missing = [number for number in wanted if number not in got]
        if missing:
            print(f"no label for {missing}")
    args.out.write_text("\n".join(lines) + "\n")
    print(f"{len(lines)} of {len(parts)} items labeled")


if __name__ == "__main__":
    main()
