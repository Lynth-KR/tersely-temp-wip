"""Renames Rust symbols with rust-analyzer, one after the other, and applies its edits to the files.

The command is ``python3 tools/rename/ra_rename.py REPOSITORY LIST [--log FILE]``.

Each line of LIST is ``PATH:LINE[:COLUMN] OLD NEW``.
PATH is relative to REPOSITORY, LINE counts from 1, and COLUMN is the byte in the line, from 1.
Without COLUMN, the first occurrence of OLD as a whole word on the line names the symbol.
The script skips a line that starts with ``#`` and an empty line.

rust-analyzer renames every reference that it resolves, also in other files and in intra-doc links.
It does not rename a mention of the name in the prose of a comment, so ``find_mentions.py`` lists those.
The script stops at the first rename that rust-analyzer refuses, and prints the reason.
"""

import json
import os
import pathlib
import re
import subprocess
import sys
import threading
import time


class Server:
    """A rust-analyzer process that speaks LSP over its standard input and output."""

    def __init__(self, root: pathlib.Path):
        self.process = subprocess.Popen(
            ["rust-analyzer"], cwd=root, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL
        )
        self.next_request_id = 1
        self.responses = {}
        self.is_quiescent = False
        self.condition = threading.Condition()
        threading.Thread(target=self.read_messages, daemon=True).start()

    def send(self, message: dict):
        body = json.dumps(message).encode()
        self.process.stdin.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
        self.process.stdin.flush()

    def read_messages(self):
        stream = self.process.stdout
        while True:
            header = b""
            while not header.endswith(b"\r\n\r\n"):
                byte = stream.read(1)
                if not byte:
                    return
                header += byte
            length = int(re.search(rb"Content-Length: (\d+)", header).group(1))
            message = json.loads(stream.read(length))
            with self.condition:
                if "id" in message and "method" not in message:
                    self.responses[message["id"]] = message
                elif message.get("method") == "experimental/serverStatus":
                    self.is_quiescent = message["params"].get("quiescent", False)
                elif "id" in message:
                    # A request of the server, such as `window/workDoneProgress/create`, receives an empty result.
                    self.send({"jsonrpc": "2.0", "id": message["id"], "result": None})
                self.condition.notify_all()

    def request(self, method: str, params: dict) -> dict:
        request_id = self.next_request_id
        self.next_request_id += 1
        self.send({"jsonrpc": "2.0", "id": request_id, "method": method, "params": params})
        with self.condition:
            self.condition.wait_for(lambda: request_id in self.responses)
            return self.responses.pop(request_id)

    def notify(self, method: str, params: dict):
        self.send({"jsonrpc": "2.0", "method": method, "params": params})

    def wait_until_quiescent(self):
        # The server reports `quiescent` when it has loaded the workspace and finished its work.
        time.sleep(0.5)
        with self.condition:
            self.condition.wait_for(lambda: self.is_quiescent)


def parse_list(text: str):
    renames = []
    for number, line in enumerate(text.splitlines(), start=1):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        match = re.fullmatch(r"(\S+?):(\d+)(?::(\d+))?\s+(\S+)\s+(\S+)", line)
        if not match:
            sys.exit(f"line {number} of the list is not `<path>:<line>[:<column>] <old> <new>`: {line}")
        path, line_number, column, old_name, new_name = match.groups()
        renames.append((path, int(line_number), int(column) if column else None, old_name, new_name))
    return renames


def byte_of_name(line_text: str, old_name: str, column: int | None) -> int:
    """Returns the byte in ``line_text`` where the symbol ``old_name`` starts."""
    if column is not None:
        byte = column - 1
        if line_text.encode()[byte : byte + len(old_name.encode())] != old_name.encode():
            sys.exit(f"`{old_name}` does not start at column {column} of: {line_text}")
        return byte
    match = re.search(rf"(?<![A-Za-z0-9_]){re.escape(old_name)}(?![A-Za-z0-9_])", line_text)
    if not match:
        sys.exit(f"`{old_name}` is not a word of: {line_text}")
    return len(line_text[: match.start()].encode())


