"""What goes wrong in real life: several processes, cuts in the middle, damaged files and secrets."""

import json
import os
import sys
import unittest
from pathlib import Path

from asobu_ia_port import Fail
from common import Case, Talk

SRC = str(Path(__file__).parents[1] / "src")
# Runs the app, and the program is cut the moment before it puts a file in its place for the time number CUT.
CUT = """
import os, runpy, sys
sys.path[:0] = [os.path.dirname(os.environ["APP"]), os.environ["SRC"]]
real, left = os.replace, [int(os.environ["CUT"])]
def replace(a, b):
    if os.environ["ONLY"] in str(b):
        left[0] -= 1
        if left[0] == 0:
            os._exit(77)
    return real(a, b)
os.replace = replace
runpy.run_path(os.environ["APP"], run_name="__main__")
"""
WINDOW = """
import json, os, sys, time
from pathlib import Path
sys.path[:0] = [os.path.dirname(os.environ["APP"]), os.environ["SRC"]]
from app import make
desk = make(Path(os.environ["NOTES_FOLDER"]), {}).desk()
print("open", flush=True)
while not (l := desk.requests()):
    time.sleep(0.02)
desk.accept(l[0].id)
print("accepted", flush=True)
time.sleep(60)
"""


class Several(Case):
    def test_all_the_changes_are_there(self):
        some = [self.start("ai", "add", f"text=n{i}") for i in range(12)]
        for p in some:
            self.assertEqual(json.loads(p.communicate(timeout=60)[0])["ok"], True)
        notes = json.loads((self.folder / "notes.json").read_text())["notes"]
        self.assertEqual(sorted(notes), sorted(f"n{i}" for i in range(12)))

    def test_a_yes_is_spent_once(self):
        with self.port().desk() as desk:
            self.assertEqual(self.code("send"), "needs_person")
            self.yes(desk, "send")
            some = [self.start("ai", "send") for _ in range(6)]
            answers = [json.loads(p.communicate(timeout=60)[0]) for p in some]
        self.assertEqual(sum(a["ok"] for a in answers), 1)
        self.assertEqual((self.folder / "sent").read_text(), "x")

    def test_one_window(self):
        with self.port().desk():
            with self.assertRaises(Fail) as e:
                self.port().desk()
            self.assertEqual(e.exception.code, "window_open")
            # Looking whether it is open does not look like another window, even many at once.
            some = [self.start("ai", "status") for _ in range(6)]
            for p in some:
                self.assertTrue(json.loads(p.communicate(timeout=60)[0])["data"]["window_open"])
        self.port().desk().close()

    def test_a_window_that_dies(self):
        env = {"APP": str(Path(__file__).with_name("app.py")), "SRC": SRC}
        code = self.folder / "window.py"
        code.write_text(WINDOW)
        p = self.start(app=code, env=env)
        self.assertEqual(p.stdout.readline().strip(), b"open")
        self.assertEqual(self.code("send"), "needs_person")
        self.assertEqual(p.stdout.readline().strip(), b"accepted")
        p.kill()
        p.wait()
        self.assertEqual(self.code("send"), "window_closed")
        with self.port().desk() as desk:
            self.assertEqual(desk.requests(), [])
            self.assertEqual(self.code("send"), "needs_person")
        self.assertFalse((self.folder / "sent").exists())


