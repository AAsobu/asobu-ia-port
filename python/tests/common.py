"""Starts the app as an assistant does: in a process of its own."""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

from app import make

APP = Path(__file__).with_name("app.py")
ALL = os.environ.get("KEEP_TESTS_IN")
QUIET = {"creationflags": subprocess.CREATE_NO_WINDOW} if sys.platform == "win32" else {}


class Case(unittest.TestCase):
    def setUp(self) -> None:
        self.folder = Path(tempfile.mkdtemp(prefix="notes_", dir=ALL))
        self.addCleanup(shutil.rmtree, self.folder, ignore_errors=True)
        self.setup: dict = {}

    def port(self):
        return make(self.folder, self.setup)

    def start(self, *args: str, app: Path = APP, python: str = sys.executable, **more) -> subprocess.Popen:
        env = os.environ | {"NOTES_FOLDER": str(self.folder), "NOTES_SETUP": json.dumps(self.setup)}
        env |= {"PYTHONDONTWRITEBYTECODE": "1"} | more.pop("env", {})
        pipe = subprocess.PIPE
        kinds = {"stdin": pipe, "stdout": pipe, "stderr": pipe} | QUIET | more
        p = subprocess.Popen([python, str(app), *args], env=env, **kinds)
        self.addCleanup(self.stop, p)
        return p

    @staticmethod
    def stop(p: subprocess.Popen) -> None:
        for pipe in (p.stdin, p.stdout, p.stderr):
            if pipe is not None:
                pipe.close()
        if p.poll() is None:
            try:
                p.wait(3)
            except subprocess.TimeoutExpired:
                p.kill()
                p.wait()

    def ai(self, *args: str, input: bytes = b"", app: Path = APP) -> dict:
        p = self.start("ai", *args, app=app)
        out, self.errors = p.communicate(input, 60)
        self.assertEqual(out.count(b"\n"), 1, (out, self.errors))
        self.assertTrue(out.endswith(b"\n"))
        v = json.loads(out.decode("ascii"))
        self.assertEqual(p.returncode, 0 if v["ok"] else 1)
        return v

    def code(self, *args: str) -> str | None:
        """What it fails with."""
        return self.ai(*args).get("error", {}).get("code")

    def yes(self, desk, about: str) -> None:
        """The person reads it and says yes."""
        r = next(r for r in desk.requests() if r.action == about and r.answer == "pending")
        while not desk.can_accept(r.id):
            time.sleep(0.02)
            desk.requests()
        desk.accept(r.id)

    def written(self) -> str:
        """All that is in the port's folder."""
        files = [f for f in (self.folder / "port").rglob("*") if f.is_file()]
        return "".join(f"{f.name}\n{f.read_bytes().decode('utf-8', 'replace')}\n" for f in files if f.suffix != ".lock")


class Talk:
    """A conversation by MCP with a process."""

    def __init__(self, case: Case, *args: str, **more):
        self.p = case.start("mcp", *args, **more)

    def say(self, line: str) -> dict | list | None:
        """A line with no answer is noticed because the answer to the next one comes first."""
        after = '{"jsonrpc": "2.0", "id": "after", "method": 5}'
        self.p.stdin.write(line.encode() + b"\n" + after.encode() + b"\n")
        self.p.stdin.flush()
        got = json.loads(self.p.stdout.readline())
        if got == {"jsonrpc": "2.0", "id": None, "error": {"code": -32600, "message": "It has no method."}}:
            return None
        json.loads(self.p.stdout.readline())
        return got
