"""`ai follow`, and what moves by itself."""

import json
import os
import sys
import threading
import time
import unittest

from asobu_ia_port import Fail, Follow, Port, Saved, Status, _diff
from asobu_ia_port._follow import follow
from asobu_ia_port._port import Caller
from common import Case

QUICK = Follow(check=0.02, data=0.3, alive=0.5)
EVE = Caller("eve", "cli")


class Following(Case):
    def app(self, **more) -> Port:
        more = {"follow": QUICK} | more
        port = Port("x", "1", Saved(self.folder / "x.json", dict), yes_after=0, **more)

        @port.change
        def put(app, key: str, value: int):
            """Puts."""
            app[key] = value

        @port.ask
        def clear(app):
            """Clears."""
            app.clear()

        return port

    def test_what_it_tells(self):
        tick = [0]
        port, other = self.app(status=lambda app: Status(app, "live", quiet=tick[0])), self.app()
        file, out = self.folder / "x.json", []

        def until(*events):
            end = time.monotonic() + 20
            while [v["event"] for v in out if v["event"] != "alive"] != list(events) and time.monotonic() < end:
                time.sleep(0.005)

        def happen():
            time.sleep(0.7)  # Silence: it says that it goes on.
            other.call("put", {"key": "a", "value": 1})
            until("start", "change")
            tick[0] = 7
            until("start", "change", "data")
            good = file.read_bytes()
            for data in (b"{", good):
                (self.folder / "new").write_bytes(data)
                while True:
                    try:
                        os.replace(self.folder / "new", file)
                        break
                    except PermissionError:
                        time.sleep(0.001)
                until("start", "change", "data", "error", *["change"] * (data == good))

        t = threading.Thread(target=happen)
        t.start()
        self.assertTrue(follow(port, EVE, {"seconds": "3"}, out.append))
        t.join()
        events = [v["event"] for v in out]
        self.assertEqual(events[1], "alive")
        self.assertEqual([e for e in events if e != "alive"], ["start", "change", "data", "error", "change", "end"])
        one = {v["event"]: v for v in reversed(out)}
        self.assertEqual((one["start"]["data"]["phase"], one["start"]["data"]["data"]), ("live", {}))
        self.assertEqual(one["change"]["data"]["data"], {"a": 1})
        self.assertNotEqual(one["change"]["revision"], one["start"]["revision"])
        self.assertEqual((one["data"]["data"]["quiet"], one["data"]["revision"]), (7, one["change"]["revision"]))
        self.assertEqual((one["error"]["ok"], one["error"]["error"]["code"]), (False, "bad_file"))
        self.assertEqual({k: v for k, v in one["end"].items() if k != "at"}, {"ok": True, "event": "end", "because": "time"})
        self.assertEqual(set(one["alive"]), {"ok", "event", "at"})

    def test_the_person_answers(self):
        port, out = self.app(), []
        with port.desk() as desk:
            port.call("put", {"key": "a", "value": 1})
            t = threading.Thread(target=follow, args=(port, EVE, {"seconds": 1}, out.append))
            t.start()
            time.sleep(0.2)
            port._answer(EVE, "clear", {})  # Its own request is no news.
            time.sleep(0.2)
            self.assertEqual(len(out), 1)
            desk.accept(desk.requests()[0].id)
            t.join()
        self.assertEqual([v["event"] for v in out if v["event"] != "alive"], ["start", "change", "end"])

    def test_what_moves_by_itself(self):
        port = self.app(unwatched=["percent", "jobs.*.percent"])
        first = {"percent": 1, "jobs": [{"n": 1, "percent": 5}], "name": 0}
        (self.folder / "x.json").write_text(json.dumps(first))
        look = port._see(EVE)
        with port.desk() as desk:
            opened = port._see(EVE)
            self.assertNotEqual(opened.mark, look.mark)
            with desk.change("tick") as app:
                app["percent"], app["jobs"][0]["percent"] = 50, 60
            now = port._see(EVE)
            self.assertEqual((now.mark, now.revision), (opened.mark, look.revision))
            # What was read before the tick is still good.
            self.assertTrue(port.call("put", {"key": "name", "value": 3, "revision": look.revision})["ok"])
            self.assertNotEqual(port._see(EVE).mark, now.mark)
            self.assertEqual(desk.read()["percent"], 50)
            with desk.change("job") as app:
                app["jobs"][0]["n"] = 2
            self.assertEqual(port.call("put", {"key": "b", "value": 1, "revision": look.revision})["error"]["code"], "revision_changed")

    def test_without(self):
        v = {"a.b": 1, "a": {"b": 2, "c": 3}, "l": [{"p": 1, "q": 2}, 5], "d": {"x": {"p": 1}, "y": {"p": 2, "z": 0}}}
        for field, left in (
            ("a.b", {"a": {"c": 3}, "l": v["l"], "d": v["d"]}),
            ("l.*.p", v | {"l": [{"q": 2}, 5]}),
            ("l.1", v | {"l": [v["l"][0], None]}),
            ("d.*.p", v | {"d": {"x": {}, "y": {"z": 0}}}),
            ("nothing.here", v),
            ("*", {}),
        ):
            before = json.dumps(v)
            self.assertEqual(_diff.without(v, field), left, field)
            self.assertEqual(json.dumps(v), before)

    def test_it_checks_before_it_starts(self):
        for bad in ({"seconds": 0}, {"seconds": "3601"}, {"seconds": "x"}, {"seconds": True}, {"seconds": None}, {"other": 1}):
            out = []
            self.assertFalse(follow(self.app(), EVE, bad, out.append))
            self.assertEqual([(v["event"], v["error"]["code"]) for v in out], [("error", "invalid_argument")])
        out = []
        self.assertTrue(follow(self.app(follow=Follow(check=0.02, longest=float("inf"))), EVE, {"seconds": 1}, out.append))
        self.assertEqual([v["event"] for v in out], ["start", "end"])
        for wrong in ({"follow": Follow(check=0)}, {"follow": Follow(check=float("nan"))}, {"unwatched": "percent"}):
            with self.assertRaises(Fail):
                self.app(**wrong)

    def test_without_it(self):
        port = self.app(follow=None)
        help = port.call("help")["data"]
        self.assertNotIn("follow", help)
        self.assertNotIn("wait", [a["name"] for a in help["actions"]])
        with port.desk():
            self.assertNotIn("`wait`", port.call("clear")["error"]["message"])
        self.assertIn("ai follow", self.app().call("help")["data"]["follow"])

    def test_an_action_of_the_app_with_that_name(self):
        port = self.app()
        port.read("follow", help="Mine.")(lambda app: "mine")
        self.assertEqual(port.call("follow")["data"], "mine")
        self.assertNotIn("follow", port.call("help")["data"])

    def test_the_program(self):
        p = self.start("ai", "--name", "eve", "follow", "seconds=50")
        self.assertEqual(json.loads(p.stdout.readline())["event"], "start")
        self.assertTrue(self.ai("add", "text=a")["ok"])
        v = json.loads(p.stdout.readline())
        self.assertEqual((v["event"], v["data"]["data"]), ("change", {"notes": 1}))
        p.kill()
        p = self.start("ai", "follow", "seconds=1")
        lines = [json.loads(x)["event"] for x in p.communicate(timeout=30)[0].splitlines()]
        self.assertEqual((lines, p.returncode), (["start", "end"], 0))
        v = self.ai("follow", "seconds=x")
        self.assertEqual((v["event"], v["error"]["code"]), ("error", "invalid_argument"))

    def test_it_ends_when_nobody_reads(self):
        p = self.start("ai", "follow")
        self.assertEqual(json.loads(p.stdout.readline())["event"], "start")
        p.stdout.close()
        self.ai("add", "text=a")  # At the latest, the line that says that it goes on.
        self.assertEqual(p.wait(20), 1)
        self.assertNotIn(b"Traceback", p.stderr.read())

    def test_it_ends_when_it_is_cut(self):
        p = self.start("ai", "follow")
        p.stdout.readline()
        p.kill()
        p.wait(10)
        # It held nothing.
        self.assertTrue(self.ai("add", "text=a")["ok"])
        self.assertFalse(self.ai("status")["data"]["window_open"])


if __name__ == "__main__":
    unittest.main()
