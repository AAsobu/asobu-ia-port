"""The cases in `conformance/`, which are the same for every language, against this version. They say what to do; here
is only how. Every call is a real process."""

import json
import time
import unittest
from pathlib import Path

from asobu_ia_port import Fail
from asobu_ia_port._json import same
from common import Case, Talk

CASES = Path(__file__).parents[2] / "conformance"
HAS = {"command_line", "mcp", "undo", "requests", "wait", "never", "old_mcp"}
NOT_YET = {"chat": "asking the person inside the chat is not in this version"}
KINDS = {"text": str, "number": (int, float), "bool": bool, "list": list, "object": dict}
MISSING = object()


class Keys(dict):
    """Takes the keys that are known. What is left is a mistake."""

    def end(self) -> None:
        assert not self, f"unknown: {list(self)}"


def fill(v, kept):
    """Puts what was kept in its place."""
    if isinstance(v, str):
        for k, x in kept.items():
            if v == f"${{{k}}}":
                return x
            v = v.replace(f"${{{k}}}", str(x))
        assert "${" not in v, f"nothing was kept for {v}"
        return v
    if isinstance(v, list):
        return [fill(x, kept) for x in v]
    if isinstance(v, dict):
        return {k: fill(x, kept) for k, x in v.items()}
    return v


def wrong(want, got, kept) -> str | None:
    """Where what came is not what was expected, or None."""
    no = f"expected {want}, got {'nothing' if got is MISSING else got}"
    if isinstance(want, dict) and any(k.startswith("$") for k in want):
        ((k, x),) = want.items()
        if k == "$absent":
            assert x is True
            return None if got is MISSING else no
        if got is MISSING:
            return no
        if k == "$any":
            good = isinstance(got, KINDS[x]) and (x == "bool" or not isinstance(got, bool))
        elif k == "$save":
            good = isinstance(got, (str, int, float)) and not isinstance(got, bool) and got != ""
            kept[x] = got
        elif k == "$not":
            good = wrong(x, got, kept) is not None
        elif k == "$has":
            assert x
            good = isinstance(got, str) and all(s in got for s in x)
        elif k == "$includes":
            assert x
            good = isinstance(got, list) and all(any(wrong(w, g, kept) is None for g in got) for w in x)
        else:
            raise AssertionError(f"unknown: {want}")
        return None if good else no
    if isinstance(want, dict):
        if not isinstance(got, dict):
            return no
        return next((f"{k}: {e}" for k, x in want.items() if (e := wrong(x, got.get(k, MISSING), kept))), None)
    if isinstance(want, list):
        if not isinstance(got, list) or len(got) != len(want):
            return no
        return next((e for x, g in zip(want, got) if (e := wrong(x, g, kept))), None)
    if isinstance(want, str) and "${" in want:
        want = fill(want, kept)
    return None if got is not MISSING and same(want, got) else no