class Cut(Case):
    def cut(self, only: str, at: int, *args: str) -> int:
        code = self.folder / "cut.py"
        code.write_text(CUT)
        env = {"APP": str(Path(__file__).with_name("app.py")), "SRC": SRC, "CUT": str(at), "ONLY": only}
        p = self.start("ai", *args, app=code, env=env)
        p.communicate(timeout=60)
        return p.returncode

    def test_in_every_moment_of_a_change(self):
        self.ai("add", "text=first")
        for at in range(1, 12):
            old = json.loads((self.folder / "notes.json").read_text())["notes"]
            ended = self.cut("", at, "add", f"text=n{at}")
            now = json.loads((self.folder / "notes.json").read_text())["notes"]
            self.assertIn(now, (old, [*old, f"n{at}"]))
            self.assertEqual(self.ai("list")["data"]["notes"], now)
            # Undo knows whether it was saved.
            undone = self.ai("undo")
            self.assertTrue(undone["ok"], undone)
            self.assertEqual(self.ai("list")["data"]["notes"], now[:-1])
            self.ai("add", "text=again")
            if ended == 0:
                break
        else:
            self.fail("it never got to the end")
        self.assertGreater(at, 2)

    def test_a_yes_does_not_come_back(self):
        self.ai("add", "text=a")
        with self.port().desk() as desk:
            self.assertEqual(self.code("send"), "needs_person")
            self.yes(desk, "send")
            # Cut when it was going to write that the yes is spent: nothing was sent.
            self.assertEqual(self.cut("requests.json", 1, "send"), 77)
            self.assertFalse((self.folder / "sent").exists())
            self.assertTrue(self.ai("send")["ok"])
            self.assertEqual(self.code("send"), "needs_person")
            self.assertEqual(self.code("clear"), "needs_person")
            self.yes(desk, "clear")
            # Cut after that, before the change is saved: it asks again.
            self.assertEqual(self.cut("notes.json", 1, "clear"), 77)
            self.assertEqual(self.ai("list")["data"]["notes"], ["a"])
            self.assertEqual(self.code("clear"), "needs_person")


class Pressing(Case):
    def test_twice_and_too_soon(self):
        self.setup = {"time_to_read": 0.3}
        with self.port().desk() as desk:
            self.ai("add", "text=a")
            self.code("clear")
            (r,) = desk.requests()
            with self.assertRaises(Fail) as e:
                desk.accept(r.id)
            self.assertEqual(e.exception.code, "too_soon")
            self.yes(desk, "clear")
            desk.accept(r.id)
            # Another one came to the screen under the pointer.
            self.code("send")
            new = desk.requests()[1]
            with self.assertRaises(Fail):
                desk.accept(new.id)
            self.assertEqual([r.answer for r in desk.requests()], ["accepted", "pending"])
            desk.hidden()
            self.assertFalse(desk.can_accept(new.id))
            # A no always counts, also after a yes.
            desk.reject(r.id)
            self.assertEqual(self.code("clear"), "rejected_by_person")

    def test_what_is_shown_is_what_is_done(self):
        with self.port().desk() as desk:
            self.ai("add", "text=a")
            self.code("clear")
            self.yes(desk, "clear")
            self.ai("add", "text=b")
            self.assertEqual(self.code("clear"), "needs_person")
            self.assertEqual(self.ai("list")["data"]["notes"], ["a", "b"])


