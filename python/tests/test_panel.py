"""The page of an app inside the chat. The test is the program of the chat, and also the page."""

import json
import os
import re
import subprocess
import sys
import threading
import time
import unittest
from pathlib import Path
from typing import Annotated, Any, Literal
from unittest import mock

from common import QUIET, Case

from asobu_ia_port import Arg, Fail, Memory, Part, Port, Saved
from asobu_ia_port import _panel
from asobu_ia_port._mcp import Session
from asobu_ia_port._panel import LAST_BY_PAGE, after_head

HERE = Path(__file__).parents[1] / "src/asobu_ia_port"
ROOT = Path(__file__).parents[2]
PAGE = "<!doctype html><html><head><title>x</title></head><script>own()</script></html>"
SECRET = "invented-secret"
URI = "ui://notes/list.html"


class Chat:
    """A conversation in this process."""

    def __init__(self, port: Port, read_only: bool = False):
        self.session = Session(port, read_only)

    def send(self, method: str, **params: Any) -> dict:
        meta = "io.modelcontextprotocol/"
        params["_meta"] = {
            meta + "protocolVersion": "2026-07-28",
            meta + "clientCapabilities": {"elicitation": {}},
            meta + "clientInfo": {"name": "chat", "version": "1"},
        }
        return json.loads(self.session.handle(json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})))

    def call(self, name: str, **args: Any) -> dict:
        v = self.send("tools/call", name=name, arguments=args)
        return v["result"]["structuredContent"] if "result" in v else v

    def setup(self, uri: str = URI) -> dict:
        """What the page gets."""
        html = self.send("resources/read", uri=uri)["result"]["contents"][0]["text"]
        return json.loads(re.search(r"^.*?(\{\"name\": ?.*\})", html, re.M)[1].split("\n")[0].rstrip(";"))


def code(v: dict) -> str:
    return v.get("error", {}).get("code", "ok")


class WithPanel(Case):
    def port(self, *, page: str = PAGE, can: tuple[str, ...] = ("add", "clear", "undo")) -> Port:
        port = super().port()
        port.panel("list", html=page, can=can)
        return port

    def notes(self) -> list[str]:
        return self.port()._state.load().notes


class ThePage(WithPanel):
    def test_without_a_panel_nothing_is_different(self):
        chat = Chat(Case.port(self))
        self.assertEqual(chat.send("server/discover")["result"]["capabilities"], {"tools": {}})
        tools = json.dumps(chat.send("tools/list"))
        self.assertNotIn('"ui"', tools)
        self.assertNotIn("panel_", tools)
        self.assertEqual(chat.send("resources/list")["error"]["code"], -32601)
        self.assertEqual(chat.call("panel_add")["error"]["code"], -32602)
        self.assertNotIn("panel", json.dumps(chat.call("help")))

    def test_it_is_announced_and_handed_over(self):
        port = self.port()
        port.name = "My </script> app"
        chat = Chat(port)
        chat.call("set_token", token=SECRET)
        able = chat.send("server/discover")["result"]["capabilities"]
        self.assertEqual(able["extensions"], {"io.modelcontextprotocol/ui": {}})
        tools = {t["name"]: t for t in chat.send("tools/list")["result"]["tools"]}
        uri = tools["list"]["_meta"]["ui"]["resourceUri"]
        self.assertEqual(uri, "ui://my---script--app/list.html")
        for name, t in tools.items():
            # What the assistant has is not for the page, and the other way round.
            who = "app" if name.startswith("panel_") else "model"
            self.assertEqual(t["_meta"]["ui"]["visibility"], [who], name)
        twins = {n: t["annotations"]["readOnlyHint"] for n, t in tools.items() if n.startswith("panel_")}
        changes = {"panel_add": False, "panel_clear": False, "panel_undo": False}
        self.assertEqual(twins, changes | {"panel_list": True, "panel_asked": True})
        self.assertEqual(chat.send("resources/list")["result"]["resources"][0]["uri"], uri)
        page = chat.send("resources/read", uri=uri)["result"]["contents"][0]
        self.assertEqual(page["mimeType"], "text/html;profile=mcp-app")
        html = page["text"]
        self.assertLess(html.index("window.iaPort"), html.index("own()"))
        # The name of the app did not close the script, and nothing of the data is in the page.
        self.assertEqual(html.count("</script>"), 2)
        for no in (SECRET, "http://", "https://"):
            self.assertNotIn(no, html)
        self.assertEqual(chat.send("resources/read", uri="ui://other")["error"]["code"], -32602)

    def test_the_script_goes_first(self):
        for html, before in (
            ("<!doctype html><html><HEAD lang=en><title>", "<!doctype html><html><HEAD lang=en>"),
            ("<!doctype html>\n<header>á</header>", "<!doctype html>"),
            ('<html lang="es"><body>', '<html lang="es">'),
            ("<p>á</p>", ""),
            ("", ""),
        ):
            self.assertEqual(html[: after_head(html)], before)

    def test_it_uses_only_what_was_named(self):
        chat = Chat(self.port())
        for name in ("keep", "print", "status", "help", "wait", "set_token", ""):
            self.assertEqual(chat.call("panel_" + name)["error"]["code"], -32602, name)

    @unittest.skipUnless((ROOT / "src/panel.js").is_file(), "only in the repository")
    def test_the_files_are_those_of_every_language(self):
        for name in ("panel.js", "pieces.html"):
            one, other = ((d / name).read_bytes().replace(b"\r\n", b"\n") for d in (HERE, ROOT / "src"))
            self.assertEqual(one, other, f"Copy src/{name} again.")


