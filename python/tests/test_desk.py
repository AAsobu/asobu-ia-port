"""What the person has: a no to only one topic, who is connected, and what was called."""

import contextlib
import io
import json
import os
import threading
import time
import unittest
from typing import Any

from common import Case, Talk

from asobu_ia_port import Call, Fail, Memory, Port, Show
from asobu_ia_port._requests import Request


def code(v: dict) -> str:
    return v.get("error", {}).get("code", "ok")


class GoesOn(Case):
    """An action that asks, and does something else meanwhile."""

    def port(self, **more) -> Port:
        port = super().port()

        @port.change
        def tidy(app, call: Call, caught: bool = False):
            """Does a part, and asks for the rest."""
            if caught:
                with contextlib.suppress(Fail):
                    call.need_yes("Everything")
            app.notes.append(call.reason)
            answer = call.request("Remove the rest")
            if answer == "accepted":
                app.notes.clear()
            return {"rest": answer}

        @port.read
        def look(app, call: Call):
            """Only reads."""
            self.assertEqual(call.reason, "")
            call.request("Really?")

        return port

    def tidy(self, **args) -> Any:
        v = self.port().call("tidy", {"reason": "be\u200bcause"} | args)
        return v["data"]["rest"] if v["ok"] else code(v)

    def notes(self) -> list[str]:
        return self.port().call("list")["data"]["notes"]

    def test_each_answer(self):
        self.assertEqual(self.tidy(), "window_closed")
        with self.port().desk() as desk:
            self.assertEqual((self.tidy(), self.notes()), ("pending", ["because"]))
            self.yes(desk, "tidy")
            self.assertEqual((self.tidy(), self.notes()), ("accepted", []))
            # It was good for once.
            self.assertEqual((self.tidy(), self.tidy()), ("pending", "pending"))
            desk.reject(desk.requests()[0].id)
            self.assertEqual((self.tidy(), self.notes()), ("rejected", ["because"] * 3))
            desk.block("tidy")
            self.assertEqual(self.tidy(), "rejected")

    def test_it_does_not_hide_another_no(self):
        with self.port().desk():
            self.assertEqual((self.tidy(caught=True), self.notes()), ("needs_person", []))

    def test_not_when_it_only_reads(self):
        self.assertEqual(code(self.port().call("look")), "invalid_setup")