class Damaged(Case):
    BAD = (b"", b"{", b"[1]", b'[{"id": 1}]', b"\xff\xfe\x00", b"null", b'[{"a": NaN}]')

    def test_requests(self):
        with self.port().desk() as desk:
            self.ai("add", "text=a")
            self.code("clear")
            self.yes(desk, "clear")
            for bad in self.BAD:
                (self.folder / "port/requests.json").write_bytes(bad)
                self.assertEqual(self.code("clear"), "needs_person", bad)
                self.assertEqual((self.folder / "port/requests.json.damaged").read_bytes(), bad)
        self.assertEqual(self.ai("list")["data"]["notes"], ["a"])

    def test_undo_and_what_needed_the_person(self):
        with self.port().desk() as desk:
            self.ai("add", "text=a")
            self.code("clear")
            self.yes(desk, "clear")
            self.assertTrue(self.ai("clear")["ok"])
            kept = (self.folder / "port/permitted.json").read_bytes()
            for bad in (*self.BAD, None):
                if bad is None:
                    (self.folder / "port/permitted.json").unlink()
                else:
                    (self.folder / "port/permitted.json").write_bytes(bad)
                self.assertEqual(self.code("undo"), "needs_person", bad)
            (self.folder / "port/permitted.json").write_bytes(kept)
            for bad in self.BAD:
                (self.folder / "port/undo.json").write_bytes(bad)
                self.assertEqual(self.code("undo"), "nothing_to_undo", bad)

    def test_the_key(self):
        with self.port().desk() as desk:
            self.code("send")
            self.yes(desk, "send")
            (self.folder / "port/key").write_bytes(b"\x00\x00")
            # The yes was for another key.
            self.assertEqual(self.code("send"), "needs_person")

    def test_another_version(self):
        self.ai("add", "text=a")
        for other in ("1", "1002", "7" * 40):
            (self.folder / "port/key").write_text(f"{other} {'a' * 32}")
            before = self.written()
            for action in (["list"], ["add", "text=b"], ["wait", "seconds=1"]):
                self.assertEqual(self.code(*action), "other_version")
            self.assertEqual(self.written(), before)
            with self.assertRaises(Fail):
                self.port().desk()

    def test_the_file_of_the_app(self):
        for bad in (b"{", b'{"notes": 1}', b'{"notes": [], "token": "hunter2", "more": 1}', b"\xff", b'{"notes": ["\\ud800"]}'):
            (self.folder / "notes.json").write_bytes(bad)
            v = self.ai("add", "text=a")
            self.assertEqual(v["error"]["code"], "bad_file", bad)
            self.assertNotIn("hunter2", json.dumps(v) + self.errors.decode("utf-8", "replace"))
            self.assertEqual((self.folder / "notes.json").read_bytes(), bad)

    def test_the_history(self):
        self.ai("add", "text=a")
        with open(self.folder / "port/history.jsonl", "ab") as f:
            f.write(b'{"cut": ')
        self.ai("add", "text=b")
        with self.port().desk() as desk:
            self.assertEqual([h.action for h in desk.history()], ["add", "add"])


class Secrets(Case):
    def test_they_are_written_nowhere(self):
        secret = "hunter2-very-secret"
        with self.port().desk() as desk:
            self.assertTrue(self.ai("set_token", f"token={secret}")["ok"])
            self.assertEqual(self.code("log_in", f"token={secret}2"), "needs_person")
            (r,) = desk.requests()
            self.assertIn("(hidden)", r.text)
            self.assertNotIn(secret, r.text)
            # The yes is for that one, and not for another that looks the same.
            self.yes(desk, "log_in")
            self.assertEqual(self.code("log_in", f"token={secret}3"), "needs_person")
            self.assertTrue(self.ai("log_in", f"token={secret}2")["ok"])
            self.assertEqual(self.code("undo"), "holds_secret")
            # Sent as something else, or where it does not go.
            self.assertEqual(self.code("set_token", f"token={secret}", "token=b"), "invalid_argument")
            self.assertEqual(self.code("set_token", f"tokn={secret}"), "unknown_argument")
            v = self.ai("set_token", "--json", json.dumps({"token": [secret]}))
            self.assertNotIn(secret, json.dumps(v))
        self.assertNotIn(secret, self.written())
        self.assertIn(secret, (self.folder / "notes.json").read_text())

    def test_also_in_a_field_that_nobody_marked(self):
        app = self.folder / "other.py"
        app.write_text(
            "import os, sys\nsys.path.insert(0, os.environ['SRC'])\n"
            "from typing import Annotated\nfrom asobu_ia_port import Arg, Port, Saved\n"
            f"port = Port('x', '1', Saved(r'{self.folder / 'x.json'}', dict), folder=r'{self.folder / 'port'}')\n"
            "@port.change\ndef put(app, key: Annotated[str, Arg(secret=True)]):\n    'Puts.'\n"
            "    app['url'] = f'https://a?key={key}'\n    app[key] = 1\n    app['ok'] = True\n"
            "@port.change\ndef fails(app, key: Annotated[str, Arg(secret=True)]):\n    'Fails.'\n    int(key)\n"
            "port.run()\n"
        )
        os.environ["SRC"] = SRC
        self.addCleanup(os.environ.pop, "SRC")
        self.assertTrue(self.ai("put", "key=hunter2", app=app)["ok"])
        self.assertNotIn("hunter2", self.written())
        v = self.ai("fails", "key=hunter2", app=app)
        self.assertEqual(v["error"]["code"], "action_failed")
        self.assertNotIn("hunter2", json.dumps(v) + self.errors.decode("utf-8", "replace") + self.written())
        self.assertIn("int(key)", self.errors.decode("utf-8", "replace"))


