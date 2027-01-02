"""Declaring actions, keeping data, the console, and an app that keeps its data in its own way."""

import datetime
import enum
import io
import json
import os
import re
import sqlite3
import sys
import threading
import time
import unittest
from dataclasses import dataclass, field
from pathlib import Path
from typing import Annotated, Any, Literal, NamedTuple, Optional
from unittest import mock

from asobu_ia_port import Arg, Call, Fail, Port, Saved, State, data_folder, visible
from asobu_ia_port import _diff
from asobu_ia_port import _json as js
from common import Case


class Color(enum.Enum):
    RED = "red"
    BLUE = "blue"


@dataclass
class Item:
    title: str
    due: datetime.date | None = None
    tags: set[str] = field(default_factory=set)


@dataclass
class All:
    items: list[Item] = field(default_factory=list)
    by_id: dict[int, Item] = field(default_factory=dict)
    color: Color = Color.RED
    size: tuple[int, float] = (1, 2.0)
    mode: Literal["a", 1] = "a"
    more: Any = None
    where: Path = Path("x")


class Declaring(Case):
    def new(self, first: Any = dict, **more) -> Port:
        return Port("x", "1", Saved(self.folder / "x.json", first), **more)

    def wrong(self, f) -> str:
        with self.assertRaises(Fail) as e:
            f()
        self.assertEqual(e.exception.code, "invalid_setup")
        return e.exception.message

    def test_types(self):
        port = self.new()

        @port.change
        def do(
            app,
            a: str,
            b: int,
            c: "float" = 1.5,
            d: bool = False,
            e: list[str] = [],
            f: Color = Color.RED,
            g: Optional[int] = None,
            h: Annotated[str | None, Arg("Help.", max=3)] = None,
            *,
            i: Annotated[Literal["x", "y"], Arg(name="kind")] = "x",
        ):
            """Does it.

            In two lines."""
            app["got"] = [a, b, c, d, e, f.value, g, h, i]

        s = port.call("help")["data"]["actions"][0]
        self.assertEqual(s["help"], "Does it. In two lines.")
        self.assertEqual(s["arguments"]["required"], ["a", "b"])
        p = s["arguments"]["properties"]
        self.assertEqual(p["f"], {"type": "string", "enum": ["red", "blue"]})
        self.assertEqual(p["h"], {"type": "string", "maxLength": 3, "description": "Help."})
        self.assertEqual(p["kind"], {"type": "string", "enum": ["x", "y"]})
        self.assertEqual((p["c"]["type"], p["d"]["type"], p["g"]["type"]), ("number", "boolean", "integer"))
        self.assertTrue(port.call("do", {"a": "é", "b": 2, "f": "blue", "kind": "y", "g": None})["ok"])
        self.assertEqual(json.loads((self.folder / "x.json").read_bytes())["got"][4:6], [[], "blue"])
        for bad in ({"b": True}, {"b": 1.0}, {"b": "1"}, {"c": True}, {"d": 1}, {"e": "x"}, {"h": "long"}, {"f": "RED"}):
            v = port.call("do", {"a": "", "b": 1} | bad)
            self.assertEqual(v["error"]["code"], "invalid_argument", bad)

    def test_mistakes(self):
        port = self.new()

        def no_help(app): ...

        def no_data():
            """x"""

        def no_type(app, a):
            """x"""

        def bad_type(app, a: dict):
            """x"""

        def unknown(app, a: "Nothing"):  # noqa: F821
            """x"""

        def taken(app, revision: str):
            """x"""

        def many(app, *a: str):
            """x"""

        def none_fit(app, a: Annotated[int, Arg(min=2, max=1)]):
            """x"""

        async def later(app):
            """x"""

        for f in (no_help, no_data, no_type, bad_type, unknown, taken, many, none_fit, later):
            self.wrong(lambda: port.change(f))

        @port.read
        def ok(app):
            """x"""

        self.wrong(lambda: port.read(ok))
        self.wrong(lambda: port.read("help")(ok))
        self.wrong(lambda: port.read("with space")(ok))
        self.wrong(lambda: self.new(secrets="token"))
        self.wrong(lambda: Port("x", "1", State(dict, print)))
        self.wrong(lambda: self.new(lambda: {"a": object()}))

    def test_a_mistake_of_the_app_is_an_answer(self):
        def broken(_):
            raise ValueError("secret")

        for more in ({"can_change": broken}, {"check": broken}):
            port = self.new(**more)

            @port.change
            def do(app):
                """x"""
                app["a"] = 1

            v = port.call("do")
            self.assertEqual(v["error"]["code"], "action_failed")
            self.assertNotIn("secret", json.dumps(v))
            self.assertFalse((self.folder / "x.json").exists())

    def test_reading_changes_nothing(self):
        port = self.new()

        @port.read
        def look(app):
            """x"""
            app["a"] = 1

        first = port.call("look")
        self.assertEqual(first, port.call("look"))
        self.assertFalse((self.folder / "x.json").exists())

    def test_what_cannot_be_kept(self):
        port = self.new()
        bad = [float("nan"), "\ud800", object(), {1: 2, "1": 3}]

        @port.change
        def put(app, n: int):
            """x"""
            app["a"] = bad[n]

        @port.change
        def give(app):
            """x"""
            app["a"] = 1
            return {"a": object()}

        for n in range(len(bad)):
            self.assertEqual(port.call("put", {"n": n})["error"]["code"], "cannot_save")
        self.assertFalse(port.call("give")["ok"])
        self.assertFalse((self.folder / "x.json").exists())