class Clicks(WithPanel):
    def test_a_repeated_one_is_done_once(self):
        chat = Chat(self.port())
        first = chat.call("panel_add", text="a", click_id="one")
        self.assertEqual(code(first), "ok")
        # The answer got lost, and the person pressed again.
        self.assertEqual(chat.call("panel_add", text="a", click_id="one"), first)
        self.assertEqual(self.notes(), ["a"])
        # The same number with something else is a mistake of the page. It neither does nor tells what the first did.
        for args in ({"text": "b", "click_id": "one"}, {"text": "b", "click_id": 1}, {"text": "b", "click_id": "x" * 65}):
            v = chat.call("panel_add", **args)
            self.assertEqual(code(v), "invalid_argument")
            self.assertNotIn("data", v)
        self.assertEqual(code(chat.call("panel_undo", text="a", click_id="one")), "invalid_argument")
        self.assertEqual(self.notes(), ["a"])
        # `true` is not 1, and two clicks are two.
        chat.call("panel_add", text="b", times=1, click_id="two")
        self.assertEqual(code(chat.call("panel_add", text="b", times=True, click_id="two")), "invalid_argument")
        self.assertEqual(self.notes(), ["a", "b"])
        # After starting again nobody remembers the clicks: the revision is what stops it.
        again = Chat(self.port())
        old = again.call("panel_add", text="b", click_id="two", revision=first["revision"])
        self.assertEqual(code(old), "revision_changed")
        with self.port().desk() as desk:
            self.assertEqual({(h.via, h.by) for h in desk.history()}, {("panel", "chat")})

    def test_only_some_are_remembered(self):
        chat = Chat(self.port())
        for n in range(60):
            chat.call("panel_undo", id="nothing", click_id=str(n))
        self.assertEqual(len(chat.session.clicks), 50)

    def test_one_is_not_a_yes(self):
        self.setup = {"yes_in_chat": True}
        port = self.port()
        chat = Chat(port)
        chat.call("panel_add", text="a")
        # Without a window, the assistant could be asked in the chat; a page is not.
        self.assertEqual(code(chat.call("panel_clear")), "window_closed")
        # Neither with the answer to a question that the assistant got.
        state = chat.send("tools/call", name="clear", arguments={})["result"]["requestState"]
        yes = {"permission": {"action": "accept", "content": {"answer": True}}}
        v = chat.send("tools/call", name="panel_clear", arguments={}, requestState=state, inputResponses=yes)
        self.assertEqual(code(v["result"]["structuredContent"]), "window_closed")
        self.assertEqual(self.notes(), ["a"])
        with self.port().desk() as desk:
            # Pressing again asks nothing more, and is no yes either.
            for n in "12":
                self.assertEqual(code(chat.call("panel_clear", click_id=n)), "needs_person")
            waits = chat.call("panel_asked")["data"]["requests"]
            self.assertEqual([(r["action"], r["answer"]) for r in waits], [("clear", "pending")])
            self.assertEqual(set(waits[0]), {"id", "action", "answer"})
            self.yes(desk, "clear")
            self.assertEqual(chat.call("panel_asked")["data"]["requests"][0]["answer"], "accepted")
            # The call that was refused is not done by repeating that click, but by a new one.
            self.assertEqual(code(chat.call("panel_clear", click_id="2")), "needs_person")
            self.assertEqual(self.notes(), ["a"])
            self.assertEqual(code(chat.call("panel_clear", click_id="3")), "ok")
        self.assertEqual(self.notes(), [])

    def test_a_connection_that_only_reads(self):
        for setup, flag in (({}, True), ({"read_only": True}, False)):
            self.setup = setup
            chat = Chat(self.port(), flag)
            tools = json.dumps(chat.send("tools/list"))
            self.assertIn("panel_list", tools)
            self.assertNotIn("panel_add", tools)
            self.assertNotIn("panel_asked", tools)
            self.assertEqual(code(chat.call("panel_list")), "ok")
            # Also if the page asks for it anyway.
            self.assertEqual(code(chat.call("panel_add", text="a")), "read_only_connection")
            self.assertIs(chat.setup()["readOnly"], True)
        self.assertEqual(self.notes(), [])

    def test_no_more_than_its_conversation(self):
        """A limit for `mcp` counts for the page of that conversation too, and one for `panel` besides."""
        for limited, other in (("mcp", "not_allowed"), ("panel", "ok")):
            self.setup = {"access": lambda who, via=limited: "read" if who.via == via else "all"}
            chat = Chat(self.port())
            self.assertEqual(code(chat.call("panel_add", text="a")), "not_allowed", limited)
            self.assertEqual(code(chat.call("panel_undo")), "not_allowed", limited)
            self.assertEqual(code(chat.call("panel_list")), "ok", limited)
            self.assertEqual(code(chat.call("add", text="a")), other, limited)