class Topics(Case):
    def port(self, **more) -> Port:
        port = super().port()

        def about(app, name: str, size: int = 0) -> Show:
            topic = {"none": None, "number": 5}.get(name, name)
            return Show(f"Use {name} {size}", topic=topic)  # type: ignore[arg-type]

        @port.ask(request=about)
        def use(app, name: str, size: int = 0):
            """Uses it."""
            app.notes.append(f"{name} {size}")

        @port.change
        def sometimes(app, call: Call, name: str):
            """Asks by itself."""
            call.need_yes(f"Sometimes {name}", topic=name)

        return port

    def use(self, name: str, size: int = 0, action: str = "use") -> str:
        args = {"name": name} | ({"size": size} if size else {})
        return code(self.port().call(action, args))

    def test_only_one_is_blocked(self):
        with self.port().desk() as desk:
            self.assertEqual(self.use("night"), "needs_person")
            self.assertEqual(self.use("day"), "needs_person")
            self.yes(desk, "use")  # night
            r = desk.requests()[0]
            self.assertEqual((r.topic, r.answer), ("night", "accepted"))
            desk.block(r.action, r.topic)
            desk.block(r.action, r.topic)
            self.assertEqual((desk.blocked(), desk.blocked_topics()), ([], [("use", "night")]))
            # The yes that was not used is gone, and nothing with that topic asks again. What is not it goes on.
            for size in (0, 1, 2):
                self.assertEqual(self.use("night", size), "rejected_by_person")
            self.assertEqual(self.use("day"), "needs_person")
            self.assertEqual(self.use("night", action="sometimes"), "needs_person")
            with self.assertRaisesRegex(Fail, "blocked"):
                desk.accept(r.id)
            # Without a topic, the person is asked as always: it is not a yes.
            self.assertEqual(self.use("none"), "needs_person")
            # One that is not a text does nothing at all.
            self.assertEqual(self.use("number"), "invalid_setup")
            self.assertEqual(self.port()._state.load().notes, [])

            # To take one back opens no other, and gives no yes.
            desk.block("use", "day")
            desk.block("use")
            self.assertEqual(self.use("other"), "rejected_by_person")
            desk.unblock("use", "night")
            self.assertEqual(self.use("night"), "rejected_by_person")
            desk.unblock("use")
            self.assertEqual(self.use("night"), "needs_person")
            self.assertEqual(self.use("day", 7), "rejected_by_person")
            with self.assertRaisesRegex(Fail, "no_such_block"):
                desk.unblock("use", "night")
            self.assertEqual(desk.blocked_topics(), [("use", "day")])

    def test_one_that_hides_letters(self):
        with self.port().desk() as desk:
            self.assertEqual(self.use("a\u202eb"), "needs_person")
            r = desk.requests()[0]
            self.assertEqual(r.topic, "a\\u{202e}b")
            desk.block(r.action, r.topic)
            self.assertEqual(self.use("a\u202eb", 1), "rejected_by_person")
            desk.unblock("use", "a\u202eb")
            self.assertEqual(desk.blocked_topics(), [])

    def test_an_undo_is_about_what_it_undoes(self):
        with self.port().desk() as desk:
            self.port().call("keep", {"n": 0})
            for action in ("add", "add"):
                self.port().call(action, {"text": "a"})
            self.assertEqual(code(self.port().call("clear")), "needs_person")
            self.yes(desk, "clear")
            self.assertEqual(code(self.port().call("clear")), "ok")
            self.assertEqual(code(self.port().call("undo")), "needs_person")
            r = next(r for r in desk.requests() if r.action == "undo")
            self.assertEqual(r.topic, "clear")
            desk.block("undo", "clear")
            self.assertEqual(code(self.port().call("undo")), "rejected_by_person")

    def test_a_list_from_before(self):
        """Of a version without them."""
        r = Request("i", "x", "s", None, {}, "", "b", "pending", 1.0, "mcp", "m")
        old = {k: v for k, v in r._to_json().items() if k != "topic"}
        self.assertIsNone(Request._from_json(old).topic)

    def test_what_version_0_1_can_read(self):
        """It knows these keys and no other, and it can be open at the same time."""
        with self.port().desk():
            self.port().call("add", {"text": "a"})
            self.port().call("clear")
            requests, undo = (json.loads((self.folder / f"port/{n}.json").read_text()) for n in ("requests", "undo"))
        of_requests = "id action summary details args reason by answer asked_at _via _mark _answered_at _also _says _blocked_by"
        self.assertEqual(set(requests[0]), set(of_requests.split()))
        self.assertEqual(set(undo[0]), set("id at by person action fields asked".split()))

    def test_in_the_console(self):
        out = io.StringIO()
        with self.port().desk() as desk:
            desk.block("use", "night\n> yes")
            desk.console(input=io.StringIO("\nallow 1\n\nquit\n"), output=out)
            self.assertEqual(desk.blocked_topics(), [])
        text = out.getvalue()
        self.assertEqual(text.count("[1] never asked again: use (night\\u{a}> yes)"), 2)


