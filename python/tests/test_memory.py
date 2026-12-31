"""Data that is only in the memory of a window: the calls that travel, and what happens when the window hangs, is cut or
closes. `memory_app.py` is a window and its assistants as real programs; the rest is with threads."""

import contextlib
import io
import json
import os
import re
import sys
import threading
import time
import unittest
from dataclasses import dataclass, field
from pathlib import Path
from typing import Annotated
from unittest import mock

from asobu_ia_port import Arg, Call, Fail, Follow, Memory, Port, State, _mailbox
from asobu_ia_port._follow import follow
from asobu_ia_port._mcp import Session
from asobu_ia_port._port import Caller
from common import Case, Talk
from test_parts import Keyboard, Screen

PRIVATE, SECRET = "milk-and-bread", "hunter2-very-secret"
MINE = ("notes.txt", "x.call", "0123.answer", "photo.json", "F" * 32 + ".call", "0" * 32 + ".calls")


@dataclass
class Board:
    items: list[str] = field(default_factory=list)
    token: str = ""


def make(folder: Path, state=None, **setup) -> Port:
    setup = {"yes_after": 0, "window_answers": 5, "secrets": ["token"], "status": lambda b: len(b.items)} | setup
    port = Port("board", "1", Memory(Board) if state is None else state, folder=folder / "port", **setup)

    @port.read
    def show(app: Board):
        """All."""
        return app.items

    @port.change
    def add(app: Board, item: str):
        """Adds."""
        app.items.append(item)
        return len(app.items)

    @port.ask
    def wipe(app: Board):
        """Clears."""
        app.items.clear()

    @port.change
    def log_in(app: Board, token: Annotated[str, Arg(secret=True)]):
        """Keeps it."""
        app.token = token

    @port.change(outside=True)
    def slow(app: Board, call: Call, ms: int):
        """Takes its time."""
        port.ran += 1
        time.sleep(ms / 1000)
        return "done"

    @port.change
    def crash(app: Board):
        """Fails in the middle."""
        app.items.clear()
        1 / 0

    @port.change
    def leave(app: Board):
        """The program is being closed."""
        raise KeyboardInterrupt

    port.ran = 0
    return port


