"""What each assistant can use, by the name that it gives."""

import unittest

from asobu_ia_port import Caller, Follow, Port, Saved
from asobu_ia_port._follow import follow
from asobu_ia_port._mcp import Session
from common import Case

LIMITS = {"boss": "all", "reader": "read", "helper": ["add", "requests"], "stranger": "nothing", "lost": None, "odd": "add"}


class Access(Case):
    def app(self, access=lambda who: LIMITS.get(who.by, "read"), **more) -> Port:
        port = Port("x", "1", Saved(self.folder / "x.json", list[str]), access=access, yes_after=0, **more)

        @port.read("list")
        def items(app):
            """All."""
            return app

        @port.change
        def add(app, text: str):
            """Adds."""
            app.append(text)

        @port.ask
        def clear(app):
            """Clears."""
            app.clear()

        port.person_only("print", "In the menu.")
        return port

    def code(self, port: Port, name: str | None, action: str, **args) -> str:
        return port.call(action, args, name=name).get("error", {}).get("code", "ok")

    def test_each_one(self):
        port = self.app()
        for name, good in (
            ("boss", {"list", "add", "help", "status", "requests", "changes", "wait"}),
            ("reader", {"list", "help", "status", "requests", "changes", "wait"}),
            ("helper", {"add", "help", "status", "requests", "wait"}),
            ("stranger", set()),
            ("somebody", {"list", "help", "status", "requests", "changes", "wait"}),
            (None, {"list", "help", "status", "requests", "changes", "wait"}),
        ):
            for action in ("list", "add", "clear", "undo", "help", "status", "requests", "changes", "wait"):
                args = {"text": "a"} if action == "add" else {"seconds": 1} if action == "wait" else {}
                want = "ok" if action in good else "not_allowed"
                if name == "boss" and action in ("clear", "undo"):
                    want = {"clear": "window_closed", "undo": "ok"}[action]
                self.assertEqual(self.code(port, name, action, **args), want, (name, action))
        # Not even for the boss.
        self.assertEqual(self.code(port, "boss", "print"), "person_only")
        self.assertEqual(self.code(port, "stranger", "nothing_like_it"), "unknown_action")

    def test_limits_that_change_while_it_follows(self):
        now, out = ["all"], []
        port = self.app(access=lambda who: now[0], follow=Follow(check=0.02))

        def write(v):
            out.append(v)
            now[0] = "nothing"
            port._state.save(["private"], ["private"])

        self.assertTrue(follow(port, Caller("eve", "cli"), {"seconds": 1}, write))
        self.assertEqual([v["event"] for v in out], ["start", "error", "end"])
        self.assertNotIn("private", str(out[1:]))

    def test_an_app_that_changes_nothing(self):
        port = Port("x", "1", Saved(self.folder / "x.json", list[str]), undo=0)
        port.read("list", help="All.")(lambda app: app)
        self.assertTrue(port.call("status")["data"]["can_now"]["change"])

    def test_it_says_nothing_about_the_arguments(self):
        port = self.app()
        self.assertEqual(self.code(port, "reader", "add", other=1), "not_allowed")
        self.assertEqual(port.call("list", name="boss")["data"], [])

    def test_it_only_takes_away(self):
        port = self.app(access=lambda who: "all", read_only=True)
        self.assertEqual(self.code(port, "boss", "add", text="a"), "read_only_connection")
        port = self.app(access=lambda who: ["clear", "print"])
        with port.desk() as desk:
            self.assertEqual(self.code(port, "x", "clear"), "needs_person")
            self.assertEqual(self.code(port, "x", "print"), "person_only")
            # It is not for the person.
            with desk.change("add") as app:
                app.append("mine")
            desk.undo()

    def test_what_status_says(self):
        port = self.app()
        for name, can in (("boss", True), ("helper", True), ("reader", False)):
            status = port.call("status", name=name)["data"]
            self.assertEqual(status["can_now"], {"read": True, "change": can})
        self.assertEqual(status["cannot_change_because"], {"code": "not_allowed", "message": "This app only lets you read."})

    def test_a_mistake_in_it_lets_nothing_through(self):
        port = self.app()
        for name in ("lost", "odd"):
            for action in ("list", "add", "status"):
                self.assertEqual(self.code(port, name, action, text="a"), "invalid_setup")
        self.assertEqual(self.code(self.app(access=lambda who: 1 / 0), "x", "list"), "action_failed")

    def test_who_it_is_told(self):
        seen = []
        port = self.app(access=lambda who: seen.append(who) or "all")
        port.call("list", name="a\u202e\nb", read_only=True)
        port.call("list")
        meta = '"_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientCapabilities": {}, "io.modelcontextprotocol/clientInfo": {"name": "chat"}}'
        call = '{"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "list", %s}}' % meta
        Session(port).handle(call)
        self.assertEqual(seen, [Caller("ab", "call", True), Caller("(no name)", "call"), Caller("chat", "mcp")])

    def test_following(self):
        port = self.app()
        for name, first in (("stranger", "not_allowed"), ("lost", "invalid_setup")):
            out = []
            self.assertFalse(follow(port, Caller(name, "cli"), {}, out.append))
            self.assertEqual([v["error"]["code"] for v in out], [first])
        out = []
        self.assertTrue(follow(port, Caller("helper", "cli"), {"seconds": 1}, out.append))
        self.assertEqual([v["event"] for v in out], ["start", "end"])

    def test_the_name_does_not_open_more_in_the_chat(self):
        from test_chat import YES, Chat

        port = self.app(yes_in_chat=True)
        v = Chat(port)("clear")
        self.assertEqual(v["structuredContent"]["error"]["code"], "not_allowed")
        v = Chat(port).back({"requestState": "x"}, YES, "clear")
        self.assertEqual(v["structuredContent"]["error"]["code"], "not_allowed")


if __name__ == "__main__":
    unittest.main()