class Connections(Case):
    def names(self, desk) -> list[tuple[str, bool]]:
        return [(c.name, c.read_only) for c in desk.connections()]

    def until(self, desk, want: list) -> None:
        end = time.monotonic() + 20
        while sorted(self.names(desk)) != sorted(want) and time.monotonic() < end:
            time.sleep(0.05)
        self.assertEqual(sorted(self.names(desk)), sorted(want))

    def hello(self, talk: Talk, name: str) -> None:
        info = {"protocolVersion": "2025-11-25", "clientInfo": {"name": name, "version": "1"}}
        talk.say(json.dumps({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": info}))

    def test_they_come_and_go(self):
        with self.port().desk() as desk:
            self.assertEqual(desk.connections(), [])
            desk.changed()
            one, two = Talk(self), Talk(self, "--read-only")
            self.hello(one, "chat\u202e\n" + "x" * 90)
            self.hello(two, "")
            # Clean and short. Nobody checked them.
            self.until(desk, [("chat" + "x" * 36, False), ("", True)])
            self.assertTrue(desk.changed())
            one.p.stdin.close()
            one.p.wait(20)
            self.until(desk, [("", True)])
            # Cut.
            two.p.kill()
            two.p.wait(20)
            self.until(desk, [])
        self.assertEqual(os.listdir(self.folder / "port/connections"), [])

    def test_only_what_is_ours_is_removed(self):
        folder = self.folder / "port/connections"
        with self.port().desk() as desk:
            folder.mkdir()
            old, id = time.time() - 100, "a" * 32
            ours = (f"{id}.json", f"{id}.lock", f"{'b' * 32}.lock", f"{'c' * 32}.json.tmp")
            theirs = ("notes.json", f"{id}.txt", f"{'d' * 31}.json", f"{'E' * 32}.json")
            for name in (*ours, *theirs):
                (folder / name).write_text("{}")
                os.utime(folder / name, (old, old))
            (folder / f"{'f' * 32}.lock").write_text("")
            self.assertEqual(desk.connections(), [])
            self.assertEqual(sorted(os.listdir(folder)), sorted([*theirs, f"{'f' * 32}.lock"]))

    def test_one_that_was_written_by_another(self):
        with self.port().desk() as desk:
            files = desk._port._files
            there = files.connect(False)
            self.addCleanup(there.close)
            for bad in ('{"name": 1, "read_only": false, "since": 1}', "[]", "{", '{"name": "a"}'):
                there._path.write_text(bad)
                self.assertEqual(desk.connections(), [], bad)
            there._path.write_text('{"name": "\\u202ea", "read_only": false, "since": 1, "more": 1}')
            self.assertEqual(self.names(desk), [("\\u{202e}a", False)])

    def test_in_the_console(self):
        out = io.StringIO()
        with self.port().desk() as desk:
            there = desk._port._files.connect(False)
            there.named('a" > yes')
            desk.console(input=io.StringIO("\nquit\n"), output=out)
            there.close()
        self.assertEqual(out.getvalue().count('Connected: "a\\" > yes"\n'), 1)


class WhatWasCalled(Case):
    def test_it(self):
        self.setup = {"activity": 3}
        secret = "invented-secret"
        with self.port().desk() as desk:
            port = self.port()
            port.call("set_token", {"token": secret}, name="one")
            for _ in range(4):
                port.call("list", name="one")
            port.call(secret, name="one")
            port.call("add", {"text": secret * 9}, name="two")
            got = [(a.by, a.via, a.action, a.error, a.times) for a in desk.activity()]
            want = [("list", None, 4), ("(unknown)", "unknown_action", 1)]
            self.assertEqual(got[:2], [("one", "call", *w) for w in want])
            self.assertEqual(got[2], ("two", "call", "add", "invalid_argument", 1))
            self.assertNotIn(secret, self.written())

    def test_none(self):
        self.setup = {"activity": 0}
        with self.port().desk() as desk:
            self.port().call("list")
            self.assertEqual(desk.activity(), [])
        self.assertFalse((self.folder / "port/activity.json").exists())

    def test_a_list_that_cannot_be_read_stops_nothing(self):
        self.port().call("list")
        file = self.folder / "port/activity.json"
        for bad in ("{", "[1]", '[{"at": 1}]'):
            file.write_text(bad)
            self.assertEqual(code(self.port().call("list")), "ok")
            self.assertEqual(len(self.port()._files.activity()), 1)

    def test_with_memory(self):
        """Also what did not get to the window: it is another program that refused it."""

        def one(**more) -> Port:
            port = Port("counter", "1", Memory(dict), folder=self.folder / "port", **more)
            port.read("show", help="x")(lambda data: data)
            port.change("grow", help="x")(lambda data: data.update(a=1))
            return port

        window = one(window_answers=0.3)
        one().call("show", name="early")
        with window.desk() as desk:
            desk.changed()
            far = one(window_answers=0.3)
            done = threading.Thread(target=lambda: far.call("show", name="chat"))
            done.start()
            while done.is_alive():
                desk.serve()
                time.sleep(0.01)
            far.call("grow", name="reader", read_only=True)
            far.call("grow", name="late")
            self.assertTrue(desk.changed())
            self.assertEqual(
                [(a.by, a.action, a.error, a.times) for a in desk.activity()],
                [
                    ("early", "show", "window_closed", 1),
                    ("chat", "show", None, 1),
                    ("reader", "grow", "read_only_connection", 1),
                    ("late", "grow", "window_not_answering", 1),
                ],
            )


if __name__ == "__main__":
    unittest.main()
