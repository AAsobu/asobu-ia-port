"""The person's side, for the window of an app: the requests and their answers, undo, the history, and saving what the
person does. A yes comes in through here, so nothing in this file may be offered to an assistant."""

import contextlib
import dataclasses
import time
from collections.abc import Callable, Iterator, Mapping
from typing import TYPE_CHECKING, Any, Generic, TextIO, TypeVar

from . import _requests
from ._fail import Fail
from ._mailbox import Server
from ._port import Job
from ._requests import Request
from ._text import visible
from ._undo import Undo

if TYPE_CHECKING:
    from ._port import Port

T = TypeVar("T")


@dataclasses.dataclass(frozen=True)
class Change:
    """A change that can be undone."""

    id: str
    at: float
    """In seconds since 1970 (UTC)."""
    by: str
    person: bool
    action: str
    fields: list[str]


@dataclasses.dataclass(frozen=True)
class HistoryEntry:
    """A change that was made, or that failed. It has no values, unless you turned them on."""

    at: float
    by: str
    """The name it gave, or `person`. Trust `person`, the field, and not this."""
    via: str
    person: bool
    action: str
    fields: list[str]
    allowed: bool
    """The person said yes to it."""
    error: str | None
    yes_in: str | None = None
    """Where they said it: `app` or `chat`."""
    args: dict[str, Any] | None = None
    """What was sent. Only with `Port(history="values")`. A secret one says `(hidden)`."""
    values: list[dict[str, Any]] | None = None
    """Each `field` with what there was `before` and `after`, and without them if it is `secret`. Only with
    `Port(history="values")`."""


@dataclasses.dataclass(frozen=True)
class Connection:
    """An assistant that is connected now."""

    name: str
    """The last one it gave, or nothing. Nobody checked it."""
    read_only: bool
    since: float
    """In seconds since 1970 (UTC)."""


@dataclasses.dataclass(frozen=True)
class Activity:
    """Something that an assistant called. It never has arguments nor values."""

    at: float
    """The last time, in seconds since 1970 (UTC)."""
    by: str
    """The name it gave. Nobody checked it."""
    via: str
    action: str
    error: str | None
    """The code, if it failed."""
    times: int
    """In a row."""


