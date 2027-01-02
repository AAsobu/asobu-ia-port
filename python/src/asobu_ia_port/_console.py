"""The person's side in a terminal. It is built on `Desk` and has no powers of its own. Whatever an assistant wrote goes
through `say` before it is printed, so that it cannot pass for a line of the console."""

import contextlib
import json
import queue
import sys
import threading
import time
from collections.abc import Callable
from typing import TYPE_CHECKING, Any, TextIO

from ._fail import Fail
from ._requests import Request
from ._text import visible

if TYPE_CHECKING:
    from ._desk import Desk

WIDTH = 76
"""Less than the usual 80 columns."""
LOOK = 0.05
"""Seconds between looks for new requests while the person types."""
QUIET = 20
"""After a new request made the person lose an answer, the next ones wait this many seconds to show themselves. If not,
an assistant that asks all the time would not let them answer."""
OWN = ("yes", "no", "never", "allow", "undo", "quit")
"""The commands. The first four take a number."""
WORDS = {
    **{w: w for w in OWN},
    "number": "NUMBER",
    "look": "Enter alone: look again.",
    "connected": "Connected:",
    "nobody": "nobody",
    "no_name": "(no name)",
    "pending": "WAITING FOR YOU",
    "accepted": "accepted",
    "rejected": "refused",
    "asked_by": "asked by",
    "reason": "it says:",
    "not_asked": "never asked again:",
    "undone": "Undone:",
    "by": "by",
    "secret": "Not undone, because it is secret:",
    "new_request": "An assistant asks for something. If you were typing, that is still there.",
    "not_used": "What is waiting has just changed, so that was not used. Read it and answer again.",
    "answer_with": "Your answer:",
    "not_done": "Not done yet. If the assistant does not go on by itself, go and tell it.",
    # Failures, by their code. These already come with a text. Empty: that one.
    "unknown_command": "",
    "which_one": "",
    "stale_request": "",
    "too_soon": "",
    "blocked": "",
    "no_such_block": "",
    "too_many_blocks": "",
    "nothing_to_undo": "",
    "changed_since": "",
    "cannot_undo": "",
    "busy": "",
}
"""What the console says, and what `words` can change."""


def quoted(text: str) -> str:
    return json.dumps(text, ensure_ascii=False)