class Conformance(Case):
    def file(self, name: str) -> None:
        f = Keys(json.loads((CASES / f"{name}.json").read_text("utf-8")))
        f.pop("about")
        needs, cases = f.pop("needs", []), f.pop("cases")
        f.end()
        assert cases
        for case in map(Keys, cases):
            about = case.pop("name")
            parts = {*needs, *case.pop("needs", [])}
            assert parts <= HAS | set(NOT_YET), f"unknown part: {parts}"
            with self.subTest(f"{name}: {about}"):
                if missing := parts - HAS:
                    self.skipTest("; ".join(NOT_YET[m] for m in missing))
                Case.setUp(self)
                try:
                    self.run_case(case)
                    case.end()
                finally:
                    self.doCleanups()

    def run_case(self, case: Keys) -> None:
        self.setup = case.pop("app", {})
        (self.folder / "notes.json").write_text(json.dumps({"notes": self.setup.get("notes", []), "token": ""}))
        self.desk, self.kept, self.talks = None, {}, {}
        steps = case.pop("steps")
        assert any(k in s for s in steps for k in ("gets", "sees", "outside", "written_nowhere")), "it checks nothing"
        try:
            for n, step in enumerate(steps, 1):
                k = Keys(step)
                if e := self.step(k):
                    self.fail(f"step {n}, {step}: {e}")
                k.end()
        finally:
            if self.desk is not None:
                self.desk.close()

    def step(self, k: Keys) -> str | None:
        if "person" in k:
            return self.person(k.pop("person"), k)
        if "wait" in k:
            time.sleep(k.pop("wait"))
            return None
        if "outside" in k:
            sent = self.folder / "sent"
            n = len(sent.read_text()) if sent.exists() else 0
            return None if n == k.pop("outside") else f"it was {n}"
        if "written_nowhere" in k:
            text, all = fill(k.pop("written_nowhere"), self.kept), self.written()
            return None if all and text not in all else "it is written"
        want = k.pop("gets")
        assert want is None or (isinstance(want, dict) and want), "it expects nothing"
        got = self.ai(*fill(k.pop("ai"), self.kept)) if "ai" in k else self.talk(k)
        if want is None or got is None:
            return None if want is got else f"got {got}"
        return wrong(want, got, self.kept)

    def talk(self, k: Keys):
        where, read_only = k.pop("in", ""), k.pop("read_only", False)
        greeted, can_ask = k.pop("greeted", False), k.pop("can_ask", False)
        if where not in self.talks:
            self.talks[where] = Talk(self, *["--read-only"] * read_only)
        talk = self.talks[where]
        if "line" in k:
            return talk.say(k.pop("line"))
        tool = k.pop("tool", None)
        if tool is None:
            m = fill(k.pop("mcp"), self.kept)
        else:
            p = fill(k.pop("with", {}), self.kept)
            p |= {"name": tool, "arguments": fill(k.pop("arguments", {}), self.kept)}
            m = {"method": "tools/call", "params": p}
        if not greeted:
            m.setdefault("params", {})["_meta"] = {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {"elicitation": {}} if can_ask else {},
            }
        got = talk.say(json.dumps(m | {"jsonrpc": "2.0", "id": 5}))
        self.assertEqual((got["jsonrpc"], got["id"]), ("2.0", 5))
        return got if tool is None else got["result"]

    def person(self, what: str, k: Keys) -> str | None:
        if what == "opens":
            assert self.desk is None
            self.desk = self.port().desk()
            return None
        desk = self.desk
        assert desk is not None, "a window"
        if what == "closes":
            desk.close()
            self.desk = None
            return None
        if what == "looks":
            seen = [{"action": r.action, "text": r.text, "reason": r.reason, "answer": r.answer} for r in desk.requests()]
            return wrong(k.pop("sees"), seen, self.kept)
        about, at_once, code = k.pop("about", None), k.pop("at_once", False), None

        def waiting():
            return next(r.id for r in desk.requests() if r.action == about and r.answer == "pending")

        try:
            if what == "yes" and not at_once:
                self.yes(desk, about)
            elif what == "yes":
                desk.accept(waiting())
            elif what == "no":
                desk.reject(waiting())
            elif what == "never":
                desk.block(about)
            elif what == "allows":
                assert about in desk.blocked()
                desk.unblock(about)
            elif what == "adds":
                with desk.change("add") as app:
                    app.notes.append(k.pop("text"))
            elif what == "undoes":
                desk.undo()
            else:
                raise AssertionError(f"the person does not know how to: {what}")
        except Fail as e:
            code = e.code
        want = k.pop("gets", None)
        return None if code == want else f"it was {code}"

    def test_answers(self):
        self.file("answers")

    def test_permissions(self):
        self.file("permissions")

    def test_mcp(self):
        self.file("mcp")

    def test_optional(self):
        self.file("optional")

    def test_chat(self):
        self.file("chat")

    def test_every_file_is_here(self):
        names = {f.stem for f in CASES.glob("*.json")}
        # `panel` is for a language whose panels can be made of parts. This one has no panels.
        self.assertEqual(names, {"answers", "chat", "mcp", "optional", "panel", "permissions"})


class Comparison(unittest.TestCase):
    """What compares has to be able to say no."""

    def test_it(self):
        got = {"a": 1, "b": "text", "c": [1, 2]}
        for want in (
            {}, {"a": 1}, {"b": {"$any": "text"}}, {"b": {"$has": ["ex", "t"]}}, {"c": {"$includes": [2]}},
            {"d": {"$absent": True}}, {"a": {"$not": 2}}, {"a": {"$save": "x"}, "c": ["${x}", 2]},
        ):  # fmt: skip
            self.assertIsNone(wrong(want, got, {}), want)
        for want in (
            [], {"a": 2}, {"a": "1"}, {"a": True}, {"d": 1}, {"a": {"$any": "text"}}, {"d": {"$any": "text"}},
            {"b": {"$has": ["ex", "z"]}}, {"c": [1]}, {"c": [2, 1]}, {"c": {"$includes": [3]}}, {"a": {"$absent": True}},
            {"a": {"$not": 1}}, {"d": {"$not": 1}}, {"c": {"$save": "x"}}, {"a": {"$save": "x"}, "c": [1, "${x}"]},
            {"a": None},
        ):  # fmt: skip
            self.assertIsNotNone(wrong(want, got, {}), want)


if __name__ == "__main__":
    unittest.main()
