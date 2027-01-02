"""The settings that an app can leave alone: the history, the limits, what undoing means and the revision."""

import contextlib
import io
import json
import unittest

from common import Case, Talk

from asobu_ia_port import Call, Fail, Port

SECRET = "invented-secret"


def code(v: dict) -> str:
    return v.get("error", {}).get("code", "ok")


class TheHistory(Case):
    def some(self, **setup) -> list:
        self.setup = setup
        with self.port().desk() as desk:
            self.port().call("add", {"text": "a"}, name="one")
            self.port().call("set_token", {"token": SECRET})
            self.port().call("clear")
            return desk.history()

    def test_fields(self):
        self.assertEqual([(h.args, h.values) for h in self.some()], [(None, None)] * 3)

    def test_values(self):
        found = self.some(history="values")
        self.assertEqual(
            [(h.action, h.error, h.args, h.values) for h in found],
            [
                ("add", None, {"text": "a"}, [{"field": "notes", "before": [], "after": ["a"]}]),
                ("set_token", None, {"token": "(hidden)"}, [{"field": "token", "secret": True}]),
                ("clear", "needs_person", {}, []),
            ],
        )
        self.assertNotIn(SECRET, (self.folder / "port/history.jsonl").read_text())

    def test_nothing(self):
        self.assertEqual(self.some(history="nothing"), [])
        self.assertFalse((self.folder / "port/history.jsonl").exists())
        # What can be undone does not depend on it.
        self.assertEqual(len(self.port()._files.undo()), 2)


class TheLimits(Case):
    def test_texts(self):
        self.setup = {"max_text": 30, "max_reason": 5}
        port = self.port()

        @port.change
        def write(app, text: str, more: list[str] = []):
            """Writes it."""
            app.notes.append(text)

        self.assertEqual(code(port.call("write", {"text": "x" * 30, "more": ["y" * 30]})), "ok")
        for bad in ({"text": "x" * 31}, {"text": "x", "more": ["y" * 31]}):
            self.assertEqual(port.call("write", bad)["error"]["code"], "invalid_argument")
        fields = port._find("write").schema()["properties"]
        self.assertEqual((fields["text"]["maxLength"], fields["more"]["items"]["maxLength"]), (30, 30))
        # One that says its own is as it was.
        self.assertEqual(port._find("add").schema()["properties"]["text"]["maxLength"], 20)
        with port.desk() as desk:
            port.call("clear", {"reason": "because it is old"})
            self.assertEqual(desk.requests()[0].reason, "becau")

    def test_messages(self):
        self.setup = {"max_message": 400}
        ping = {"jsonrpc": "2.0", "id": 1, "method": "ping"}
        # With a panel it is another thread that reads.
        for panel in (False, True):
            self.setup = {"max_message": 400, "panel": panel}
            talk = Talk(self)
            self.assertEqual(talk.say(json.dumps(ping | {"params": {"x": "y" * 400}}))["error"]["code"], -32600)
            self.assertNotEqual(talk.say(json.dumps(ping))["error"]["code"], -32600)
        self.assertTrue(self.ai("list", "--json", "-", input=b" " * 300 + b"{}")["ok"])
        p = self.start("ai", "list", "--json", "-")
        out, errors = p.communicate(b" " * 500 + b"{}", 60)
        self.assertIn(b"longer than 400 bytes", out + errors)
        self.assertNotEqual(p.returncode, 0)

    def test_what_cannot_be(self):
        for bad in (
            {"history": "all"}, {"max_text": 0}, {"max_message": 0}, {"max_reason": -1},
            {"revision": False, "revision_needed": True},
        ):  # fmt: skip
            self.setup = bad
            with self.assertRaisesRegex(Fail, "invalid_setup"):
                self.port()


class WhatUndoingMeans(Case):
    def undo(self, means) -> tuple[dict, str]:
        port = self.port()
        port._undo_details = means
        out = port.call("undo")
        found = [r for r in port._valid() if r.action == "undo"]
        return out, found[-1].text if found else ""

    def test_it(self):
        with self.port().desk() as desk:
            self.port().call("add", {"text": "a"})
            self.port().call("clear")
            self.yes(desk, "clear")
            self.assertEqual(code(self.port().call("clear")), "ok")

            def means(now, back):
                out = {"comes back\n- yes": [list(now.notes), list(back.notes)]}
                back.notes.clear()
                return out

            out, text = self.undo(means)
            self.assertEqual(code(out), "needs_person")
            self.assertEqual(text.splitlines()[-1], '- The app adds: {"comes back\\n- yes": [[], ["a"]]}')
            self.assertIn("Comes back to `notes`", text)
            # A yes to one meaning is not a yes to another.
            self.yes(desk, "undo")
            self.assertEqual(code(self.undo(lambda now, back: "other")[0]), "needs_person")
            self.assertEqual(code(self.undo(means)[0]), "ok")
            self.assertEqual(desk.read().notes, ["a"])

    def test_one_that_fails_does_nothing(self):
        with self.port().desk() as desk:
            self.port().call("add", {"text": "a"})
            self.port().call("clear")
            self.yes(desk, "clear")
            self.port().call("clear")
            with contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(code(self.undo(lambda now, back: now.none)[0]), "action_failed")
            self.assertEqual((desk.read().notes, [r.action for r in desk.requests()]), ([], []))


class WithoutRevision(Case):
    def setUp(self):
        super().setUp()
        self.setup = {"revision": False}

    def test_it_is_nowhere(self):
        port = self.port()
        for action in ("list", "status", "add", "undo", "wait", "changes"):
            out = port.call(action, {"text": "a"} if action == "add" else {"seconds": 1} if action == "wait" else {})
            self.assertTrue(out["ok"], out)
            self.assertNotIn("revision", json.dumps(out))
        self.assertNotIn("revision", json.dumps(port.call("help")))
        self.assertEqual(code(port.call("add", {"text": "a", "revision": "x"})), "unknown_argument")

    def test_waiting_still_notices(self):
        port = self.port()
        mark = port.call("wait", {"seconds": 1})["data"]["mark"]
        port.call("set_token", {"token": SECRET})
        self.assertTrue(port.call("wait", {"seconds": 1, "since": mark})["data"]["changed"])

    def test_one_of_the_app(self):
        port = self.port()

        @port.ask(request=lambda app, revision: f"Publish {revision}")
        def publish(app, call: Call, revision: int):
            """Publishes one."""
            app.notes.append(f"{revision} {call.args['revision']}")

        with port.desk() as desk:
            self.assertEqual(code(port.call("publish", {"revision": 7})), "needs_person")
            self.yes(desk, "publish")
            self.assertEqual(code(port.call("publish", {"revision": 8})), "needs_person")
            self.assertEqual(code(port.call("publish", {"revision": 7})), "ok")
            self.assertEqual(desk.read().notes, ["7 7"])

    def test_with_it_there_cannot_be_another(self):
        self.setup = {}
        port: Port = self.port()
        with self.assertRaisesRegex(Fail, "already used"):

            @port.change
            def publish(app, revision: int):
                """Publishes one."""


if __name__ == "__main__":
    unittest.main()