class InMemory(Case):
    def port(self, **setup) -> Port:
        return make(self.folder, **setup)

    @contextlib.contextmanager
    def window(self, port: Port | None = None):
        """A window that serves in its own thread, as a program that goes on."""
        port, ready, over = port or self.port(), threading.Event(), threading.Event()
        kept = []

        def live():
            with port.desk() as desk:
                kept.append(desk)
                ready.set()
                while not over.is_set():
                    desk.serve()
                    time.sleep(0.002)

        t = threading.Thread(target=live)
        t.start()
        self.assertTrue(ready.wait(10))
        try:
            yield kept[0]
        finally:
            over.set()
            t.join(20)

    def code(self, port: Port, action: str, **args) -> str:
        return port.call(action, args, name="eve").get("error", {}).get("code", "ok")

    def calls(self) -> list[str]:
        return sorted(f.name for f in (self.folder / "port/calls").iterdir())

    def letter(self, id: str, text, waited: bool = True):
        """Leaves a call by hand. Gives its lock."""
        calls = self.folder / "port/calls"
        (calls / f"{id}.call").write_text(text if isinstance(text, str) else json.dumps(text))
        lock = self.locks(id) if waited else None
        return lock

    def locks(self, id: str):
        lock = _mailbox.Box(self.port()._files).files._wait_lock(f"calls/{id}.lock", 1)
        self.addCleanup(lock.close)
        return lock

    # ---- what works as always

    def test_the_same_rules(self):
        far = self.port()
        with self.window() as desk:
            self.assertEqual(far.call("add", {"item": PRIVATE})["data"], 1)
            first = far.call("show")
            self.assertEqual(first["data"], [PRIVATE])
            self.assertEqual(self.code(far, "add", itm="x"), "unknown_argument")
            v = far.call("wipe", name="eve")["error"]
            self.assertEqual(v["code"], "needs_person")
            since = re.search('`since` "([0-9a-f]+)"', v["message"])[1]
            (r,) = desk.requests()
            self.assertEqual((r.by, r.answer), ("eve", "pending"))
            # What it asked itself is no news, and the answer travels with `wait`.
            self.assertFalse(far.call("wait", {"seconds": 1, "since": since}, name="eve")["data"]["changed"])
            desk.accept(r.id)
            v = far.call("wait", {"seconds": 20, "since": since}, name="eve")["data"]
            self.assertEqual((v["changed"], v["answered"]), (True, [{"id": r.id, "action": "wipe", "answer": "accepted"}]))
            self.assertEqual([self.code(far, "wipe") for _ in range(2)], ["ok", "needs_person"])
            self.assertEqual(self.code(far, "undo"), "needs_person")
            self.assertEqual(self.code(far, "add", item="c", revision=first["revision"]), "revision_changed")
            status = far.call("status")["data"]
            self.assertEqual((status["window_open"], status["data"], status["waiting_for_person"]), (True, 0, 2))
            self.assertEqual([(h.action, h.by, h.error) for h in desk.history()][:1], [("add", "(no name)", None)])
            self.assertEqual(len(desk.changes()), 2)
            desk.undo()
            self.assertEqual(desk.read().items, [PRIVATE])
            # Nothing of the data stays on the disk.
            self.assertNotIn(PRIVATE, self.written())
            self.assertEqual(self.calls(), [])
            self.assertFalse(list((self.folder / "port").glob("requests*")) + list((self.folder / "port").glob("undo*")))

    def test_each_window_starts_empty(self):
        port, far = self.port(), self.port()
        for _ in range(2):
            with self.window(port) as desk:
                self.assertEqual((desk.requests(), desk.changes()), ([], []))
                self.assertEqual(self.code(far, "add", item="a"), "ok")
                self.assertEqual(self.code(far, "wipe"), "needs_person")
        # With the same `Memory`, the data is what the program still has.
        self.assertEqual(port._state.data.items, ["a", "a"])

    def test_with_objects_of_its_own(self):
        live = Board(["a"])

        def put(new: Board):
            live.items[:], live.token = new.items, new.token

        port = self.port(state=State(lambda: live, put, in_memory=True))
        with self.window(port):
            self.assertEqual(self.code(self.port(), "add", item="b"), "ok")
            self.assertEqual(self.code(self.port(), "crash"), "action_failed")
        self.assertEqual(live.items, ["a", "b"])

    def test_inside_the_window_itself(self):
        port = self.port()
        with port.desk():
            start = time.monotonic()
            self.assertEqual(self.code(port, "add", item="a"), "ok")
            e = port.call("wipe")["error"]
            self.assertEqual(e["code"], "needs_person")
            # It would not wait there, so it is not told to.
            self.assertNotIn("`wait`", e["message"])
            self.assertIn("cannot wait here", port.call("wait", {"seconds": 20})["data"]["message"])
            self.assertLess(time.monotonic() - start, 5)

    def test_limits_and_chat(self):
        far = self.port(yes_in_chat=True, access=lambda who: "all" if who.by == "eve" else "read")
        near = self.port(access=lambda who: "all" if who.by == "eve" else "read")
        # The question is only for a window, and here there is always one or nothing.
        call = {"name": "wipe", "arguments": {}, "_meta": {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientInfo": {"name": "eve"},
            "io.modelcontextprotocol/clientCapabilities": {"elicitation": {}},
        }}  # fmt: skip
        line = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": call})
        self.assertIn("window_closed", Session(far).handle(line))
        with self.window(near):
            self.assertIn("needs_person", Session(far).handle(line))
            self.assertEqual(far.call("add", {"item": "a"}, name="x")["error"]["code"], "not_allowed")
            # The window looks at it too: the other program could be an older one.
            self.assertEqual(self.port().call("add", {"item": "a"}, name="x")["error"]["code"], "not_allowed")
            self.assertEqual(self.port().call("add", {"item": "a"}, name="eve", read_only=True)["error"]["code"], "read_only_connection")
        # Also when it waits or follows, which is not the same way in.
        with self.window(self.port(access=lambda who: "nothing")):
            for action, args in (("status", {}), ("wait", {"seconds": 1})):
                self.assertEqual(self.port().call(action, args)["error"]["code"], "not_allowed")
            out = []
            follow(self.port(), Caller("eve", "cli"), {"seconds": 1}, out.append)
            self.assertEqual([v["event"] for v in out], ["error", "end"])

    def test_a_look_for_the_window_before(self):
        with self.window() as desk:
            desk._server.id = "0" * 32
            desk._server.looked = float("inf")
            self.assertEqual(self.port().call("wait", {"seconds": 1})["data"]["status"]["phase"], "closed")

    # ---- a window that is not there, hangs or is cut

    def test_closed(self):
        far = self.port()
        self.assertEqual([self.code(far, a) for a in ("show", "wipe", "undo", "requests")], ["window_closed"] * 4)
        self.assertEqual(self.code(far, "add", item="a"), "window_closed")
        v = far.call("status")
        self.assertEqual((v["data"]["phase"], v["data"]["can_now"]), ("closed", {"read": False, "change": False}))
        self.assertNotIn("revision", v)
        self.assertTrue(far.call("help")["ok"])
        self.assertEqual(self.calls(), [])
        # Waiting for it to open.
        v = far.call("wait", {"seconds": 1})["data"]
        self.assertFalse(v["changed"])
        got = []
        t = threading.Thread(target=lambda: got.append(self.port().call("wait", {"seconds": 20, "since": v["mark"]})))
        t.start()
        time.sleep(0.1)
        with self.window():
            t.join(20)
        self.assertEqual((got[0]["data"]["changed"], got[0]["data"]["status"]["window_open"]), (True, True))

    def test_hung(self):
        far, near = self.port(window_answers=0.2), self.port()
        with near.desk() as desk:
            start = time.monotonic()
            self.assertEqual(self.code(far, "add", item="a"), "window_not_answering")
            self.assertLess(time.monotonic() - start, 2)
            # When it comes back there is nothing left to do.
            self.assertEqual((desk.serve(), near._state.data.items, self.calls()), (0, [], []))
            # What is refused anyway does not wait for it.
            far._window_answers = 60
            self.assertEqual(self.code(far, "add"), "missing_argument")

    def test_too_long(self):
        far, near = self.port(call_lasts=0.2), self.port()
        with self.window(near):
            e = far.call("slow", {"ms": 900})["error"]
            self.assertEqual(e["code"], "still_running")
            id = e["message"].split()[-1].strip(".")
            self.assertEqual(self.code(far, "result", id=id), "still_running")
            time.sleep(1.1)
            self.assertEqual(far.call("result", {"id": id})["data"], "done")
            for bad in (id, "../key", "x", "", "A" * 32):
                self.assertEqual(self.code(far, "result", id=bad), "no_such_call")
            self.assertEqual((near.ran, self.calls()), (1, []))

    def test_closed_or_cut_in_the_middle(self):
        for taken, want in ((False, "window_closed"), (True, "window_cut")):
            desk, got = self.port().desk(), []
            t = threading.Thread(target=lambda: got.append(self.code(self.port(), "add", item="a")))
            t.start()
            while not (found := list((self.folder / "port/calls").glob("*.call"))):
                time.sleep(0.001)
            if taken:
                os.rename(found[0], found[0].with_suffix(".taken"))
            desk.close()
            t.join(20)
            self.assertEqual((got, self.calls()), ([want], []))

    def test_an_answer_that_nobody_came_for(self):
        far = self.port(call_lasts=0.1)
        with self.window():
            id = far.call("slow", {"ms": 400})["error"]["message"].split()[-1].strip(".")
            time.sleep(0.6)
            self.assertEqual(self.calls(), [f"{id}.answer"])
        # It goes with the window.
        self.assertEqual(self.calls(), [])
        # What one that was cut left goes too, also if there is never another one, but not while it is still good.
        for end in ("answer", "taken", "lock"):
            (self.folder / f"port/calls/{id}.{end}").write_text("{}")
        self.assertEqual((self.code(far, "show"), len(self.calls())), ("window_closed", 3))
        old = time.time() - 700
        for name in self.calls():
            os.utime(self.folder / "port/calls" / name, (old, old))
        self.assertEqual((self.code(far, "show"), self.calls()), ("window_closed", []))

    # ---- what fails

    def test_an_action_that_fails(self):
        far, near = self.port(), self.port()
        with self.window(near), contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(self.code(far, "add", item="a"), "ok")
            self.assertEqual(self.code(far, "crash"), "action_failed")
            self.assertEqual(far.call("show")["data"], ["a"])

    def test_an_answer_that_cannot_be_written(self):
        near, far = self.port(), self.port()
        near.read("square", help="Too long.")(lambda app: 10**5000)
        near.read("odd", help="Not JSON.")(lambda app: "x")
        far.read("square", help="Too long.")(lambda app: 0)
        far.read("odd", help="Not JSON.")(lambda app: 0)
        real = near._answer

        def answer(who, action, args):
            return {"ok": True, "data": {1j}} if action == "odd" else real(who, action, args)

        with self.window(near), mock.patch.object(near, "_answer", answer):
            self.assertEqual(self.code(far, "square"), "cannot_save")
            self.assertEqual(self.code(far, "odd"), "action_failed")
            self.assertEqual(self.code(far, "show"), "ok")

    def test_the_folder_of_calls_is_gone(self):
        with self.port().desk() as desk:
            (self.folder / "port/calls").rmdir()
            self.assertEqual((desk.serve(), self.calls()), (0, []))

    def test_closed_by_an_action(self):
        near, far = self.port(), self.port()
        desk, got = near.desk(), []
        near.change("leave_it", help="Closes the window.")(lambda app: desk.close())
        far.change("leave_it", help="Closes the window.")(lambda app: 0)
        t = threading.Thread(target=lambda: got.append(self.code(far, "leave_it")))
        t.start()
        while t.is_alive():
            desk.serve()
        # Its answer was there or was not in time, but nothing stays.
        self.assertIn(got[0], ("ok", "window_cut"))
        self.assertEqual(self.calls(), [])

    def test_a_program_that_is_being_closed(self):
        near = self.port()
        with near.desk() as desk:
            got = []
            t = threading.Thread(target=lambda: got.append(self.code(self.port(), "leave")))
            t.start()
            with self.assertRaises(KeyboardInterrupt):
                while True:
                    desk.serve()
            t.join(20)
            self.assertEqual((got, self.calls()), (["action_failed"], []))

    def test_the_answer_cannot_be_written_yet(self):
        near, real = self.port(), _mailbox.Box.put
        fails = [3]

        def put(box, id, end, data, times=100):
            if end == "answer" and fails[0]:
                fails[0] -= 1
                raise PermissionError(13, "busy")
            real(box, id, end, data, times)

        with mock.patch.object(_mailbox.Box, "put", put), self.window(near):
            self.assertEqual(self.port().call("slow", {"ms": 0})["data"], "done")
        # It was not done again.
        self.assertEqual((near.ran, fails[0]), (1, 0))

    def test_an_action_that_makes_the_window_go_on(self):
        near = self.port()
        desk = near.desk()
        self.addCleanup(desk.close)
        near.change("dialog", help="Shows a dialog.")(lambda app: desk.serve())
        far, got = self.port(), []
        far.change("dialog", help="Shows a dialog.")(lambda app: 0)
        some = [threading.Thread(target=lambda a=a: got.append(far.call(*a)["data"])) for a in (("dialog",), ("add", {"item": "a"}))]
        for t in some:
            t.start()
        while any(t.is_alive() for t in some):
            desk.serve()
        # The one inside did nothing, and the other call was done after it.
        self.assertEqual(sorted(got), [0, 1])

    # ---- what is in the folder

    def test_nothing_of_others(self):
        near = self.port()
        calls = _mailbox.Box(near._files).folder
        for place in (calls, calls.parent):
            for name in MINE:
                (place / name).write_text("mine")
        with near.desk() as desk:
            window = json.loads((calls.parent / "window.json").read_text())
            self.assertEqual(window["version"], 1)
            good = {"version": 1, "window": window["id"], "kind": "call", "name": None, "via": "x", "read_only": False}
            good |= {"action": "add", "args": {"item": "z"}}
            # Whoever made this one is gone.
            self.letter("a" * 32, good, waited=False)
            self.assertEqual((desk.serve(), (calls / ("a" * 32 + ".call")).exists()), (0, False))
            for c, text, want in (
                ("1", good | {"window": "0" * 32}, "window_closed"),
                ("2", good | {"version": 2}, "other_version"),
                ("3", good | {"kind": "other"}, "other_version"),
                ("4", '{"version": 1', "io_error"),
                ("5", good | {"read_only": "no"}, "io_error"),
                ("6", {k: v for k, v in good.items() if k != "read_only"}, "io_error"),
                ("7", good | {"version": True}, "io_error"),
                ("8", good | {"name": 5}, "io_error"),
                ("9", "[]", "io_error"),
                ("b", "x" * (_mailbox.LETTER_MAX + 1), "io_error"),
                ("c", good | {"action": "help", "args": {}}, None),
                ("d", good | {"action": "wait", "args": {"seconds": 50}}, None),
            ):
                self.letter(c * 32, text)
                start = time.monotonic()
                self.assertEqual(desk.serve(), 1, c)
                self.assertLess(time.monotonic() - start, 2)
                v = json.loads((calls / f"{c * 32}.answer").read_text())
                self.assertEqual(v.get("error", {}).get("code"), want, c)
            self.assertEqual(near._state.data.items, [])
        for place in (calls, calls.parent):
            for name in MINE:
                self.assertEqual((place / name).read_text(), "mine")

    def test_links(self):
        near = self.port()
        calls, other = _mailbox.Box(near._files).folder, self.folder / "other"
        other.mkdir()
        (other / ("a" * 32 + ".answer")).write_text("theirs")
        try:
            os.symlink(other / ("a" * 32 + ".answer"), calls / ("a" * 32 + ".answer"))
        except OSError:
            pass
        else:
            with near.desk():
                self.assertEqual((other / ("a" * 32 + ".answer")).read_text(), "theirs")
            os.remove(calls / ("a" * 32 + ".answer"))
        calls.rmdir()
        if sys.platform == "win32":
            import _winapi

            _winapi.CreateJunction(str(other), str(calls))
        else:
            os.symlink(other, calls)
        self.addCleanup(os.rmdir if sys.platform == "win32" else os.remove, calls)
        with self.assertRaises(Fail):
            self.port().desk()
        self.assertEqual(self.code(self.port(), "show"), "io_error")
        self.assertEqual([f.name for f in other.iterdir()], ["a" * 32 + ".answer"])

    def test_too_many(self):
        with self.port().desk(), mock.patch.object(_mailbox, "CALLS_MAX", 2):
            for c in "ab":
                self.letter(c * 32, "{}")
            self.assertEqual(self.code(self.port(), "show"), "busy")

    def test_a_damaged_window_file(self):
        near, far = self.port(), self.port(window_answers=0.3)
        file = self.folder / "port/window.json"
        with near.desk() as desk:
            good = file.read_bytes()
            for bad in (b"", b"{", b"[]", b'{"id": 1}'):
                file.write_bytes(bad)
                self.assertEqual(self.code(far, "show"), "window_not_answering")
                desk._server.looked = -10
                desk.serve()
                self.assertEqual(file.read_bytes(), good)
            other = b'{"version": 2, "id": "x"}'
            file.write_bytes(other)
            desk._server.looked = -10
            desk.serve()
            self.assertEqual(file.read_bytes(), other)

    def test_secrets(self):
        with self.port().desk():
            with mock.patch.object(_mailbox, "write_whole", side_effect=AssertionError("written")):
                self.assertEqual(self.code(self.port(), "log_in", token=SECRET), "secret_not_carried")
        with self.window() as desk:
            self.assertEqual(self.code(self.port(secrets_in_calls=True), "log_in", token=SECRET), "ok")
            self.assertEqual(desk.read().token, SECRET)
            self.assertNotIn(SECRET, self.written())
            self.assertEqual(self.calls(), [])

    # ---- several

    def test_many_at_once_and_none_twice(self):
        far = [self.port() for _ in range(4)]
        near = self.port()
        with self.window(near):

            def go(n):
                for i in range(10):
                    self.assertEqual(self.code(far[n], "add", item=f"{n}-{i}"), "ok")

            some = [threading.Thread(target=go, args=(n,)) for n in range(4)]
            for t in some:
                t.start()
            for t in some:
                t.join(60)
        self.assertEqual(sorted(near._state.data.items), sorted(f"{n}-{i}" for n in range(4) for i in range(10)))
        self.assertEqual(self.calls(), [])

    def test_a_second_window(self):
        with self.window():
            other = self.port()
            for _ in range(3):
                with self.assertRaises(Fail) as e:
                    other.desk()
                self.assertEqual(e.exception.code, "window_open")
            # That program is not the window: it asks the one that is.
            self.assertEqual(self.code(other, "add", item="a"), "ok")
            self.assertEqual(self.port().call("show")["data"], ["a"])

    def test_following(self):
        far, out = self.port(follow=Follow(check=0.02)), []
        t = threading.Thread(target=follow, args=(far, Caller("eve", "cli"), {"seconds": 3}, out.append))
        t.start()
        time.sleep(0.3)
        with self.window():
            time.sleep(0.5)
            self.port().call("add", {"item": "a"})
            time.sleep(0.5)
        t.join()
        self.assertEqual([v["event"] for v in out], ["start", "change", "change", "change", "end"])
        self.assertEqual([v["data"]["phase"] for v in out[:-1]], ["closed", "standby", "standby", "closed"])
        self.assertEqual((out[2]["data"]["data"], "revision" in out[0], "revision" in out[2]), (1, False, True))

    def test_waking_a_window_that_sleeps(self):
        near, woken = self.port(), threading.Event()
        with near.desk() as desk:
            desk.on_call(woken.set)
            time.sleep(0.1)
            self.assertFalse(woken.is_set())
            got = []
            t = threading.Thread(target=lambda: got.append(self.code(self.port(), "add", item="a")))
            t.start()
            self.assertTrue(woken.wait(10))
            while t.is_alive():
                desk.serve()
            self.assertEqual(got, ["ok"])

    def test_the_console_serves_while_nobody_types(self):
        port, keys, out = self.port(), Keyboard(), Screen()

        def person():
            with port.desk() as desk:
                desk.console(show=lambda app: app.items, input=keys, output=out)

        t = threading.Thread(target=person)
        t.start()
        try:
            out.wait("> ")
            far = self.port()
            self.assertEqual(self.code(far, "add", item="a"), "ok")
            self.assertEqual(self.code(far, "wipe"), "needs_person")
            out.wait("WAITING FOR YOU: wipe")
            time.sleep(0.1)
            keys.type("yes\n")
            out.wait("accepted: wipe")
            self.assertEqual(self.code(far, "wipe"), "ok")
        finally:
            keys.type("quit\n")
            t.join(20)
        self.assertFalse(t.is_alive())

    # ---- declaring

    def test_mistakes(self):
        for wrong in (lambda: Port("x", "1", Memory(dict)), lambda: Memory(lambda: {1j}), lambda: make(self.folder).read("result")(len)):
            with self.assertRaises(Fail) as e:
                wrong()
            self.assertEqual(e.exception.code, "invalid_setup")
        self.assertNotIn("result", [a["name"] for a in Case.port(self).call("help")["data"]["actions"]])