class Keeping(Case):
    def test_there_and_back(self):
        day = datetime.date(2030, 1, 2)
        all = All([Item("a", day, {"y", "x"})], {3: Item("b")}, Color.BLUE, (1, 2.5), 1, {"n": [None, 1.0]}, Path("a/b"))
        plain = js.to_json(all)
        self.assertEqual(js.from_json(All, js.loads(js.dumps(plain))), all)
        self.assertEqual(plain["items"][0], {"title": "a", "due": "2030-01-02", "tags": ["x", "y"]})

    def test_what_does_not_fit(self):
        for bad in (
            [], {"items": {}}, {"items": [{}]}, {"items": [{"title": 1}]}, {"by_id": {"01": {"title": "a"}}},
            {"color": "green"}, {"size": [1]}, {"size": [True, 1]}, {"mode": True}, {"other": 1},
            {"items": [{"title": "a", "due": "soon"}]},
        ):  # fmt: skip
            with self.assertRaises(js.Misfit, msg=bad):
                js.from_json(All, bad)

    def test_json(self):
        for bad in ("NaN", "[Infinity]", "1e999", '"\\ud800"', "[" * 100_000, "", "{'a': 1}", b"\xff", "9" * 5000):
            with self.assertRaises(ValueError, msg=bad[:20]):
                js.loads(bad)
        self.assertFalse(js.same(1, True))
        self.assertFalse(js.same([1], [1.0]))
        self.assertTrue(js.same({"a": 1, "b": 2}, {"b": 2, "a": 1}))

    def test_a_new_version_of_the_app(self):
        file = self.folder / "x.json"
        file.write_text('{"items": [], "old": 1}')
        with self.assertRaises(Fail) as e:
            Saved(file, All).load()
        self.assertIn("`old`", e.exception.message)
        saved = Saved(file, All, upgrade=lambda v: {k: x for k, x in v.items() if k != "old"})
        self.assertEqual(saved.load(), All())

    def test_letters(self):
        self.assertEqual(visible("a\u202eb\nc\x1b[2J"), "a\\u{202e}b\\u{a}c\\u{1b}[2J")
        self.ai("add", "text=ñ你 é")
        self.assertIn("ñ你 é", (self.folder / "notes.json").read_text("utf-8"))
        v = self.ai("add", "--json", "-", input="\ufeff{\"text\": \"é\"}".encode())
        self.assertTrue(v["ok"])
        self.assertEqual(self.ai("add", "--json", "-", input=b'{"text": "\xe9"}')["error"]["code"], "invalid_argument")