class WhatTheAssistantIsTold(WithPanel):
    """The name is the same for both: without this, an assistant takes a click for somebody else's change."""

    def test_it(self):
        chat = Chat(self.port())
        rules = " ".join(chat.call("help")["data"]["rules"])
        self.assertIn("not proof", rules)
        mark = chat.call("wait", seconds=1)["data"]["mark"]
        chat.call("add", text="a")
        self.assertNotIn("message", chat.call("changes")["data"])
        self.assertNotIn("message", chat.call("wait", since=mark)["data"])

        chat.call("panel_add", text="b", click_id="one")
        v = chat.call("changes")["data"]
        self.assertEqual([c.get("via") for c in v["changes"]], [None, "panel"])
        self.assertIn("not proof", v["message"])
        told = chat.call("wait", since=mark)["data"]["message"]
        self.assertTrue(told.startswith(LAST_BY_PAGE) and told.endswith("See `changes`."), told)
        # A change of the assistant that fails is not the last one; one that is done is.
        chat.call("add", text="c", revision="old")
        self.assertIn("message", chat.call("wait", since=mark)["data"])
        chat.call("add", text="c")
        self.assertNotIn("message", chat.call("wait", since=mark)["data"])

    def test_notes_of_an_older_version(self):
        chat = Chat(self.port())
        chat.call("add", text="a")
        file = self.folder / "port/undo.json"
        file.write_text(re.sub(r',\s*"via":\s*"mcp"', "", file.read_text()))
        self.assertNotIn('"via"', file.read_text())
        self.assertEqual(code(chat.call("undo")), "ok")


