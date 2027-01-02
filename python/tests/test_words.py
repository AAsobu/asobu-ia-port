"""Other words for what the port and the console say."""

import io
import json
import re
import unittest
from pathlib import Path

from common import Case
from test_panel import Chat, code

from asobu_ia_port import Fail, Part
from asobu_ia_port._console import OWN, WORDS
from asobu_ia_port._words import KNOWN

RUST = Path(__file__).parents[2] / "src/words.rs"
THEIRS = ("data", "quiet", "guide", "arguments", "classes", "can_now")


def quoted(text: str) -> set[str]:
    return set(re.findall("`([^`]*)`", text))


class OfThePort(Case):
    def keys(self, v) -> None:
        """No key is left in the old words, except inside what is the app's or a list of values."""
        if isinstance(v, list):
            for x in v:
                self.keys(x)
        if isinstance(v, dict):
            for k, x in v.items():
                self.assertNotIn(k, KNOWN)
                # `data` is what the included action says or, one step further in, the app's.
                inside = "x_phase" in v or k != "x_data"
                if not (inside and k.removeprefix("x_") in THEIRS):
                    self.keys(x)

    @unittest.skipUnless(RUST.is_file(), "only in the repository")
    def test_they_are_those_of_every_language(self):
        known = re.search(r"const KNOWN: &\[&str\] = &\[(.*?)\];", RUST.read_text(encoding="utf-8"), re.S)[1]
        self.assertEqual(list(KNOWN), re.findall('"(.*?)"', known))

    def test_every_one_can_be_another(self):
        self.setup = {"words": {w: f"x_{w}" for w in KNOWN}, "panel": True}
        seen = []
        with self.port().desk():
            for line in (
                ["add", "text=a", "x_reason=because"], ["clear"], ["x_requests"], ["x_changes"], ["x_status"],
                ["x_wait", "x_seconds=1"], ["x_undo"], ["x_undo"], ["x_help"], [], ["x_none"], ["add"],
                ["add", "text=a", "x_revision=old"],
            ):  # fmt: skip
                p = self.start("ai", *line)
                seen.append(json.loads(p.communicate(b"", 60)[0]))
            p = self.start("ai", "x_follow", "x_seconds=1")
            seen += [json.loads(one) for one in p.communicate(b"", 60)[0].splitlines()]
        for v in seen:
            self.keys(v)
        text = json.dumps(seen)
        for c in ("needs_person", "nothing_to_undo", "missing_argument", "unknown_action", "revision_changed"):
            self.assertIn(f'"x_code": "x_{c}"', text)
        self.assertIn('"x_data": {"notes": 1}', text)
        self.assertLessEqual({"x_wait", "ai x_follow", "x_error.x_code"}, quoted(text))
        self.assertFalse(quoted(text) & set(KNOWN))

        # The old name is nobody's. MCP keeps its own keys.
        chat = Chat(self.port())
        self.assertEqual(chat.call("status")["error"]["code"], -32602)
        hello = json.dumps(chat.send("server/discover"))
        self.assertLessEqual({"x_status", "x_help", "x_needs_person"}, quoted(hello))
        tools = chat.send("tools/list")["result"]["tools"]
        self.assertFalse(quoted(hello + json.dumps(tools)) & set(KNOWN))
        for t in tools:
            self.assertFalse(set(t["inputSchema"]["properties"]) & set(KNOWN), t["name"])
        v = chat.send("tools/call", name="x_status", arguments={})["result"]
        self.assertEqual((v["isError"], v["structuredContent"]["x_ok"]), (False, True))
        # A revision goes and comes back.
        seen = chat.call("list")["x_revision"]
        self.assertIs(chat.call("add", text="b", x_revision=seen)["x_ok"], True)
        v = chat.call("add", text="c", x_revision=seen)
        self.assertEqual(v["x_error"]["x_code"], "x_revision_changed")

    def test_the_page_gets_the_usual_ones(self):
        """`panel.js` is the same for every app."""
        self.setup = {"words": {"ok": "fine", "revision": "seen", "requests": "asked", "code": "why", "action": "deed"}}
        port = self.port()
        port.panel("list", [Part.field("add", "text"), Part.button("clear", "x")])
        chat = Chat(port)
        self.assertEqual(chat.setup()["revision"], "seen")
        old = chat.call("panel_list")["revision"]
        self.assertIs(chat.call("panel_add", text="a", seen=old)["ok"], True)
        self.assertEqual(code(chat.call("panel_add", text="a", seen=old)), "revision_changed")
        with self.port().desk():
            chat.call("panel_clear")
            self.assertEqual(chat.call("panel_asked")["data"]["requests"][0]["action"], "clear")

    def test_they_give_no_other_permission(self):
        self.setup = {"words": {"status": "how", "undo": "list_back"}, "access": lambda who: ["list"]}
        port = self.port()
        for name, want in (("how", "ok"), ("list", "ok"), ("list_back", "not_allowed"), ("add", "not_allowed")):
            self.assertEqual(code(port.call(name)), want, name)

    def test_mistakes(self):
        for words, about in (
            ({"nothing": "x"}, "`nothing` is not a word"),
            ({"undo": "two words"}, "not a good word"),
            ({"undo": ""}, "not a good word"),
            ({"undo": "-x"}, "not a good word"),
            ({"undo": "status"}, "two things"),
            ({"undo": "x", "status": "x"}, "two things"),
            # With what the app has.
            ({"undo": "add"}, "`add`"),
            ({"revision": "text"}, "`text`"),
        ):
            with self.subTest(about), self.assertRaises(Fail) as e:
                self.setup = {"words": words}
                self.port()
            self.assertEqual(e.exception.code, "invalid_setup")
            self.assertIn(about, e.exception.message)
        # With what a panel uses.
        for words in ({"undo": "panel_add"}, {"revision": "click_id"}):
            self.setup = {"words": words, "panel": True}
            with self.assertRaises(Fail):
                self.port()
        # Two that swap are good, and so is a name that is free now.
        self.setup = {"words": {"undo": "changes", "changes": "undo", "status": "how"}}
        port = self.port()
        port.read("status", help="Mine.")(lambda app: {"code": "busy"})
        port.call("add", {"text": "a"})
        self.assertEqual(port.call("status")["data"], {"code": "busy"})
        self.assertEqual(len(port.call("undo")["data"]["undo"]), 1)
        self.assertEqual(code(port.call("changes")), "ok")


