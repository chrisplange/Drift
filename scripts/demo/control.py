# Adapted from SolidCraft's examples/demo/enclosure_mcp.py (control, control_token)
# (https://github.com/tangency-labs/solidcraft, commit 8601611d), Copyright (c) 2026
# SolidCraft contributors, used under the Apache License, Version 2.0 (see
# THIRD-PARTY-NOTICES.txt and scripts/upstream/SolidCraft-LICENSE-APACHE.txt).
# Changed for Drift: Drift's token folder and request shape, one connection for many requests,
# and stills.

"""A client for Drift's UI control channel (`drift --control PORT`).

Drift listens on 127.0.0.1:PORT and leaves a token in `<folder>/<PORT>.token`, where the
folder is DRIFT_CONTROL_DIR if set, else `%LOCALAPPDATA%\\Drift\\control` on Windows
(`~/Library/Application Support/Drift/control` on macOS, `$XDG_STATE_HOME/Drift/control`
elsewhere). Requests and answers are one JSON object per line; see
crates/drift-app/src/control/mod.rs for the commands.

    from control import Control
    ui = Control(7979)
    ui.call("ui.pointer", {"action": "click", "x": 30, "y": 200})
"""

import base64
import json
import os
import socket
import sys
import time
from pathlib import Path


def control_dir():
    if os.environ.get("DRIFT_CONTROL_DIR"):
        return Path(os.environ["DRIFT_CONTROL_DIR"])
    if sys.platform == "win32":
        base = Path(os.environ["LOCALAPPDATA"])
    elif sys.platform == "darwin":
        base = Path.home() / "Library/Application Support"
    else:
        base = Path(os.environ.get("XDG_STATE_HOME") or Path.home() / ".local/state")
    return base / "Drift" / "control"


class ControlError(RuntimeError):
    pass


class Control:
    """One connection to a Drift window started with --control PORT."""

    def __init__(self, port, wait=30.0):
        self.port = port
        token_file = control_dir() / f"{port}.token"
        deadline = time.time() + wait
        while True:
            try:
                self.token = token_file.read_text(encoding="utf-8").strip()
                self.sock = socket.create_connection(("127.0.0.1", port), timeout=60)
                break
            except OSError:
                if time.time() > deadline:
                    raise ControlError(f"no Drift listening on port {port} (token file {token_file})")
                time.sleep(0.2)
        self.reader = self.sock.makefile("r", encoding="utf-8", newline="\n")
        self.next_id = 0

    def call(self, method, params=None):
        """Send one request and give back its result (a ControlError if Drift refused it)."""
        self.next_id += 1
        msg = {"id": self.next_id, "token": self.token, "method": method, "params": params or {}}
        self.sock.sendall((json.dumps(msg) + "\n").encode("utf-8"))
        line = self.reader.readline()
        if not line:
            raise ControlError("Drift closed the connection")
        answer = json.loads(line)
        if not answer.get("ok"):
            raise ControlError(f"{method} {params}: {answer.get('error')}")
        return answer.get("result")

    def render(self, path):
        """Save a still of the window as a PNG."""
        still = self.call("ui.render")
        Path(path).write_bytes(base64.b64decode(still["png"]))
        return still

    def close(self):
        self.sock.close()
