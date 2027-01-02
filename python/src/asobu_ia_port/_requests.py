"""What the person is asked, and whether a call may go on. `Gate.request` decides it, for every action that needs
a yes. A yes is only for exactly what was shown, and is good once."""

import dataclasses
import threading
import time
from collections.abc import Callable
from typing import TYPE_CHECKING, Any, Literal

from . import _json
from ._fail import Fail
from ._files import Files, random_id
from ._text import clip, visible

if TYPE_CHECKING:
    from ._chat import Asking

Answer = Literal["pending", "accepted", "rejected"]
ASKED = (
    "Nothing was done. The person has to answer in the app's own window or console: a yes in this chat does not count. "
    "Tell them to go there, and then call `wait` with `seconds` 50%s, twice at most. Only if `answered` has their yes, "
    "call this again with the same arguments. After a no, do not. If there is no answer, stop and ask them to tell you "
    "once they have answered."
)
ASKED_NO_WAIT = (
    "Nothing was done. The person has to answer in the app's own window or console: a yes in this chat does not count. "
    "Tell them to go there, and call again with the same arguments once they have accepted."
)
NOT_TAKEN = "The person said no. Do not ask for the same again: go on with the rest, or ask them what they prefer."
BLOCKS_MAX = 100
ALSO_MAX = 16


@dataclasses.dataclass
class Show:
    """What the person has to see before saying yes: one sentence, and exactly what it would affect.

    The yes is tied to both: if anything is different when the assistant calls again, the person is asked again.
    It is shown and kept in a file, so leave secrets out.
    """

    summary: str
    details: Any = None
    only_in_app: bool = False
    """Never ask this in the chat, only in the app's own window or console. It only matters with `yes_in_chat`."""
    topic: str | None = None
    """What it is about, such as the name of a profile, so that the person can say no to all of it with `desk.block`. Take
    it from your data, after checking the arguments: with a text that the assistant can write in more than one way, it
    could get around the no."""


@dataclasses.dataclass
class Request:
    """Something that an assistant asked. Show all of `text`, and `reason` and `by` in quotes: nobody checked them."""

    id: str
    action: str
    summary: str
    details: Any
    args: dict[str, Any]
    """The secret ones say `(hidden)`."""
    reason: str
    """Why, in the assistant's words."""
    by: str
    """The name the assistant gave."""
    answer: Answer
    """Only `accepted` is a yes. It does nothing by itself: the assistant has to call again."""
    asked_at: float
    """In seconds since 1970 (UTC)."""
    _via: str = dataclasses.field(repr=False)
    _mark: str = dataclasses.field(repr=False)
    """Covers the secret arguments too, without holding them."""
    _answered_at: float = dataclasses.field(default=0, repr=False)
    _also: list[list[str]] = dataclasses.field(default_factory=list, repr=False)
    """Others who asked for exactly the same while it was waiting."""
    _says: list[str] | None = dataclasses.field(default=None, repr=False)
    """The details in sentences, to show these instead."""
    _blocked_by: str | None = dataclasses.field(default=None, repr=False)
    """The no to everything that said no to this one. If it is its own `id`, this is that no and not a request: it
    is kept as a no, so that whatever reads it finds a no."""
    topic: str | None = None
    """What it is about, if the app said so. It is safe to print."""

    @property
    def asked_by(self) -> list[str]:
        """The names of all who asked for exactly this. Nobody checked them."""
        return list(dict.fromkeys([self.by, *(name for name, _ in self._also)]))

    @property
    def text(self) -> str:
        """Everything the person has to see before saying yes, ready to draw: what will happen, what it would affect
        and the arguments. One line for each thing. What could hide or reorder it is written out."""

        def one(v: Any) -> str:
            return visible(_json.dumps(v, ascii=False))

        out = [visible(self.summary)]
        if self._says is not None:
            out += [f"- {visible(line)}" for line in self._says]
        elif isinstance(self.details, list):
            out += [f"- {one(v)}" for v in self.details]
        elif isinstance(self.details, dict):
            out += [f"{one(k)}: {one(v)}" for k, v in self.details.items()]
        elif self.details is not None:
            out.append(one(self.details))
        out += [f"{name}: {one(v)}" for name, v in self.args.items()]
        return "\n".join(out)

    def _is_block(self) -> bool:
        return self._blocked_by == self.id

    def _blocks(self, action: str, topic: str | None) -> bool:
        """Whether this is a no to everything like that."""
        return self._is_block() and self.action == action and self.topic in (None, topic)

    def _is_by(self, by: str, via: str) -> bool:
        return (self.by, self._via) == (by, via) or [by, via] in self._also

    def _to_json(self) -> dict[str, Any]:
        out = {f.name: getattr(self, f.name) for f in dataclasses.fields(self)}
        if self.topic is None:
            # Version 0.1 does not know it, and would leave the whole list aside.
            del out["topic"]
        return out

    @classmethod
    def _from_json(cls, v: Any) -> "Request":
        return _json.from_json(cls, v)