class Desk(Generic[T]):
    """The person's side: keep it while your window is open. Closing it, or the program being cut, ends every request
    and permission.

    Nothing here can be reached by an assistant through the port. Do not offer it as an action.
    """

    def __init__(self, port: "Port[T]"):
        self._port, files = port, port._files
        self._server: Server | None = None
        # Permissions are looked at with this lock held, so nobody sees the old ones as valid.
        if not port._state.in_memory:
            with files.lock():
                self._open = files.window()
                self._start()
        else:
            # The other way round: the window that is open needs that lock, and cannot wait for one that will not open.
            self._open = files.window()
            try:
                lock = files.lock()
            except BaseException:
                self._open.close()
                raise
            with lock:
                self._start()
        self._shown: list[tuple[str, str, int]] = []
        self._since = time.monotonic()
        self._stamps: Any = None

    def _start(self) -> None:
        files = self._port._files
        try:
            files.forget()
            files.save_requests([])
            files.touch()
            # What was asked in another window is gone, and who waits for it has to know.
            files.note_opened()
            if self._port._state.in_memory:
                self._server = Server(self._port)
        except BaseException:
            self._open.close()
            raise

    def close(self) -> None:
        if self._server is not None and self._server.open:
            # The last answers are given before another window can open.
            self._server.stop()
            self._port._window = None
        self._open.close()

    def __enter__(self) -> "Desk[T]":
        return self

    def __exit__(self, *_: object) -> None:
        self.close()

    # ---- your data

    def read(self) -> T:
        """Your data as it is saved now. An assistant may have changed it, so read it again before you show it."""
        return self._port._state.load()

    @contextlib.contextmanager
    def change(self, what: str) -> Iterator[T]:
        """Makes and saves a change by the person:

            with desk.change("add") as notes:
                notes.items.append(text)

        Always save through here: it reads your data again first, and nobody else can write it until the end, so
        neither side overwrites the other. If anything fails inside, nothing is saved. Do not wait for the person in
        there. `what` is a short name for the history.
        """
        with self._port._turn(_person(what)) as turn:
            yield turn.data

    # ---- what assistants ask, with the data in memory

    def serve(self) -> int:
        """With `Memory`, does what the assistants are asking for. Call it many times each second, from where you change
        your data: it waits for nobody, and with nothing to do it only looks into a folder. The actions run here, so a slow
        one stops your window as a slow button would. Gives how many it did. `console` does it by itself."""
        return 0 if self._server is None else self._server.serve()

    def on_call(self, wake: Callable[[], Any]) -> None:
        """Optional, for a window that sleeps until something happens. Calls `wake` from another thread while an assistant
        waits, until this desk closes. It must not touch your data: only have your window call `serve`, as in
        `desk.on_call(lambda: loop.call_soon_threadsafe(desk.serve))`."""
        if self._server is not None:
            self._server.on_call(wake)

    # ---- requests

    def requests(self) -> list[Request]:
        """What the assistants have asked, oldest first, with what was answered. Show `text` in full.

        Call it only as you draw them, and not while the window is hidden: the time before a yes counts starts here.
        """
        found = self._port._valid()
        # Others who ask for the same add a line with their names.
        drawn = [(r.id, r.answer, len(r._also)) for r in found]
        if drawn != self._shown:
            # Something came or went, so another may be under the pointer now.
            self._shown, self._since = drawn, time.monotonic()
        return found

    def waiting(self) -> int:
        """How many wait for an answer. It does not count as showing them."""
        return sum(r.answer == "pending" for r in self._port._valid())

    def hidden(self) -> None:
        """Optional: say that they are not on the screen now, for example when the window is minimized. No yes counts
        until `requests` gives them again and the time before it passes."""
        self._shown, self._since = [], time.monotonic()

    def can_accept(self, id: str) -> bool:
        """Whether a yes would count now, to draw the button. When a request comes or goes it is no for a moment, so
        that nobody accepts what has just appeared under the pointer."""
        return self._could_accept(id, time.monotonic())

    def _could_accept(self, id: str, at: float) -> bool:
        return at - self._since >= self._port._yes_after and any(s[0] == id for s in self._shown)

    def accept(self, id: str) -> None:
        """The person says yes, once, to exactly what this request shows. The assistant has to call again to do it.
        Fails with `too_soon` if it was not on the screen for long enough."""
        self._answer(id, True, time.monotonic())

    def reject(self, id: str) -> None:
        """The person says no, until this window closes. It also takes back a yes that was not used."""
        self._answer(id, False, time.monotonic())

    def _answer(self, id: str, yes: bool, at: float) -> None:
        port = self._port
        soon = yes and not self._could_accept(id, at)
        with port._files.lock():
            if soon:
                r = next((r for r in port._valid() if r.id == id), None)
                if r is not None and r.answer == "accepted":
                    # The second click on the same button.
                    return
                if r is not None:
                    raise Fail(
                        "too_soon",
                        "The requests on the screen changed only a moment ago, so this yes does not count. Read it and "
                        "accept it again.",
                    )
            try:
                _requests.answer(port._files, port._lasts, id, yes)
            finally:
                # Also for what was pressed while this waited for the lock.
                self._since = time.monotonic()

    def block(self, action: str, topic: str | None = None) -> None:
        """The person says no to everything that this action asks, or only about one topic, until this window closes: they
        are not asked again. For a button next to a request: `desk.block(request.action)`, or
        `desk.block(request.action, request.topic)` for one that is only about that."""
        a = self._port._find(action)
        if a is None or not a.changes:
            raise Fail("unknown_action", f"No action that can ask is called `{visible(action)}`.")
        with self._port._files.lock():
            _requests.block(self._port._files, self._port._lasts, action, None if topic is None else visible(topic))
            self._since = time.monotonic()

    def blocked(self) -> list[str]:
        """The actions that are blocked whole. Show them, so that the person can take it back."""
        return [a for a, topic in _requests.blocks(self._port._files, self._port._lasts) if topic is None]

    def blocked_topics(self) -> list[tuple[str, str]]:
        """The same for only one topic: the action and the topic of each one."""
        return [(a, topic) for a, topic in _requests.blocks(self._port._files, self._port._lasts) if topic is not None]

    def unblock(self, action: str, topic: str | None = None) -> None:
        """The assistants can ask again. It never becomes a yes."""
        with self._port._files.lock():
            _requests.unblock(self._port._files, self._port._lasts, action, None if topic is None else visible(topic))
            self._since = time.monotonic()

    # ---- who is there

    def connections(self) -> list[Connection]:
        """The assistants that are connected now, by MCP. One that calls from the command line is not: see `activity`. An
        assistant that is cut is not noticed by `changed`, so look at them every few seconds."""
        return [Connection(**c) for c in self._port._files.connections()]

    def activity(self) -> list[Activity]:
        """The last things that assistants called, oldest first. How many, `Port(activity=...)` says."""
        return [Activity(**a) for a in self._port._files.activity()]

    # ---- undo and history

    def changes(self) -> list[Change]:
        """What can be undone, oldest first."""
        return [_change(u) for u in self._port._files.undo()]

    def undo(self, id: str | None = None) -> list[str]:
        """Undoes the last change, or the one with this id, whoever made it. If one of its fields changed later,
        nothing is touched. Gives the fields that stay as they are because they are secret."""
        return self._undo(id)[1]

    def _undo(self, id: str | None) -> tuple[Change, list[str]]:
        job = _person("undo")
        kept, _, _ = self._port._undo(job, id)
        assert job.undoing is not None
        return _change(job.undoing), kept

    def history(self, most: int = 100) -> list[HistoryEntry]:
        """The last changes, oldest first."""
        names = {f.name: f.default for f in dataclasses.fields(HistoryEntry)}
        needed = [n for n, default in names.items() if default is dataclasses.MISSING]
        found = self._port._files.history(most)
        # One of an older version does not say where.
        return [HistoryEntry(**{n: e[n] for n in names if n in e}) for e in found if all(n in e for n in needed)]

    def changed(self) -> bool:
        """Whether anything may have changed since the last time you asked, so that you draw again. It is cheap, so ask
        a few times each second. A permission that runs out is not noticed: draw again every few seconds anyway."""
        now, before = self._port._files.stamps(), self._stamps
        self._stamps = now
        return now != before

    # ---- a terminal instead of a window

    def console(
        self,
        *,
        show: Callable[[T], Any] | None = None,
        commands: Mapping[str, Callable[["Desk[T]", str], Any]] | None = None,
        words: Mapping[str, str] | None = None,
        input: TextIO | None = None,
        output: TextIO | None = None,
    ) -> None:
        """The person's side in the terminal, until they write `quit`. It shows what the assistants ask as soon as they
        do. `yes` and `no` answer it.

        `show` gives what to print of your data: a text, or a list of lines. `commands` are yours, by their name: each
        one gets this desk and what was typed after it. `words` says it in another way, or in another language:
        `{"yes": "si", "pending": "TE TOCA"}`. A wrong one is told with the list of them.

        It fails with `no_person` if it is not a terminal, because a program that sends text is not the person. With
        your own `input` and `output` that is not checked: there you say that it is the person.
        """
        from ._console import Console

        Console(self, show, dict(commands or {}), dict(words or {}), input, output).run()


def _person(what: str) -> Job:
    return Job(what, "person", "window", person=True)


def _change(u: Undo) -> Change:
    return Change(u.id, u.at, u.by, u.person, u.action, [f.name for f in u.fields])