NOISY = """
import os, subprocess, sys
sys.path.insert(0, os.environ["SRC"])
from asobu_ia_port import Call, Port, Saved
folder = os.environ["NOTES_FOLDER"]
port = Port("x", "1", Saved(folder + "/x.json", dict))
print("starting: \\u00e9\\u4f60")
@port.change
def noise(app):
    "Makes noise."
    print("hello from the app")
    os.write(1, b"straight to the output\\n")
    child = "import sys; print('child', repr(sys.stdin.read()))"
    if "pythonw" not in sys.executable:
        # Without a console, Windows gives it a new one: far from the answers, but it would wait for somebody there.
        subprocess.run([sys.executable, "-c", child], timeout=20)
    subprocess.run("echo shell", shell=True, timeout=20)
    try:
        input("name? ")
    except EOFError:
        app["asked"] = "nobody"
    return app
@port.change
def leave(app):
    "Ends the program."
    sys.exit(3)
@port.ask
def sure(app):
    "Asks."
@port.change
def careless(app, call: "Call"):
    "Catches everything."
    app["done"] = True
    try:
        call.need_yes("Really?")
    except Exception:
        pass
port.run()
"""


class Output(Case):
    def setUp(self):
        super().setUp()
        self.app = self.folder / "noisy.py"
        self.app.write_text(NOISY)
        os.environ["SRC"] = SRC
        self.addCleanup(os.environ.pop, "SRC", None)

    def test_only_answers_come_out(self):
        self.assertEqual(self.ai("noise", app=self.app)["data"], {"asked": "nobody"})
        for said in ("hello from the app", "straight to", "child ''", "shell"):
            self.assertIn(said, self.errors.decode("utf-8", "replace"))
        self.assertEqual(self.ai("leave", app=self.app)["error"]["code"], "action_failed")

    def test_by_mcp(self):
        self.mcp()

    def test_without_a_console(self):
        """`pythonw`, as many windows are started."""
        w = Path(sys.executable).with_name("pythonw.exe")
        if not w.exists():
            self.skipTest("there is no pythonw here")
        self.mcp(str(w))

    def mcp(self, python: str = sys.executable):
        talk = Talk(self, app=self.app, python=python)
        hello = {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}
        self.assertEqual(talk.say(json.dumps(hello))["result"]["protocolVersion"], "2025-06-18")
        call = {"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "noise"}}
        for _ in range(2):
            self.assertEqual(talk.say(json.dumps(call))["result"]["structuredContent"]["data"], {"asked": "nobody"})
        errors = talk.p.communicate(timeout=20)[1].decode("utf-8", "replace")
        for said in ("hello from the app", "straight to", *["child ''", "shell"] * ("pythonw" not in python)):
            self.assertEqual(errors.count(said), 2, errors)

    def test_with_the_input_closed(self):
        code = self.folder / "closed.py"
        code.write_text(f"import os, runpy\nos.close(0)\nrunpy.run_path({str(self.app)!r}, run_name='__main__')\n")
        self.assertIn("app", self.ai("help", app=code)["data"])

    def test_a_refusal_that_the_app_catches(self):
        self.assertEqual(self.ai("careless", app=self.app)["error"]["code"], "window_closed")
        self.assertFalse((self.folder / "x.json").exists())


if __name__ == "__main__":
    unittest.main()