def everything(files: Files, lasts: float) -> list[Request]:
    """The list belongs to the window that is open: opening one starts it empty."""
    if not files.window_open():
        return []
    now = time.time()
    # A clock that went back does not make a permission last longer.
    return [r for r in files.requests() if r.answer != "accepted" or 0 <= now - r._answered_at <= lasts]


def valid(files: Files, lasts: float) -> list[Request]:
    return [r for r in everything(files, lasts) if not r._is_block()]


def tidy(files: Files, lasts: float) -> list[Request]:
    """The same, and what ran out is gone for good. Called with the lock held."""
    found = everything(files, lasts)
    if len(files.requests()) != len(found):
        files.save_requests(found)
    return found


def answer(files: Files, lasts: float, id: str, yes: bool) -> None:
    """The person's answer. Called with the lock held."""
    found = tidy(files, lasts)
    r = next((r for r in found if r.id == id and not r._is_block()), None)
    if r is None:
        raise Fail("stale_request", "That request is not there any more.")
    if yes and any(b._blocks(r.action, r.topic) for b in found):
        raise Fail("blocked", "You said that you do not want to be asked about this. Remove that first.")
    r.answer, r._answered_at, r._blocked_by = "accepted" if yes else "rejected", time.time(), None
    files.save_requests(found)


def blocks(files: Files, lasts: float) -> list[tuple[str, str | None]]:
    return [(r.action, r.topic) for r in everything(files, lasts) if r._is_block()]


def block(files: Files, lasts: float, action: str, topic: str | None) -> None:
    """A no to all that this action asks, or only about one topic. Called with the lock held."""
    found, now, id = tidy(files, lasts), time.time(), random_id()
    blocks = [r for r in found if r._is_block()]
    if any((r.action, r.topic) == (action, topic) for r in blocks):
        return
    if len(blocks) >= BLOCKS_MAX:
        raise Fail("too_many_blocks", "Too many things are blocked already. Remove one first.")
    for r in found:
        if r.action == action and topic in (None, r.topic) and r.answer != "rejected":
            r.answer, r._answered_at, r._blocked_by = "rejected", now, id
    text = "The person does not want to be asked about this."
    found.append(Request(id, action, text, None, {}, "", "", "rejected", now, "", "", now, [], None, id, topic))
    files.save_requests(found)


def unblock(files: Files, lasts: float, action: str, topic: str | None) -> None:
    """It can be asked again. It gives no yes. Called with the lock held."""
    found = tidy(files, lasts)
    ids = [r.id for r in found if r._is_block() and (r.action, r.topic) == (action, topic)]
    if not ids:
        raise Fail("no_such_block", "That is not blocked any more.")
    files.save_requests([r for r in found if r._blocked_by not in ids])