@dataclass
class Typed:
    items: list[Item] = field(default_factory=list)
    plain: list = field(default_factory=list)


class Pair(NamedTuple):
    a: int
    b: Item


class Traps(Case):
    """What is easy to get wrong in an app or in its data."""

    def test_the_same_object_each_time(self):
        first = {"notes": ["a", "b"]}
        port = Port("x", "1", Saved(self.folder / "x.json", lambda: first))

        @port.change
        def keep(app, call: Call, n: int):
            """x"""
            del app["notes"][n:]
            call.need_yes("Remove")

        with port.desk():
            for _ in range(2):
                self.assertEqual(port.call("keep", {"n": 0})["error"]["code"], "needs_person")
        self.assertEqual(first, {"notes": ["a", "b"]})

    def test_asking_from_a_thread_or_late(self):
        port, kept, seen = self.port(), [], []

        def ask(call):
            try:
                call.need_yes("Really?")
            except Fail as e:
                seen.append(e.code)

        @port.change
        def later(app, call: Call):
            """x"""
            kept.append(call)

        @port.change
        def beside(app, call: Call):
            """x"""
            t = threading.Thread(target=ask, args=(call,))
            t.start()
            t.join()

        with port.desk() as desk:
            self.assertTrue(port.call("later")["ok"])
            ask(kept[0])
            self.assertEqual(port.call("beside")["error"]["code"], "invalid_setup")
            self.assertEqual((seen, desk.requests()), (["invalid_setup"] * 2, []))

    def test_types_that_would_be_lost(self):
        port = Port("x", "1", Saved(self.folder / "x.json", Typed))

        @port.change
        def put(app, where: str):
            """x"""
            getattr(app, where).append(Item("a"))

        self.assertTrue(port.call("put", {"where": "items"})["ok"])
        v = port.call("put", {"where": "plain"})["error"]
        self.assertEqual(v["code"], "cannot_save")
        self.assertIn("`plain.0`", v["message"])
        for first in (lambda: [Item("a")], lambda: {1: "a"}, lambda: {"a": {1}}):
            with self.assertRaises(Fail):
                Saved(self.folder / "y.json", first)
        self.assertEqual(Saved(self.folder / "y.json", list[Item]).load(), [])
        self.assertEqual(js.from_json(list[Pair], js.to_json([Pair(1, Item("x"))])), [Pair(1, Item("x"))])

        class Other(list[int]):
            def __init__(self, a, b): ...

        with self.assertRaises(js.Misfit):
            js.from_json(Other, [])

    def test_a_list_of_objects_in_a_database(self):
        kept = [Item("a")]

        def save(items):
            kept[:] = [Item(i.title) for i in items]

        for kind, code in ((None, "cannot_save"), (list[Item], None)):
            port = Port("x", "1", State(lambda: kept, save, kind=kind), folder=self.folder / "port")

            @port.change
            def add(app):
                """x"""
                app.append(Item("b"))

            self.assertEqual(port.call("add").get("error", {}).get("code"), code)
        self.assertEqual(kept, [Item("a"), Item("b")])

    def test_an_upgrade_runs_once(self):
        file = self.folder / "x.json"
        file.write_text('{"items": [], "color": 1}')

        def convert(old):
            del old["color"]
            return old

        port = Port("x", "1", Saved(file, Typed, upgrade=convert))

        @port.change
        def add(app):
            """x"""
            app.items.append(Item("b"))

        self.assertTrue(port.call("add")["ok"])
        self.assertTrue(port.call("add")["ok"])
        file.write_text('{"nothing": 1}')
        v = port.call("add")["error"]
        self.assertEqual(v["code"], "bad_file")
        self.assertIn("KeyError", v["message"])

    def test_a_file_that_was_read_only(self):
        self.ai("add", "text=a")
        file = self.folder / "notes.json"
        file.chmod(0o444)
        first = self.code("add", "text=b")
        self.assertIn(first, ("io_error", None))
        file.chmod(0o644)
        self.assertEqual(self.code("add", "text=c"), None)
        self.assertEqual([f.name for f in self.folder.glob("*.tmp")], [])

    def test_a_terminal_with_few_letters(self):
        keys, raw = Keyboard(), io.BytesIO()
        out = io.TextIOWrapper(raw, encoding="cp1252", write_through=True)
        with self.port().desk() as desk:
            self.ai("add", "text=\U0001f642")
            self.code("clear")
            keys.type("quit\n")
            desk.console(show=lambda app: app.notes, input=keys, output=out)
        self.assertIn(b"\\U0001f642", raw.getvalue())

    def test_mistakes_say_what(self):
        port = Port("x", "1", Saved(self.folder / "x.json", dict))

        class App:
            def add(self, app, text: str):
                """x"""

        for f, more, said in (
            (App.add, {}, "method"),
            (lambda app, tags: None, {"help": "x"}, "good name"),
        ):
            with self.assertRaises(Fail) as e:
                port.change(None, **more)(f)
            self.assertIn(said if f is App.add else "", e.exception.message)
        port.change(App().add)

        def odd(app, tags: [str]):
            """x"""

        def go(app, id: int):
            """x"""

        for do, said in (
            (lambda: port.change(odd), "`tags`"),
            (lambda: port.ask(request=lambda app, idd: "x")(go), "`idd`"),
        ):
            with self.assertRaises(Fail) as e:
                do()
            self.assertIn(said, e.exception.message)

    @unittest.skipUnless(hasattr(os, "fork"), "there is no fork here")
    def test_a_fork_does_not_keep_the_window(self):
        desk = self.port().desk()
        pid = os.fork()
        if pid == 0:
            time.sleep(5)
            os._exit(0)
        desk.close()
        self.port().desk().close()
        os.kill(pid, 9)
        os.waitpid(pid, 0)