class Console:
    def __init__(
        self,
        desk: "Desk[Any]",
        show: Callable[[Any], Any] | None,
        commands: dict[str, Callable[["Desk[Any]", str], Any]],
        words: dict[str, str],
        input: TextIO | None,
        output: TextIO | None,
    ):
        for w in words:
            if w not in WORDS:
                raise Fail("invalid_setup", f"`{w}` is not a word of the console. It has: {', '.join(WORDS)}.")
        self.words = WORDS | words
        self.own = {self.words[w]: w for w in OWN}
        """The usual name of each command, by the one it has here."""
        names = [*(self.words[w] for w in OWN), *commands]
        for i, name in enumerate(names):
            if not name or len(name.split()) != 1 or name != name.strip():
                raise Fail("invalid_setup", f"`{name}` is not a good command.")
            if name.casefold() in (n.casefold() for n in names[:i]):
                raise Fail("invalid_setup", f"`{name}` would be two commands.")
            # Somebody who knows the usual ones would say the opposite of what they mean.
            if i < len(OWN) and name.casefold() in OWN and name.casefold() != OWN[i]:
                raise Fail("invalid_setup", f"`{name}` is the usual name of another command, so `{OWN[i]}` cannot have it.")
        if input is None and output is None:
            if not all(s is not None and s.isatty() for s in (sys.stdin, sys.stdout)):
                ai, mcp = desk._port._words
                raise Fail(
                    "no_person",
                    "This side is for a person at a terminal. An assistant starts this program with "
                    f"`{ai}` or `{mcp}`.",
                )
            # Of our own: if the program ends while a thread reads from `sys.stdin`, Python can crash.
            input = open(sys.stdin.fileno(), encoding=sys.stdin.encoding, errors="replace", closefd=False)
            output = sys.stdout
        if input is None or output is None:
            raise Fail("invalid_setup", "`input` and `output` go together.")
        self.desk, self.show, self.commands, self.input, self.out = desk, show, commands, input, output
        self.seen: list[str] = []
        """The ids shown. The number of each one is its place, from 1, for as long as this runs."""
        self.blocks: dict[tuple[str, str | None], str] = {}
        """The id that a blocked action, or one topic of it, has here."""
        self.connected: list[str] = []
        """As they were shown last."""
        self.waiting: list[str] = []
        """The ids that are waiting, as they are on the screen."""
        self.just: str | None = None
        """The one that the person has just answered."""
        self.mixed = False
        """Those changed while the person had others in front, so an answer without a number is for nobody."""
        self.quiet = 0.0
        """Nothing shows itself until then."""
        self.ask: queue.SimpleQueue[bool] = queue.SimpleQueue()
        self.lines: queue.SimpleQueue[tuple[str, float]] = queue.SimpleQueue()

    def say(self, text: str, before: str = "") -> None:
        """One line, safe to print. If it is long it goes on in others that start with a bar: if the terminal did it,
        a long text could reach the start of a line and pass for one of the console."""
        rest, bar = visible(text), ""
        if encoding := getattr(self.out, "encoding", None):
            # What this terminal cannot show is written out too, or it would end here.
            rest = rest.encode(encoding, "backslashreplace").decode(encoding)
        while True:
            wide, end, space = len(before) + len(bar), len(rest), 0
            for i, c in enumerate(rest):
                # Some letters take two columns.
                wide += 1 if c.isascii() else 2
                if wide > WIDTH:
                    end = space if space > i // 2 else i
                    break
                if c == " ":
                    space = i + 1
            print(f"{before}{bar}{rest[:end]}", file=self.out)
            rest, bar = rest[end:], "| "
            if not rest:
                return

    def run(self) -> None:
        threading.Thread(target=self._read, name="ia-port console", daemon=True).start()
        try:
            # In a terminal, Ctrl+C is another way to quit.
            with contextlib.suppress(KeyboardInterrupt):
                self._talk()
        finally:
            self.ask.put(False)

    def _read(self) -> None:
        # Only when told to: so after the end it does not take what is typed for the app.
        while self.ask.get():
            try:
                line = self.input.readline()
            except (OSError, ValueError):
                line = ""
            self.lines.put((line, time.monotonic()))

    def _talk(self) -> None:
        self.say(self._help())
        everything = True
        while True:
            self.mixed = False
            self._draw(everything)
            line, at, interrupted = self._line()
            if not line.endswith("\n"):
                # The end, or it was cut there: `yes 1` could be the start of `yes 12`.
                return
            word, _, rest = line.strip().partition(" ")
            own = self.own.get(word)
            if own == "quit":
                return
            everything = own not in ("yes", "no")
            if not word:
                continue
            try:
                self._obey(word, rest.strip(), at)
            except Fail as e:
                if interrupted and e.code in ("not_used", "too_soon"):
                    self.quiet = time.monotonic() + QUIET
                self.say(self.words.get(e.code) or e.message)
            except OSError as e:
                self.say(f"A file could not be used: {e.strerror or type(e).__name__}.")

    def _line(self) -> tuple[str, float, bool]:
        """Waits for the person, and shows meanwhile what is new to answer: then the last value is true. The terminal
        keeps what was half typed."""
        stamps: Any = None
        new = interrupted = False
        self.ask.put(True)
        while True:
            # A failure here is usually for a moment, and it looks again.
            with contextlib.suppress(OSError, Fail):
                self.desk.serve()
                now = self.desk._port._files.stamps()
                if now != stamps:
                    found = self.desk._port._valid()
                    new = any(r.answer == "pending" and r.id not in self.seen for r in found)
                    stamps = now
            if new and time.monotonic() >= self.quiet:
                new, interrupted, before = False, True, self.waiting
                print(file=self.out)
                self.say(self.words["new_request"])
                self._draw(False)
                self.mixed = self.mixed or (bool(before) and before != self.waiting)
            try:
                return *self.lines.get(timeout=LOOK), interrupted
            except queue.Empty:
                pass

    def _help(self) -> str:
        w = self.words
        own = [f"{w[c]} {w['number']}" for c in OWN[:4]] + [w[c] for c in OWN[4:]]
        return " | ".join([*self.commands, *own]) + f". {w['look']}"

    def _number(self, id: str) -> int:
        if id not in self.seen:
            self.seen.append(id)
        return self.seen.index(id) + 1

    def _draw(self, everything: bool) -> None:
        """Without `everything`, only the requests that wait and the one just answered."""
        start = time.monotonic()
        try:
            if everything:
                self._around()
            self._requests(everything)
        except Fail as e:
            self.say(self.words.get(e.code) or e.message)
        except OSError as e:
            self.say(f"A file could not be used: {e.strerror or type(e).__name__}.")
        print("> ", end="", file=self.out, flush=True)
        if self.desk._since >= start:
            # It may have taken a while, for example with the terminal stopped.
            self.desk._since = time.monotonic()

    def _around(self) -> None:
        if self.show is not None:
            lines = self.show(self.desk.read())
            for line in lines.splitlines() if isinstance(lines, str) else lines or ():
                # Apart from the margin, where the lines of the console are: an assistant may have written this.
                self.say(str(line), "  ")
        now = sorted(quoted(c.name) if c.name else self.words["no_name"] for c in self.desk.connections())
        if now != self.connected:
            for name in now or [self.words["nobody"]]:
                self.say(f"{self.words['connected']} {name}")
            self.connected = now
        for action, topic in [*((a, None) for a in self.desk.blocked()), *self.desk.blocked_topics()]:
            id = self.blocks.setdefault((action, topic), f"never {json.dumps([action, topic])}")
            about = "" if topic is None else f" ({topic})"
            self.say(f"[{self._number(id)}] {self.words['not_asked']} {action}{about}")

    def _requests(self, everything: bool) -> None:
        self.waiting, just, self.just = [], self.just, None
        found = self.desk.requests()
        self.waiting = [r.id for r in found if r.answer == "pending"]

        def matters(r: Request) -> bool:
            return r.answer == "pending" or r.id == just

        everything = everything or not any(matters(r) for r in found)
        for r in found:
            if not everything and not matters(r):
                continue
            self.say(f"[{self._number(r.id)}] {self.words[r.answer]}: {r.action}")
            for line in r.text.split("\n"):
                self.say(line, "    ")
            # The assistant's own words go last and quoted, so that they cannot pass for ours.
            self.say(f"{self.words['asked_by']} " + ", ".join(quoted(n) for n in r.asked_by), "    ")
            if r.reason:
                self.say(f"{self.words['reason']} {quoted(r.reason)}", "    ")
            if r.answer == "accepted":
                self.say(self.words["not_done"])
        if self.waiting:
            number = "" if len(self.waiting) == 1 else f" {self.words['number']}"
            self.say(f"{self.words['answer_with']} {self.words['yes']}{number} | {self.words['no']}{number}")

    def _obey(self, word: str, rest: str, at: float) -> None:
        desk = self.desk
        if word in self.commands:
            self.commands[word](desk, rest)
            return
        # From here on, by its usual name.
        word = self.own.get(word, "")
        if word in ("yes", "no"):
            id = self._which(rest, at)
            desk._answer(id, word == "yes", at)
            self.just = id
        elif word == "never":
            id = self._id(rest)
            r = next((r for r in desk._port._valid() if r.id == id), None)
            if r is None:
                raise Fail("stale_request", "That request is not there any more.")
            desk.block(r.action)
        elif word == "allow":
            id = self._id(rest)
            found = next((b for b, x in self.blocks.items() if x == id), None)
            if found is None:
                raise Fail("no_such_block", "That one is not blocked.")
            desk.unblock(*found)
        elif word == "undo" and not rest:
            self._undo()
        else:
            raise Fail("unknown_command", f"There is no such command. {self._help()}")

    def _undo(self) -> None:
        # It may be one of an assistant that the person had not seen, so it says which.
        u, kept = self.desk._undo(None)
        line = f"{self.words['undone']} {u.action}" + ("" if u.person else f", {self.words['by']} {quoted(u.by)}")
        names = [quoted(f) for f in u.fields if f and f not in kept]
        if names:
            line += ": " + ", ".join(names[:8] + ["..."] * (len(names) > 8))
        self.say(line)
        if kept:
            self.say(f"{self.words['secret']} " + ", ".join(quoted(f) for f in kept))

    def _which(self, number: str, at: float) -> str:
        """The request that a yes or a no is for. Without a number, only the one that the person had in front."""
        if number:
            return self._id(number)
        now = [r.id for r in self.desk._port._valid() if r.answer == "pending"]
        same = not self.mixed and now == self.waiting
        if same and len(now) == 1 and self.desk._could_accept(now[0], at):
            return now[0]
        if same and len(now) != 1:
            return self._id(number)
        raise Fail("not_used", self.words["not_used"])

    def _id(self, number: str) -> str:
        if number.isascii() and number.isdigit() and 0 < int(number[:9]) <= len(self.seen):
            return self.seen[int(number[:9]) - 1]
        raise Fail("which_one", "Say which one, with the number that is shown beside it.")