class WhileItWaits(Case):
    """With a process, as a chat's program has it."""

    def setUp(self) -> None:
        super().setUp()
        self.setup = {"panel": True}
        self.p = self.start("mcp")
        self.send(0, "initialize", protocolVersion="2025-11-25")
        self.assertEqual(self.next()["id"], 0)

    def send(self, id: int, method: str, **params: Any) -> None:
        self.raw(json.dumps({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))

    def raw(self, line: str) -> None:
        self.p.stdin.write(line.encode() + b"\n")
        self.p.stdin.flush()

    def call(self, id: int, name: str, **args: Any) -> None:
        self.send(id, "tools/call", name=name, arguments=args)

    def next(self) -> dict:
        return json.loads(self.p.stdout.readline())

    def test_a_click_is_answered(self):
        start = time.monotonic()
        self.call(1, "wait", seconds=50)
        self.call(2, "panel_list")
        self.assertEqual(self.next()["id"], 2)
        # What the assistant asks for keeps its order, and comes after `wait`.
        self.call(3, "list")
        self.raw("{broken")
        self.call(4, "panel_add", text="x", click_id="a")
        self.assertEqual(self.next()["id"], 4)
        # The change is what the assistant was waiting for.
        v = self.next()
        self.assertEqual(v["id"], 1)
        v = v["result"]["structuredContent"]["data"]
        self.assertIs(v["changed"], True)
        self.assertTrue(v["message"].startswith(LAST_BY_PAGE))
        v = self.next()
        self.assertEqual((v["id"], v["result"]["structuredContent"]["data"]), (3, {"notes": ["x"]}))
        self.assertEqual(self.next()["error"]["code"], -32700)
        self.assertLess(time.monotonic() - start, 40)

    def test_many_messages_lose_nothing(self):
        def write() -> None:
            self.call(1, "wait", seconds=1)
            for id in range(2, 200):
                self.call(id, "list")

        # In another thread: with both pipes full, each side would wait for the other.
        writer = threading.Thread(target=write)
        writer.start()
        self.assertEqual([self.next()["id"] for _ in range(1, 200)], list(range(1, 200)))
        writer.join()

    def test_a_client_that_only_stops_reading(self):
        """The other thread is still waiting for what it writes."""
        self.p.stdout.close()
        self.call(1, "list")
        self.assertEqual(self.p.wait(20), 1)
        errors = self.p.stderr.read()
        # Windows says it in another way. What matters is that it did not end badly.
        self.assertNotIn(b"Fatal", errors)
        self.assertNotIn(b"Traceback", errors)
        self.p.stdout = None
        self.assertEqual(os.listdir(self.folder / "port/connections"), [])

    def test_the_end_of_the_input_ends_it(self):
        self.call(1, "wait", seconds=50)
        self.call(2, "panel_list")
        self.assertEqual(self.next()["id"], 2)
        self.p.stdin.close()
        self.p.wait(20)
        self.p.stdin = None


class WithMemory(Case):
    def test_it(self):
        """The data is in the window, in this same program."""

        def make() -> Port:
            port = Port("counter", "1", Memory(lambda: {"n": 0}), folder=self.folder / "port")

            @port.read
            def show(data):
                """Shows it."""
                return data

            @port.change
            def up(data, by: Annotated[int, Arg(min=1, max=5)]):
                """Adds to it."""
                data["n"] += by

            port.panel("show", [Part.figure("{n}", "So far"), Part.slider("up", "by", value="n")])
            return port

        port = make()
        with port.desk() as desk:
            port.check_panels()
            chat = Chat(port)
            self.assertEqual(code(chat.call("panel_up", by=2, click_id="a")), "ok")
            self.assertEqual(chat.call("panel_show")["data"], {"n": 2})
            self.assertEqual(desk.history()[-1].via, "panel")
            self.assertIs(chat.setup("ui://counter/show.html")["chat"], False)
        # And without the window there is nothing to show.
        self.assertEqual(code(Chat(make()).call("panel_show")), "window_closed")


class Made(Case):
    """Of parts."""

    def make(self, parts: list[Part] | None = None, **more: Any) -> Port:
        port = super().port()

        @port.read
        def show(app, period: Literal["week", "month"] = "week"):
            """Shows."""
            return self.data

        @port.change
        def mark(app, number: int, done: bool):
            """Marks."""

        @port.change
        def edit(
            app,
            number: int,
            effort: Annotated[int | None, Arg(min=0, max=10)] = None,
            name: Annotated[str | None, Arg(min=1, max=40)] = None,
        ):
            """Edits."""

        @port.change
        def move(app, number: int, stage: Literal["todo", "done"]):
            """Moves."""

        @port.change
        def new(app, name: str):
            """Adds."""

        if parts is not None:
            port.panel("show", parts, **more)
        return port

    def test_what_every_language_gives(self):
        """`conformance/panel.json`."""
        file = ROOT / "conformance/panel.json"
        if not file.is_file():
            self.skipTest("only in the repository")
        case = json.loads(file.read_text(encoding="utf-8"))
        port = self.make(
            [
                Part.heading("{title}"),
                Part.text("{note.text}", dim=True),
                Part.choice("show", "period", label="Period", options={"week": "A week", "month": "A month"}),
                Part.row(
                    Part.figure("{sold}", "Sold"),
                    Part.bar("done", label="{done} of {total}", max="total", low=(2, "Few")),
                ),
                Part.chart("days", "day", "sold", label="Each day", bars=True),
                Part.section(
                    "Tasks",
                    Part.list(
                        "tasks",
                        Part.check("mark", "done", label="{name}"),
                        Part.slider("edit", "effort", label="Effort"),
                        Part.field("edit", "name", label="Name", value="name"),
                        Part.button("mark", "Done", fixed={"done": True}),
                    ),
                ),
                Part.table("tasks", {"Name": Part.text("{name}")}),
                Part.board("tasks", "stage", Part.text("{name}"), moves="move"),
                # The app of the tests has its own `add`.
                Part.field("new", "name", label="New"),
                Part.button("undo", "Undo"),
            ]
        )
        want = json.loads(json.dumps(case["parts"]).replace('"do": "add"', '"do": "new"'))
        self.assertEqual(Chat(port).setup("ui://notes/show.html")["parts"], want)
        for one in case["data"]:
            self.data = one["data"]
            if one["missing"] is None:
                port.check_panels()
                continue
            with self.assertRaises(Fail) as e:
                port.check_panels()
            self.assertEqual(e.exception.code, "invalid_setup")
            self.assertIn(f"`{one['missing']}`", e.exception.message)

    def test_mistakes_are_found_at_the_start(self):
        for part, about in (
            (Part.text("{a"), "braces"),
            (Part.text("{a..b}"), "braces"),
            (Part.list("a b{", Part.text("")), "not a name"),
            (Part.button("nothing", "x"), "no such action"),
            (Part.button("list", "x"), "has to change something"),
            (Part.button("print", "x"), "has to change something"),
            (Part.button("wait", "x"), "has to change something"),
            # A page has no secrets.
            (Part.button("set_token", "x"), "secret"),
            (Part.field("set_token", "token"), "secret"),
            (Part.button("set_token", "x", fixed={"token": "a"}), "secret"),
            (Part.button("mark", "x", fixed={"other": 1}), "no argument `other`"),
            (Part.button("mark", "x", fixed={"done": 1}), "true or false"),
            (Part.check("mark", "number"), "not an argument for"),
            (Part.slider("mark", "number"), "`min` and a `max`"),
            (Part.choice("new", "name"), "no options"),
            (Part.choice("move", "stage", options=["later"]), "no option"),
            (Part.board("tasks", "stage"), "names of its columns"),
            (Part.table("tasks", {}), "needs a column"),
            (Part.row("text"), "not a `Part`"),  # type: ignore[arg-type]
        ):
            with self.subTest(about), self.assertRaises(Fail) as e:
                self.make([part])
            self.assertEqual(e.exception.code, "invalid_setup")
            self.assertIn(about, e.exception.message)

    def test_its_words(self):
        port = self.make([Part.text("x")], words={"send": "Enviar"}, border=False)
        setup = Chat(port).setup("ui://notes/show.html")
        self.assertEqual((setup["words"]["send"], setup["words"]["refresh"]), ("Enviar", "Refresh"))
        with self.assertRaises(Fail) as e:
            self.make([Part.text("x")], words={"sned": "Enviar"})
        self.assertIn("`sned`", e.exception.message)


class Examples(Case):
    """`examples/`, as a person starts them, with a folder of theirs that is not the real one."""

    def test_their_panels_have_their_data(self):
        home = dict.fromkeys(("USERPROFILE", "HOME", "XDG_DATA_HOME"), str(self.folder))
        for name, parts in (("panel", 2), ("cards", 4)):
            code = f"import {name}; {name}.port.check_panels(); print(len({name}.port._panels[0].parts))"
            path = {"PYTHONPATH": f"{HERE.parents[0]}{os.pathsep}{HERE.parents[1] / 'examples'}"}
            env = os.environ | home | path
            p = subprocess.run([sys.executable, "-c", code], env=env, capture_output=True, text=True, **QUIET)
            self.assertEqual((p.stdout.strip(), p.returncode), (str(parts), 0), p.stderr)


class Mistakes(Case):
    def test_they_are_found_at_the_start(self):
        for action, more, about in (
            ("nothing", {"html": ""}, "`nothing`"),
            ("add", {"html": ""}, "`read`"),
            ("status", {"html": ""}, "`status`"),
            ("list", {"html": "", "can": ["print"]}, "`print`"),
            ("list", {"html": "", "can": ["wait"]}, "`wait`"),
            ("list", {"html": "", "can": "add"}, "takes"),
            ("list", {}, "takes"),
            ("list", {"html": "", "parts": []}, "takes"),
            ("list", {"html": "", "words": {"send": "x"}}, "`words`"),
            ("list", {"parts": [Part.text("x")], "can": ["add"]}, "`can`"),
        ):
            with self.subTest(about), self.assertRaises(Fail) as e:
                self.port().panel(action, **more)
            self.assertEqual(e.exception.code, "invalid_setup")
            self.assertIn(about, e.exception.message)
        port = self.port()
        port.panel("list", html="")
        with self.assertRaisesRegex(Fail, "two panels"):
            port.panel("list", html="")
        # An action that comes later.
        with self.assertRaisesRegex(Fail, "`panel_list`"):
            port.read("panel_list", help="x")(lambda app: None)
        self.assertNotIn("panel_list", port._actions)


class OtherWords(Case):
    def test_what_a_page_gets(self):
        """As in Rust: the words of the app in what an included action gives, and the usual ones around it."""
        words = {"changes": "log", "undo": "revert", "action": "deed", "undone": "reverted", "data": "info", "ok": "fine"}
        words |= {"nothing_to_undo": "nothing_left", "answer": "reply"}
        self.setup = {"words": words}
        port = self.port()
        port.panel("list", html=PAGE, can=["add", "clear", "log", "revert"])
        with port.desk():
            chat = Chat(port)
            self.assertEqual(code(chat.call("panel_add", text="a", click_id="1")), "ok")
            log = chat.call("panel_log")
            self.assertEqual((log["ok"], [c["deed"] for c in log["data"]["log"]]), (True, ["add"]))
            self.assertEqual(log["data"], chat.call("log")["info"])
            back = chat.call("panel_revert", click_id="2")
            self.assertIn("reverted", back["data"])
            self.assertEqual(chat.call("panel_revert", click_id="2"), back)
            self.assertEqual(code(chat.call("panel_revert", click_id="3")), "nothing_to_undo")
            # The library's own page reads this one.
            chat.call("panel_add", text="b", click_id="4")
            self.assertEqual(chat.call("panel_clear", click_id="5")["error"]["code"], "needs_person")
            self.assertEqual(chat.call("panel_asked")["data"]["requests"][0]["answer"], "pending")


class WithoutItsFiles(Case):
    """As in a program that was packed without them."""

    def test_it_says_so_at_the_start(self):
        _panel._file.cache_clear()
        self.addCleanup(_panel._file.cache_clear)
        with mock.patch.object(_panel.resources, "files", return_value=self.folder):
            for page in ({"parts": [Part.text("x")]}, {"html": "<p>x</p>"}):
                port = Port("notes", "1", Saved(self.folder / "n.json", dict), folder=self.folder / "port")
                port.read("list", help="x")(lambda data: data)
                with self.assertRaisesRegex(Fail, "--collect-data asobu_ia_port"):
                    port.panel("list", **page)


if __name__ == "__main__":
    unittest.main()