class Waiting(Case):
    """How an assistant waits for the person."""

    def setUp(self):
        super().setUp()
        self.app = self.port()

    def one(self, action, name="one", **args):
        return self.app.call(action, args, name=name)

    def wait(self, name="one", seconds=1, **args):
        start = time.monotonic()
        v = self.one("wait", name, seconds=seconds, **args)["data"]
        return v, time.monotonic() - start

    def ask(self) -> str:
        """Asks for something, and gives the mark that the answer says to wait from."""
        e = self.one("clear")["error"]
        self.assertEqual(e["code"], "needs_person")
        return re.search('`since` "([0-9a-f]+)"', e["message"])[1]

    def test_what_it_asked_is_no_news(self):
        with self.app.desk() as desk:
            self.one("add", text="a")
            before = self.wait()[0]["mark"]
            now = self.ask()
            for since in (before, now):
                v, took = self.wait(since=since)
                self.assertEqual((v["changed"], v["mark"]), (False, since))
                self.assertGreater(took, 0.9)
            # For another one, it is.
            self.assertTrue(self.wait("two", since=before)[0]["changed"])
            # Nor is what it did before asking, from the mark it was given.
            desk.reject(desk.requests()[0].id)
            self.one("add", text="b")
            now = self.ask()
            self.assertFalse(self.wait(since=now)[0]["changed"])
            threading.Timer(0.3, lambda: self.yes(desk, "clear")).start()
            v, took = self.wait(seconds=20, since=now)
            self.assertLess(took, 10)
            self.assertEqual([a["answer"] for a in v["answered"]], ["rejected", "accepted"])

    def test_nothing_is_missed_in_between(self):
        desk = self.app.desk()
        self.one("add", text="a")
        now = self.ask()
        self.one("add", "two", text="b")
        v, took = self.wait(seconds=20, since=now)
        self.assertTrue(v["changed"] and took < 10)
        # Answered before it started to wait, with a yes or a no.
        for yes in (False, True):
            self.one("add", text="c")
            now = self.ask()
            (desk.accept if yes else desk.reject)(desk.requests()[-1].id)
            v, took = self.wait(seconds=20, since=now)
            self.assertTrue(v["changed"] and took < 10)
        # The window it asked in is gone, and there is another one.
        self.one("add", text="d")
        now = self.ask()
        desk.close()
        with self.app.desk():
            v, took = self.wait(seconds=20, since=now)
            self.assertTrue(v["changed"] and took < 10)

    def test_a_broken_status_does_not_hide_the_question(self):
        self.app._status = lambda data: 1 / 0
        with self.app.desk() as desk:
            self.one("add", text="a")
            e = self.one("clear")["error"]
            self.assertEqual(e["code"], "needs_person")
            self.assertIn("`seconds` 50, twice", e["message"])
            self.assertEqual(len(desk.requests()), 1)