@dataclasses.dataclass
class Gate:
    """Lets one call through, if the person said so. It exists only while the lock is held."""

    files: Files
    lasts: float
    max_requests: int
    max_reason: int
    action: str
    args: dict[str, Any]
    shown: dict[str, Any]
    reason: str
    by: str
    via: str
    at_once: bool
    """Spend a yes as soon as it is used: what follows cannot be taken back."""
    asked: Callable[[], str]
    """What to tell the assistant once the person has something to answer."""
    app: str
    chat: "Asking | None" = None
    """If this call can ask in the chat when no window is open."""
    used: list[str] = dataclasses.field(default_factory=list)
    allowed: bool = False
    """The person said yes to something in this call."""
    yes_in: str | None = None
    """Where the last yes came from: `app` or `chat`."""
    refused: Fail | None = None
    over: bool = False
    thread: int = dataclasses.field(default_factory=threading.get_ident)

    def request(self, show: Show, says: list[str] | None = None) -> None:
        """`says` is all that is in the details, in sentences."""
        try:
            self._request(show, says)
        except Fail as e:
            self.refused = e
            raise

    def answer(self, show: Show) -> Answer:
        """The same for code that goes on without a yes."""
        try:
            self._request(show, None)
        except Fail as e:
            if e.code == "needs_person":
                return "pending"
            if e.code == "rejected_by_person":
                return "rejected"
            self.refused = e
            raise
        return "accepted"

    def _request(self, show: Show, says: list[str] | None) -> None:
        if self.over or threading.get_ident() != self.thread:
            raise Fail("invalid_setup", "Ask before the action ends, and not from another thread.")
        if not isinstance(show.summary, str):
            raise Fail("invalid_setup", "What the person sees has to start with a text.")
        if show.topic is not None and not isinstance(show.topic, str):
            raise Fail("invalid_setup", "What it is about, `topic`, has to be a text.")
        topic = None if show.topic is None else visible(show.topic)
        if self.at_once and self.allowed:
            # The first yes is already spent, so a second question could never be answered in time.
            raise Fail("invalid_setup", "An action outside the state can ask only once. Put everything in one.")
        # Without a window, the only other place to ask is the chat.
        in_chat = not self.files.window_open()
        if in_chat and (self.chat is None or show.only_in_app):
            raise Fail(
                "window_closed",
                "Nothing was done. Only the person can allow this, and the app's window is closed. Ask them to open "
                "it, and call again.",
            )
        details = _json.to_json(show.details)
        new = Request(
            random_id(), self.action, show.summary, details, self.shown, clip(self.reason, self.max_reason), self.by, "pending",
            time.time(), self.via, "", _says=says, topic=topic,
        )  # fmt: skip
        if in_chat:
            assert self.chat is not None
            self.chat.request(self.app, self.args, new)
            self.allowed, self.yes_in = True, "chat"
            return
        new._mark = mark = _json.mark(self.files.key, [self.action, self.args, show.summary, details])
        found = tidy(self.files, self.lasts)
        # Before any yes: this no is the last word.
        if any(r._blocks(self.action, topic) for r in found):
            raise Fail("rejected_by_person", NOT_TAKEN)
        for r in found:
            if r._is_block() or r._mark != mark or r.action != self.action or r.summary != show.summary or r.topic != topic:
                continue
            if not _json.same([r.details, r.args], [details, self.shown]):
                continue
            if r.answer == "rejected":
                raise Fail("rejected_by_person", NOT_TAKEN)
            if r.answer == "accepted":
                self.allowed, self.yes_in = True, "app"
                if r.id not in self.used:
                    self.used.append(r.id)
                    if self.at_once:
                        self.spend()
                return
            if not r._is_by(self.by, self.via) and len(r._also) < ALSO_MAX:
                # So that `wait` tells them too, and the person sees who else asked.
                r._also.append([self.by, self.via])
                self.files.save_requests(found)
            raise Fail("needs_person", self.asked())
        if sum(r.answer == "pending" for r in found) >= self.max_requests:
            raise Fail("too_many_requests", "Too many things are already waiting for the person.")
        found.append(new)
        self.files.save_requests(found)
        raise Fail("needs_person", self.asked())

    def spend(self) -> None:
        """Written before the change itself: if the program is cut in between, the person is asked again, and
        nothing runs twice."""
        used, self.used = self.used, []
        if used:
            self.files.save_requests([r for r in self.files.requests() if r.id not in used])
