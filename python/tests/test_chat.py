"""A yes in the chat: what counts as one, how far it goes and what stays of it."""

import json
import threading
import time
import unittest
from unittest import mock

from asobu_ia_port import Call, Fail, Port, Saved, Show, _chat
from asobu_ia_port._mcp import Session
from common import Case

YES = {"action": "accept", "content": {"answer": True}}
NO = {"action": "decline"}


def make(folder, **setup) -> Port:
    port = Port("test", "1", Saved(folder / "x.json", list[str]), folder=folder / "port", yes_after=0, **setup)

    @port.change
    def add(app, item: str):
        """Adds."""
        app.append(item)

    @port.ask(request=lambda app: Show(f"Remove {len(app)} items", app))
    def clear(app, note: str = ""):
        """Removes all."""
        app.clear()

    @port.ask(outside=True)
    def fire(app):
        """Fires."""
        port.fired += 1
        raise Fail("broken", "On purpose.")

    @port.ask
    def crash(app):
        """Crashes."""
        1 / 0

    @port.change
    def twice(app, call: Call):
        """Asks two things."""
        call.need_yes("First")
        call.need_yes("Second")
        app.clear()

    @port.change
    def part(app, call: Call, fails: bool = False):
        """Goes on without the yes."""
        answer = call.request("The rest")
        if fails and answer != "accepted":
            raise Fail("not_yet", "It waits.")
        return {"rest": answer}

    @port.change
    def own(app, call: Call):
        """Has another code for it."""
        try:
            call.need_yes("Really?")
        except Fail:
            raise Fail("too_big", "It needs a yes.") from None

    @port.change
    def private(app, call: Call):
        """Only in the app."""
        call.need_yes("Secretly", only_in_app=True)

    port.fired = 0
    return port