class PuttingBack(unittest.TestCase):
    def test_in_sentences(self):
        a, b, c = {"t": "a"}, {"t": "b"}, {"t": "c"}
        for old, new, said in (
            ([a, b], [], ['Comes back to `x`: {"t": "a"}', 'Comes back to `x`: {"t": "b"}']),
            ([a], [a, b, b], ['Goes away from `x`: {"t": "b"}'] * 2),
            ([a, b], [a, c], ['Number 2 of `x` goes back to {"t": "b"}. It is now {"t": "c"}']),
            ([a, b], [b, c, a], ['`x` goes back to [{"t": "a"}, {"t": "b"}]. It is now [{"t": "b"}, {"t": "c"}, {"t": "a"}]']),
            ("ñ", 1, ['`x` goes back to "ñ". It is now 1']),
            (_diff.NOTHING, None, ["`x` goes away. It is now null"]),
            (True, _diff.NOTHING, ["`x` comes back: true"]),
        ):
            self.assertEqual(_diff.back(_diff.Field(["x"], old, new)), said)
        self.assertEqual(_diff.back(_diff.Field([], 1, 2)), ["all the data goes back to 1. It is now 2"])

    def test_a_name_cannot_pass_for_the_sentence(self):
        for path, shown in (
            (["notes", "año-1"], "`notes.año-1`"),
            (["x` goes away. It is now 1"], '"x` goes away. It is now 1"'),
            (["a.b", 'c" d\n'], r'"a.b"."c\" d\n"'),
            ([""], '""'),
        ):
            self.assertEqual(_diff.back(_diff.Field(path, after=2)), [f"{shown} goes away. It is now 2"])


class Folder(Case):
    def test_where_the_data_goes(self):
        names = ("USERPROFILE", "HOME", "XDG_DATA_HOME", "LOCALAPPDATA", "APPDATA")
        with mock.patch.dict(os.environ, {n: str(self.folder / n.lower()) for n in names}):
            found = data_folder("notes").relative_to(self.folder)
        self.assertNotIn("appdata", str(found).lower())
        if sys.platform == "win32":
            self.assertEqual(found, Path("userprofile/.notes"))


class Database(Case):
    def test_an_app_with_its_own(self):
        file = self.folder / "x.db"

        def do(sql, *values):
            db = sqlite3.connect(file)
            try:
                with db:
                    return db.execute(sql, *values).fetchall()
            finally:
                db.close()

        do("create table notes (text)")

        def save(notes):
            db = sqlite3.connect(file)
            with db:
                db.execute("delete from notes")
                db.executemany("insert into notes values (?)", [(n,) for n in notes])
            db.close()

        state = State(lambda: [t for (t,) in do("select text from notes")], save)
        port = Port("x", "1", state, folder=self.folder / "port")

        @port.change
        def add(app: list, text: str):
            """x"""
            app.append(text)

        self.assertTrue(port.call("add", {"text": "a"})["ok"])
        self.assertTrue(port.call("add", {"text": "b"})["ok"])
        self.assertEqual(do("select text from notes"), [("a",), ("b",)])
        with port.desk() as desk:
            self.assertEqual(desk.undo(), [])
            self.assertEqual(desk.read(), ["a"])
        do("drop table notes")
        self.assertEqual(port.call("add", {"text": "a"})["error"]["code"], "action_failed")