class OfTheConsole(Case):
    def talk(self, typed: str, words: dict, ask: bool = True) -> str:
        out = io.StringIO()
        with self.port().desk() as desk:
            self.port().call("add", {"text": "a"})
            if ask:
                self.port().call("clear", {"reason": "old"}, name="chat")
            desk.console(words=words, input=io.StringIO(typed), output=out)
        return out.getvalue()

    def test_every_one_can_be_another(self):
        words = {w: f"x_{w}" for w in WORDS}
        out = self.talk("x_yes 1\nx_never 1\nx_allow 2\nx_undo\nx_undo\nyes\nx_no 9\nx_allow 1\nx_quit\n", words)
        for w in (
            "yes", "number", "look", "pending", "accepted", "asked_by", "reason", "not_asked", "undone", "by",
            "answer_with", "not_done", "nothing_to_undo", "unknown_command", "which_one", "no_such_block",
        ):  # fmt: skip
            self.assertIn(f"x_{w}", out)
        usual = [t for w, t in WORDS.items() if w not in OWN and len(t) > 9]
        self.assertFalse([t for t in usual if t in out])

    def test_a_no_cannot_be_read_as_a_yes(self):
        for words in (
            {"yes": "no"}, {"no": "yes"}, {"yes": "no", "no": "yes"}, {"yes": "No", "no": "nope"}, {"yes": "si", "no": "si"},
            {"yes": "si", "no": "SI"}, {"no": "quit", "quit": "no"}, {"yes": "add"}, {"yes": "two words"}, {"yes": ""},
            {"yse": "si"},
        ):  # fmt: skip
            with self.subTest(words), self.assertRaises(Fail) as e, self.port().desk() as desk:
                desk.console(words=words, commands={"add": print}, input=io.StringIO(), output=io.StringIO())
            self.assertEqual(e.exception.code, "invalid_setup")
        # The usual ones are not commands any more.
        out = self.talk("yes 1\nquit\n", {"yes": "si", "quit": "salir"})
        self.assertEqual(out.count("There is no such command."), 2)
        self.assertEqual(self.port()._valid(), [])


if __name__ == "__main__":
    unittest.main()