WINDOW = Path(__file__).with_name("memory_app.py")


class RealPrograms(Case):
    """The window is a program, and each assistant is another one."""

    def test_two_assistants_and_a_window_that_dies(self):
        window = self.start(app=WINDOW)
        self.assertEqual(window.stdout.readline().strip(), b"open")
        one, two = Talk(self, app=WINDOW), Talk(self, app=WINDOW)
        for talk in (one, two):
            hello = {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}
            talk.say(json.dumps(hello))

        def tool(talk, name, **args):
            m = {"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": name, "arguments": args}}
            return talk.say(json.dumps(m))["result"]["structuredContent"]

        def go(talk, who):
            for i in range(10):
                self.assertTrue(tool(talk, "add", item=f"{who}{i}")["ok"])

        some = [threading.Thread(target=go, args=x) for x in ((one, "a"), (two, "b"))]
        for t in some:
            t.start()
        for t in some:
            t.join(60)
        self.assertEqual(len(self.ai("show", app=WINDOW)["data"]), 20)
        # It dies with a call in its hands.
        got = []
        t = threading.Thread(target=lambda: got.append(tool(one, "slow", ms=20000)))
        t.start()
        while not list((self.folder / "port/calls").glob("*.taken")):
            self.assertTrue(t.is_alive())
            time.sleep(0.005)
        window.kill()
        window.wait()
        t.join(20)
        self.assertEqual(got[0]["error"]["code"], "window_cut")
        self.assertEqual(tool(two, "show")["error"]["code"], "window_closed")
        self.assertEqual(tool(two, "status")["data"]["phase"], "closed")
        self.assertEqual(list((self.folder / "port/calls").iterdir()), [])
        # Another one starts with nothing, and the same assistants go on with it.
        window = self.start(app=WINDOW)
        self.assertEqual(window.stdout.readline().strip(), b"open")
        self.assertEqual(tool(two, "show")["data"], [])
        self.assertTrue(tool(one, "add", item="a")["ok"])

    def test_an_assistant_that_is_cut(self):
        window = self.start(app=WINDOW, env={"HUNG": "1"})
        self.assertEqual(window.stdout.readline().strip(), b"open")
        p = self.start("ai", "add", "item=a", app=WINDOW)
        end = time.monotonic() + 60
        while not list((self.folder / "port/calls").glob("*.call")):
            self.assertTrue(p.poll() is None and time.monotonic() < end)
            time.sleep(0.005)
        p.kill()
        p.wait()
        (self.folder / "go").touch()
        # Nobody would know that it was done, so it is not.
        self.assertEqual(self.ai("show", app=WINDOW)["data"], [])
        self.assertEqual(list((self.folder / "port/calls").iterdir()), [])


if __name__ == "__main__":
    unittest.main()