def apply_text_edits(text: str, edits: list) -> str:
    """Applies LSP edits whose positions count bytes of UTF-8, from the last to the first."""
    data = text.encode()
    line_starts = [0]
    for index, byte in enumerate(data):
        if byte == ord("\n"):
            line_starts.append(index + 1)

    def offset_of(position):
        return line_starts[position["line"]] + position["character"]

    ordered = sorted(edits, key=lambda edit: offset_of(edit["range"]["start"]), reverse=True)
    for edit in ordered:
        start = offset_of(edit["range"]["start"])
        end = offset_of(edit["range"]["end"])
        data = data[:start] + edit["newText"].encode() + data[end:]
    return data.decode()


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    root = pathlib.Path(sys.argv[1]).resolve()
    renames = parse_list(pathlib.Path(sys.argv[2]).read_text())
    if "--log" in sys.argv:
        with open(sys.argv[sys.argv.index("--log") + 1], "w") as log:
            rename_all(root, renames, log)
    else:
        rename_all(root, renames, sys.stdout)


def rename_all(root: pathlib.Path, renames: list, log):
    """Renames each entry of ``renames`` in order, and writes one line for each to ``log``."""
    server = Server(root)
    response = server.request(
        "initialize",
        {
            "processId": os.getpid(),
            "rootUri": root.as_uri(),
            "capabilities": {
                # UTF-8 positions count bytes, so a position maps to a byte of the file with no conversion.
                "general": {"positionEncodings": ["utf-8"]},
                "workspace": {"workspaceEdit": {"documentChanges": True}},
                "experimental": {"serverStatusNotification": True},
            },
        },
    )
    encoding = response["result"]["capabilities"].get("positionEncoding", "utf-16")
    if encoding != "utf-8":
        sys.exit(f"rust-analyzer offers the position encoding {encoding}, and the script needs utf-8")
    server.notify("initialized", {})
    print("waiting for rust-analyzer to load the workspace", file=log, flush=True)
    server.wait_until_quiescent()

    versions = {}

    def sync(path: pathlib.Path, text: str):
        uri = path.as_uri()
        if uri in versions:
            versions[uri] += 1
            server.notify(
                "textDocument/didChange",
                {"textDocument": {"uri": uri, "version": versions[uri]}, "contentChanges": [{"text": text}]},
            )
        else:
            versions[uri] = 1
            server.notify(
                "textDocument/didOpen",
                {"textDocument": {"uri": uri, "languageId": "rust", "version": 1, "text": text}},
            )

    for path, line_number, column, old_name, new_name in renames:
        file_path = root / path
        text = file_path.read_text()
        sync(file_path, text)
        line_text = text.split("\n")[line_number - 1]
        position = {"line": line_number - 1, "character": byte_of_name(line_text, old_name, column)}
        document = {"uri": file_path.as_uri()}
        prepared = server.request("textDocument/prepareRename", {"textDocument": document, "position": position})
        if prepared.get("error") or not prepared.get("result"):
            sys.exit(f"{path}:{line_number} {old_name}: rust-analyzer refuses the rename: {prepared.get('error')}")
        renamed = server.request(
            "textDocument/rename", {"textDocument": document, "position": position, "newName": new_name}
        )
        if renamed.get("error"):
            sys.exit(f"{path}:{line_number} {old_name}: rust-analyzer refuses the rename: {renamed['error']}")
        workspace_edit = renamed["result"] or {}
        edits_by_uri = {}
        for change in workspace_edit.get("documentChanges", []):
            if "textDocument" not in change:
                sys.exit(
                    f"{path}:{line_number} {old_name}: the rename also renames a file, which the script does not do"
                )
            edits_by_uri.setdefault(change["textDocument"]["uri"], []).extend(change["edits"])
        for uri, edits in workspace_edit.get("changes", {}).items():
            edits_by_uri.setdefault(uri, []).extend(edits)
        count = 0
        for uri, edits in sorted(edits_by_uri.items()):
            changed_path = pathlib.Path(uri.removeprefix("file://"))
            new_text = apply_text_edits(changed_path.read_text(), edits)
            changed_path.write_text(new_text)
            sync(changed_path, new_text)
            count += len(edits)
        files = ", ".join(
            pathlib.Path(uri.removeprefix("file://")).relative_to(root).as_posix() for uri in sorted(edits_by_uri)
        )
        print(f"{path}:{line_number} {old_name} -> {new_name}: {count} edits in {files}", file=log, flush=True)
        # The server applies each change of a document before it answers a later request, so the next rename reads them.

    server.request("shutdown", {})
    server.notify("exit", {})


if __name__ == "__main__":
    main()