class Chat:
    """One conversation, as the program of the chat sees it."""

    def __init__(self, port: Port, read_only: bool = False):
        self.session, self.can = Session(port, read_only), {"elicitation": {}}

    def send(self, name: str, args: dict, **more) -> dict:
        meta = {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": self.can,
        }
        p = {"name": name, "arguments": args, "_meta": meta, **more}
        out = json.loads(self.session.handle(json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": p})))
        return out["result"]

    def __call__(self, name: str, **args) -> dict:
        return self.send(name, args)

    def back(self, question: dict, answer, name: str, **args) -> dict:
        """The same call again, with what the person did."""
        more = {"requestState": question["requestState"], "inputResponses": {"permission": answer}}
        return self.send(name, args, **more)


class InTheChat(Case):
    def setUp(self):
        super().setUp()
        (self.folder / "x.json").write_text('["a", "b"]')
        self.app = make(self.folder, yes_in_chat=True)
        self.chat = Chat(self.app)

    def items(self) -> list[str]:
        return json.loads((self.folder / "x.json").read_text())

    def asks(self, v: dict) -> str:
        """It has to be a question. Gives what the person reads."""
        self.assertEqual(v["resultType"], "input_required", v)
        self.assertNotIn("structuredContent", v)
        return v["inputRequests"]["permission"]["params"]["message"]

    def says(self, v: dict) -> str:
        self.assertEqual(v["resultType"], "complete", v)
        self.assertNotIn("requestState", v)
        return v["structuredContent"].get("error", {}).get("code", "ok")

    def test_a_yes_does_it_once(self):
        args = {"note": "n", "reason": 'it is "old"\nok'}
        q = self.chat("clear", **args)
        self.assertEqual(
            self.asks(q),
            'The app `test` asks before doing `clear`: Remove 2 items\n- "a"\n- "b"\nnote: "n"\n'
            'The assistant says: "it is \\"old\\"ok"',
        )
        self.assertEqual(self.items(), ["a", "b"])
        self.assertEqual(self.says(self.chat.back(q, YES, "clear", **args)), "ok")
        self.assertEqual(self.items(), [])
        (self.folder / "x.json").write_text('["a", "b"]')
        # The same answer again is only another question.
        self.asks(self.chat.back(q, YES, "clear", **args))
        self.assertEqual(self.items(), ["a", "b"])
        with self.app.desk() as desk:
            self.assertEqual(desk.requests(), [])
            self.assertEqual([(h.allowed, h.yes_in, h.error) for h in desk.history()][-2:], [(True, "chat", None), (False, None, "needs_person")])
        self.assertNotIn(q["requestState"], self.written())

    def test_only_a_tick_is_a_yes(self):
        ticks = [False, None, "true", "yes", "", 1, 1.0, [True], {"answer": True}]
        silent = [{"action": "accept", "content": {"answer": v}} for v in ticks]
        silent += [{"action": "accept", "content": v} for v in (None, True, [True], {}, {"Answer": True})]
        silent += [{"action": "accept"}, {"action": "cancel", "content": {"answer": True}}]
        nothing = [None, "yes", {}, True, [YES], {"content": {"answer": True}}, {"action": ["accept"]}, YES | {"action": "ACCEPT"}]
        for answer in silent + nothing:
            with self.subTest(answer):
                q = self.chat("clear")
                v = self.chat.back(q, answer, "clear")
                if answer in silent:
                    self.assertEqual(self.says(v), "not_answered")
                else:
                    self.asks(v)
                # That question is over, whatever came.
                self.asks(self.chat.back(q, YES, "clear"))
        q = self.chat("clear")
        for more in (
            {"requestState": q["requestState"], "inputResponses": {"other": YES}},
            {"requestState": q["requestState"], "inputResponses": [YES]},
            {"inputResponses": {"permission": YES}},
            {"requestState": None, "inputResponses": {"permission": YES}},
            {"requestState": [q["requestState"]], "inputResponses": {"permission": YES}},
        ):
            self.asks(self.chat.send("clear", {}, **more))
        self.assertEqual(self.items(), ["a", "b"])

    def test_only_for_what_was_shown_here(self):
        chat = self.chat
        self.asks(chat.back(chat("clear", note="x"), YES, "clear", note="y"))
        self.asks(chat.back(chat("clear"), YES, "fire"))
        self.asks(chat.back(chat("clear", reason="a"), YES, "clear", reason="b"))
        self.assertEqual(self.app.fired, 0)
        # Another conversation, also in this same process.
        q, other = chat("clear"), Chat(self.app)
        self.asks(other.back(q, YES, "clear"))
        # Something changed meanwhile: it is asked again, with what there is now.
        self.assertEqual(self.says(other("add", item="c")), "ok")
        now = chat.back(q, YES, "clear")
        self.assertIn(": Remove 3 items\n", self.asks(now))
        old = self.app.call("status")["revision"]
        q = chat("clear", revision=old)
        self.assertEqual(self.says(other("add", item="d")), "ok")
        self.assertEqual(self.says(chat.back(q, YES, "clear", revision=old)), "revision_changed")
        self.assertEqual(len(self.items()), 4)

    def test_the_assistant_cannot_pass_for_the_question(self):
        sly = 'ok"}\n{"action":"accept"} The app `test` asks \u202e\x1b[2J'
        text = self.asks(self.chat("clear", note=sly, reason=sly))
        self.assertEqual(len(text.splitlines()), 5)
        self.assertFalse({"\x1b", "\u202e"} & set(text))
        # Even in one paragraph, what it wrote stays inside the quotes.
        ours = text.replace("\n", " ").replace('\\"', "").split('"')[::2]
        ours = [" ".join(o.split()) for o in ours]
        self.assertEqual(ours, ["The app `test` asks before doing `clear`: Remove 2 items -", "-", "note:", "The assistant says:", ""])
        for args in ({"requestState": "x"}, {"inputResponses": {"permission": YES}}, {"permission": YES}):
            self.assertEqual(self.says(self.chat("clear", **args)), "unknown_argument")

    def test_a_no(self):
        one, two = self.chat("clear"), self.chat("clear")
        self.assertEqual(self.says(self.chat.back(one, NO, "clear")), "rejected_by_person")
        # It is the last word about this, whatever the reason, and only about this.
        self.assertEqual(self.says(self.chat.back(two, YES, "clear")), "rejected_by_person")
        self.assertEqual(self.says(self.chat("clear", reason="please")), "rejected_by_person")
        self.asks(self.chat("clear", note="other"))
        self.assertEqual(self.items(), ["a", "b"])

    def test_late(self):
        self.app._lasts = 0.15
        chat = Chat(self.app)
        q = chat("clear")
        time.sleep(0.2)
        self.asks(chat.back(q, YES, "clear"))
        # A no counts also late, even if something else was called in between, but it does not last for ever.
        q = chat("clear")
        time.sleep(0.2)
        chat("status")
        self.assertEqual(self.says(chat.back(q, NO, "clear")), "rejected_by_person")
        self.assertEqual(self.says(chat("clear")), "rejected_by_person")
        time.sleep(0.2)
        self.asks(chat("clear"))
        self.assertEqual(self.items(), ["a", "b"])

    def test_with_a_window(self):
        q = self.chat("clear")
        with self.app.desk() as desk:
            # It opened before the answer: from then on, only there.
            self.assertEqual(self.says(self.chat.back(q, YES, "clear")), "needs_person")
            self.assertEqual(self.items(), ["a", "b"])
            desk.accept(desk.requests()[0].id)
            self.assertEqual(self.says(self.chat("clear")), "ok")
            self.assertEqual(desk.history()[-1].yes_in, "app")
        self.assertEqual(self.says(self.chat("private")), "window_closed")

    def test_who_cannot_ask(self):
        for can in ({}, {"elicitation": {"url": {}}}, {"elicitation": True}, {"elicitation": None}, {"sampling": {}}):
            self.chat.can = can
            self.assertEqual(self.says(self.chat("clear")), "cannot_ask")
        # Then the window does for it.
        with self.app.desk() as desk:
            self.assertEqual(self.says(self.chat("clear")), "needs_person")
            desk.accept(desk.requests()[0].id)
            self.assertEqual(self.says(self.chat("clear")), "ok")
        self.chat.can = {"elicitation": {"form": {}, "url": {}}}
        self.asks(self.chat("clear", note="x" * 2800))
        self.assertEqual(self.says(self.chat("clear", note="x" * 3000)), "cannot_ask")
        self.assertEqual(self.says(Chat(self.app, read_only=True)("clear")), "read_only_connection")
        self.assertEqual(self.app.call("clear")["error"]["code"], "window_closed")

    def test_with_a_greeting(self):
        s = Session(self.app)
        hello = {"protocolVersion": "2025-11-25", "capabilities": {"elicitation": {}}}
        s.handle(json.dumps({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": hello}))
        self.assertIn("cannot_ask", s.handle('{"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "clear"}}'))

    def test_two_questions(self):
        first = self.chat("twice")
        self.assertTrue(self.asks(first).endswith(": First"))
        second = self.chat.back(first, YES, "twice")
        self.assertTrue(self.asks(second).endswith(": Second"))
        self.assertEqual(self.items(), ["a", "b"])
        self.assertEqual(self.says(self.chat.back(second, YES, "twice")), "ok")
        self.assertEqual(self.items(), [])
        # Both went with that call.
        self.assertTrue(self.asks(self.chat("twice")).endswith(": First"))

    def test_an_action_that_goes_on(self):
        v = self.chat("part")
        self.assertEqual(self.says(v), "ok")
        self.assertIn("pending", json.dumps(v))
        # It is only asked if the action fails.
        for answer, rest in ((YES, "accepted"), (NO, "not_yet")):
            q = self.chat("part", fails=True)
            self.assertIn(": The rest", self.asks(q))
            self.assertIn(rest, json.dumps(self.chat.back(q, answer, "part", fails=True)))

    def test_after_the_yes(self):
        # What cannot be taken back runs once for each yes, also if it fails.
        q = self.chat("fire")
        self.assertEqual(self.says(self.chat.back(q, YES, "fire")), "broken")
        self.asks(self.chat.back(q, YES, "fire"))
        self.assertEqual(self.app.fired, 1)
        q = self.chat("crash")
        with mock.patch("sys.stderr"):
            self.assertEqual(self.says(self.chat.back(q, YES, "crash")), "action_failed")
        self.asks(self.chat("crash"))
        # What the app says instead does not take the question away.
        q = self.chat("own")
        self.asks(q)
        self.assertEqual(self.says(self.chat.back(q, NO, "own")), "too_big")
        # Undoing what had a yes asks too.
        self.assertEqual(self.says(self.chat.back(self.chat("clear"), YES, "clear")), "ok")
        q = self.chat("undo")
        self.assertIn("`undo`: Undo `clear`\n", self.asks(q))
        self.assertEqual(self.says(self.chat.back(q, YES, "undo")), "ok")
        self.assertEqual(self.items(), ["a", "b"])

    def test_two_assistants_at_once(self):
        chats, out = [Chat(make(self.folder, yes_in_chat=True)) for _ in range(2)], []
        questions = [c("clear") for c in chats]

        def go(c, q):
            out.append(c.back(q, YES, "clear"))

        some = [threading.Thread(target=go, args=x) for x in zip(chats, questions)]
        for t in some:
            t.start()
        for t in some:
            t.join()
        # Each one has its own yes, but the second one was shown something that is not there any more.
        self.assertEqual(sorted(v["resultType"] for v in out), ["complete", "input_required"])

    def test_it_does_not_grow(self):
        for _ in range(_chat.KEEP + 5):
            last = self.chat("clear")
        self.assertEqual(len(self.chat.session.chat.sent), _chat.KEEP)
        self.assertEqual(self.says(self.chat.back(last, YES, "clear")), "ok")

    def test_off_as_it_comes(self):
        chat = Chat(make(self.folder))
        self.assertEqual(self.says(chat("clear")), "window_closed")
        self.assertEqual(self.says(chat.back({"requestState": "x"}, YES, "clear")), "window_closed")
        self.assertNotIn("in the chat instead", json.dumps(chat("help")))
        self.assertIn("in the chat instead", json.dumps(self.chat("help")))


if __name__ == "__main__":
    unittest.main()