class Desk(Case):
    def test_the_person_changes_and_undoes(self):
        with self.port().desk() as desk:
            self.assertTrue(desk.changed())
            self.assertFalse(desk.changed())
            with desk.change("add") as app:
                app.notes.append("mine")
            self.assertTrue(desk.changed())
            with self.assertRaises(ZeroDivisionError), desk.change("add") as app:
                app.notes.append("never")
                1 / 0
            self.assertEqual(desk.read().notes, ["mine"])
            # An assistant does not undo what the person did.
            self.assertEqual(self.code("undo"), "nothing_to_undo")
            self.ai("add", "text=its")
            self.assertEqual([c.by for c in desk.changes()], ["person", "(no name)"])
            desk.undo()
            desk.undo()
            self.assertEqual(desk.read().notes, [])
            h = desk.history()
            self.assertEqual([x.error for x in h], [None, "action_failed", "nothing_to_undo", None, None, None])


class Keyboard(io.TextIOBase):
    def __init__(self):
        self.lines, self.more = [], threading.Condition()

    def type(self, line):
        with self.more:
            self.lines.append(line)
            self.more.notify()

    def readline(self, *_):
        with self.more:
            while not self.lines:
                self.more.wait()
            return self.lines.pop(0)


class Screen(io.StringIO):
    def wait(self, text, times=1):
        end = time.monotonic() + 20
        while self.getvalue().count(text) < times:
            if time.monotonic() > end:
                raise AssertionError(f"never: {text}\n{self.getvalue()}")
            time.sleep(0.01)


class Console(Case):
    def test_a_person_at_it(self):
        self.setup = {"time_to_read": 0.1}
        port, keys, out = self.port(), Keyboard(), Screen()

        def add(desk, text):
            with desk.change("add") as app:
                app.notes.append(text)

        def person():
            with port.desk() as desk:
                desk.console(show=lambda app: app.notes, commands={"add": add}, input=keys, output=out)

        t = threading.Thread(target=person)
        t.start()
        try:
            out.wait("> ")
            keys.type("add one\n")
            out.wait("  one\n> ")
            bad = "x\n[9] accepted\x1b[2J"
            self.assertEqual(self.ai("--name", bad, "clear", f"reason={bad}")["error"]["code"], "needs_person")
            out.wait("[1] WAITING FOR YOU: clear")
            out.wait("Your answer: yes | no\n> ")
            self.assertNotIn("\x1b", out.getvalue())
            self.assertNotIn("\n[9]", out.getvalue())
            time.sleep(0.5)
            keys.type("yes\n")
            out.wait("[1] accepted: clear")
            self.assertTrue(self.ai("clear", f"reason={bad}")["ok"])
            keys.type("undo\n")
            out.wait("Undone: clear, by")
            self.code("send")
            out.wait("WAITING FOR YOU: send")
            self.code("private")
            out.wait("WAITING FOR YOU: private")
            keys.type("yes\n")
            out.wait("has just changed")
            keys.type("yes\n")
            out.wait("Say which one")
            keys.type("never 2\n")
            out.wait("never asked again: send")
            self.assertEqual(self.code("send"), "rejected_by_person")
            keys.type("allow 4\n")
            keys.type("nonsense\n")
            out.wait("There is no such command")
            self.assertEqual(self.code("send"), "needs_person")
        finally:
            keys.type("quit\n")
            t.join(20)
        self.assertFalse(t.is_alive())

    def test_a_program_is_not_the_person(self):
        p = self.start()
        out, errors = p.communicate(b"yes\n", 30)
        self.assertEqual((out, p.returncode), (b"", 1))
        self.assertIn(b"`ai` or `mcp`", errors)
        self.assertNotIn(b"Traceback", errors)


if __name__ == "__main__":
    unittest.main()
