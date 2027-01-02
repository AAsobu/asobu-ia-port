"""Calls for a window that keeps its data only in memory: the program that an assistant starts leaves each one in a
file, and the window does it and leaves the answer in another. `docs/other-languages/mailbox.md`, in the repository, says
how those files are: keep both the same."""

import contextlib
import os
import stat
import threading
import time
from collections.abc import Callable
from pathlib import Path
from typing import TYPE_CHECKING, Any

from . import _json
from ._fail import Fail, Said
from ._files import Files, Lock, _insist, _is_id, _try_lock, random_id, read, write_whole
from ._text import clip

if TYPE_CHECKING:
    from ._action import Action
    from ._port import Caller, Port

VERSION = 1
TURN = 0.01
"""`serve` leaves the rest for the next time after this long, so that the window keeps drawing."""
KEPT = 600
"""An answer that nobody collected is gone after this."""
ENDINGS = ("call", "taken", "gone", "answer", "lock", "tmp")
INSIST = 100
LETTER_MAX, ANSWER_MAX, CALLS_MAX = 8 << 20, 64 << 20, 1000
NO_NAME = "(no name)"
FOR_READING = "It was done, but the answer cannot be read."


def _closed() -> Fail:
    return Fail(
        "window_closed",
        "Nothing was done. This app keeps its data in its window, and it is closed. Ask the person to open it.",
    )


def _cut() -> Fail:
    return Fail(
        "window_cut",
        "The window was cut while it was doing this. What it kept in memory is gone. If the action did something outside "
        "the app, it may have happened: check before repeating it.",
    )


def _running(id: str) -> Fail:
    return Said(
        "still_running",
        "It started and it has not finished. Do not call it again: ask for its answer later with `result` and the id "
        f"{id}.",
    )


class Box:
    """The files. Only those named with an id and one of `ENDINGS` are ours: anything else is left alone."""

    def __init__(self, files: Files):
        self.files, self.folder = files, files.folder / "calls"
        self.folder.mkdir(mode=0o700, exist_ok=True)
        s = os.lstat(self.folder)
        # A link or a junction would take us, and what we delete, to another place.
        links = (getattr(stat, "IO_REPARSE_TAG_SYMLINK", -1), getattr(stat, "IO_REPARSE_TAG_MOUNT_POINT", -1))
        if stat.S_ISLNK(s.st_mode) or getattr(s, "st_reparse_tag", 0) in links:
            raise Fail("io_error", "The folder `calls` of the port is a link to another place, so it is not used.")

    def path(self, id: str, end: str) -> Path:
        assert _is_id(id) and end in ENDINGS
        return self.folder / f"{id}.{end}"

    def there(self, id: str, end: str) -> bool | None:
        """None: it cannot be known now."""
        try:
            os.lstat(self.path(id, end))
            return True
        except FileNotFoundError:
            return False
        except OSError:
            return None

    def all(self) -> list[tuple[str, str]]:
        out = []
        with os.scandir(self.folder) as found:
            for e in found:
                id, _, end = e.name.partition(".")
                if _is_id(id) and end in ENDINGS and e.is_file(follow_symlinks=False):
                    out.append((id, end))
        return out

    def get(self, id: str, end: str, most: int, times: int = INSIST) -> bytes | None:
        """None if it is not there."""

        def get() -> bytes:
            fd = os.open(self.path(id, end), os.O_RDONLY | getattr(os, "O_BINARY", 0) | getattr(os, "O_NOFOLLOW", 0))
            with os.fdopen(fd, "rb") as f:
                data = f.read(most + 1)
            if len(data) > most:
                raise ValueError("too long")
            return data

        try:
            return _insist(get, times)
        except FileNotFoundError:
            return None

    def put(self, id: str, end: str, data: bytes, times: int = INSIST) -> None:
        write_whole(self.path(id, end), data, sure=False, beside=self.path(id, "tmp"), times=times)

    def move(self, id: str, end: str, times: int = INSIST) -> bool:
        """Only one of the two sides gets to move a call: the window to do it, or whoever made it to take it back.
        False: the other one was first."""
        try:
            _insist(lambda: os.rename(self.path(id, "call"), self.path(id, end)), times)
            return True
        except FileNotFoundError:
            return False

    def take_back(self, id: str) -> bool:
        """Only True means that nobody will do it."""
        try:
            done = self.move(id, "gone")
        except OSError:
            return False
        if done:
            self.discard(id, "gone")
        return done

    def discard(self, id: str, *ends: str, times: int = INSIST) -> None:
        for end in ends:
            # Whatever cannot be deleted now is deleted by the next window.
            with contextlib.suppress(OSError):
                _insist(lambda: os.remove(self.path(id, end)), times)

    def waited_for(self, id: str) -> bool | None:
        """Whether the one that made this call is still there. None: it cannot be known now."""
        try:
            fd = os.open(self.path(id, "lock"), os.O_RDWR | getattr(os, "O_NOFOLLOW", 0))
        except FileNotFoundError:
            return False
        except OSError:
            return None
        try:
            return not _try_lock(fd, True)
        except OSError:
            return None
        finally:
            os.close(fd)

    def sweep(self, everything: bool) -> None:
        """Takes away what nobody will come for."""
        for id, end in self.all():
            if self.waited_for(id) is not False:
                continue
            with contextlib.suppress(OSError):
                if everything or time.time() - os.lstat(self.path(id, end)).st_mtime > KEPT:
                    self.discard(id, end, times=1)

    # ---- which window is open

    def window(self) -> str | None:
        """The window that is open now. Fails if there is one and it is not known which."""
        if not self.files.window_open():
            return None
        data = read(self.files.folder / "window.json")
        if data is None:
            # It is only opening.
            raise _closed()
        id = _object(data).get("id")
        if not isinstance(id, str):
            # The window puts it right when it serves.
            raise Fail(
                "window_not_answering",
                "Nothing was done. The app's window is open, but not ready. Try again in a moment.",
            )
        return id

    def window_lost(self, id: str) -> bool:
        """Only for the window: whether that file does not say its id. What another version wrote is left alone."""
        v = _object(read(self.files.folder / "window.json") or b"")
        n = v.get("version")
        other = isinstance(n, int) and not isinstance(n, bool) and n != VERSION
        return not other and v.get("id") != id

    def keep_window(self, id: str) -> None:
        if self.window_lost(id):
            self.say_window(id)

    def say_window(self, id: str) -> None:
        write_whole(self.files.folder / "window.json", _json.dumps({"version": VERSION, "id": id}).encode(), sure=False)


def _object(data: bytes) -> dict[str, Any]:
    try:
        v = _json.loads(data)
    except ValueError:
        return {}
    return v if isinstance(v, dict) else {}


# ---- the window's end


class Server:
    """Made with the lock of the window held."""

    def __init__(self, port: "Port[Any]"):
        self.port, self.box, self.id = port, port._box, random_id()
        self.box.sweep(True)
        self.box.say_window(self.id)
        self.late: list[tuple[str, bytes]] = []
        """Answers that could not be written yet. What they answer is already done."""
        self.swept = self.looked = time.monotonic()
        self.open, self.busy = True, threading.Lock()

    def stop(self) -> None:
        self.open = False
        # There is no next time.
        self._deliver(INSIST)
        with contextlib.suppress(OSError):
            self.box.sweep(True)

    def _deliver(self, times: int) -> None:
        left = []
        for id, data in self.late:
            try:
                self.box.put(id, "answer", data, times)
            except OSError:
                left.append((id, data))
            else:
                self.box.discard(id, "taken", times=times)
        self.late = left

    def serve(self) -> int:
        if not self.open or not self.busy.acquire(blocking=False):
            # An action that shows a dialog makes the window go on, and it can get here again.
            return 0
        try:
            return self._serve()
        finally:
            self.busy.release()

    def _serve(self) -> int:
        box, start = self.box, time.monotonic()
        self._deliver(1)
        with contextlib.suppress(OSError):
            if start - self.swept > 60:
                self.swept = start
                box.sweep(False)
            if start - self.looked > 1:
                self.looked = start
                box.keep_window(self.id)
        try:
            found = box.all()
        except OSError:
            # Next time. Somebody can have deleted the folder, which is usually empty.
            with contextlib.suppress(OSError):
                box.folder.mkdir(mode=0o700)
            return 0
        calls = []
        for id, end in found:
            if end == "call":
                with contextlib.suppress(OSError):
                    calls.append((os.lstat(box.path(id, end)).st_mtime_ns, id))
        done = 0
        for _, id in sorted(calls):
            if done and time.monotonic() - start > TURN:
                break
            waited = box.waited_for(id)
            if waited is False:
                # Whoever asked is gone: nobody would know that it was done.
                box.discard(id, "call", "lock", times=1)
            if not waited:
                continue
            try:
                if not box.move(id, "taken", 1):
                    continue
            except OSError:
                # Another program can have the file open for an instant. Then it is not done: next time.
                continue
            done += 1
            out = {
                "ok": False,
                "error": {
                    "code": "action_failed",
                    "message": "The app failed while doing this. Its data is as it was before. If the action did "
                    "something outside the app, it may have happened: check before repeating it.",
                },
            }
            try:
                out = self._attend(id)
            finally:
                # Also if the program is being closed in the middle.
                self.late.append((id, _written(out)))
                self._deliver(1)
                if not self.open:
                    # The action closed the window, or it was closed meanwhile. Nobody else will take this away.
                    with contextlib.suppress(OSError):
                        box.sweep(True)
            if not self.open:
                break
        return done

    def _attend(self, id: str) -> dict[str, Any]:
        from ._port import Caller, failed

        unread = Fail("io_error", "The call could not be read, and nothing was done.")
        try:
            v = _json.loads(self.box.get(id, "taken", LETTER_MAX) or b"")
        except (OSError, ValueError):
            return failed(unread)
        if not isinstance(v, dict) or type(v.get("version")) is not int:
            return failed(unread)
        if v["version"] != VERSION:
            return failed(Fail("other_version", "Nothing was done. The window is from another version of this app."))
        kinds = {"window": str, "kind": str, "via": str, "read_only": bool, "action": str, "args": dict}
        name = v.get("name")
        if any(not isinstance(v.get(k), kind) for k, kind in kinds.items()) or not isinstance(name, str | None):
            return failed(unread)
        if v["window"] != self.id:
            return failed(_closed())
        who = Caller(clip(name or "", 40) or NO_NAME, clip(v["via"], 40), v["read_only"], waits=True)
        if v["kind"] == "call":
            return self.port._answer(who, v["action"], v["args"])
        if v["kind"] != "look":
            return failed(Fail("other_version", "Nothing was done."))
        try:
            look = self.port._see(who)
        except Exception as e:
            return self.port._failure("status", e)
        out = {"ok": True, "data": look.status, "mark": look.mark, "answered": look.answered, "pending": look.pending}
        return out | {"revision": look.revision}

    def on_call(self, wake: Callable[[], Any]) -> None:
        def watch() -> None:
            looked = 0.0
            while self.open:
                need = bool(self.late)
                with contextlib.suppress(OSError):
                    need = need or any(end == "call" for _, end in self.box.all())
                    if time.monotonic() - looked > 1:
                        # Without that file no call gets here, so nothing else would wake the window.
                        looked = time.monotonic()
                        need = need or self.box.window_lost(self.id)
                if need and self.open:
                    wake()
                time.sleep(0.02)

        threading.Thread(target=watch, name="ia-port calls", daemon=True).start()


def _written(out: dict[str, Any]) -> bytes:
    """Whatever the answer has, there is one: without it the window would stop, and nobody would know what was done."""
    from ._port import failed

    try:
        return _json.dumps(out).encode()
    except (ValueError, TypeError, RecursionError):
        why = "It was done, but its answer cannot be written. Look before repeating it, and tell the person."
        return _json.dumps(failed(Fail("action_failed", why))).encode()


# ---- the assistant's end


def relay(
    port: "Port[Any]", who: "Caller", a: "Action", args: dict[str, Any], there: list[bool]
) -> tuple[Any, str | None, str | None]:
    """Has the window do it. What would be refused anyway was refused before, so it does not go through the disk."""
    secret = next((p.name for p in a.params if p.more.secret and p.name in args), None)
    if secret is not None and not port._secrets_in_calls:
        raise Fail(
            "secret_not_carried",
            f"Nothing was done. `{secret}` is a secret, and it would go through the disk on its way to the window. Ask the "
            "person to put it in the app.",
        )
    try:
        v = _post(port, who, "call", a.name, args)
    except Fail as e:
        if e.code == "window_closed" and a.included == "status":
            return closed_status(port), None, None
        # It is still at it, and notes it at the end.
        there.append(e.code == "still_running")
        raise
    try:
        out = _open(v)
    except Fail as e:
        # A window can answer that it was for the one before.
        there.append(e.code not in ("window_closed", "io_error"))
        raise
    there.append(True)
    return out


def look(port: "Port[Any]", who: "Caller") -> tuple[dict[str, Any], str | None, str | None, list[Any], bool]:
    """What `status` says, for `wait` and `follow`: the data, the revision, the mark, what was answered to this assistant
    and whether something of it waits. The mark is None if the window is closed."""
    try:
        v = _post(port, who, "look", port._said["status"], {})
        # A window that has just opened can answer what was for the one before.
        data, revision, _ = _open(v)
    except Fail as e:
        if e.code != "window_closed":
            raise
        return closed_status(port), None, None, [], False
    mark, answered = v.get("mark"), v.get("answered", [])
    if not isinstance(data, dict) or not isinstance(mark, str) or not isinstance(answered, list):
        raise _strange()
    return data, revision, mark, answered, v.get("pending") is True


def closed_status(port: "Port[Any]") -> dict[str, Any]:
    e = _closed()
    return {
        "app": {"name": port.name, "version": port.version},
        "phase": "closed",
        "can_now": {"read": False, "change": False},
        "window_open": False,
        "waiting_for_person": 0,
        "data": None,
        "cannot_change_because": {"code": e.code, "message": e.message},
    }


def _post(port: "Port[Any]", who: "Caller", kind: str, action: str, args: dict[str, Any]) -> dict[str, Any]:
    box = port._box
    window = box.window()
    if window is None:
        # What a window that was cut left there does not stay until the next one.
        with contextlib.suppress(OSError):
            box.sweep(False)
        raise _closed()
    if sum(end == "call" for _, end in box.all()) >= CALLS_MAX:
        raise Fail("busy", "Nothing was done. Too many calls are waiting for the window. Try again later.")
    name = None if who.by == NO_NAME else who.by
    letter = {"version": VERSION, "window": window, "kind": kind, "name": name, "via": who.via}
    letter |= {"read_only": who.read_only, "action": action, "args": args}
    data = _json.dumps(letter).encode()
    if len(data) > LETTER_MAX:
        raise Fail("invalid_argument", "Nothing was done. The arguments are too long to be sent to the window.")
    id = random_id()
    # The lock says that somebody is waiting for the answer.
    lock: Lock = box.files._wait_lock(f"calls/{id}.lock", 1)
    try:
        try:
            box.put(id, "call", data)
        except OSError:
            box.discard(id, "tmp")
            raise
        return _answer(port, box, id, window)
    finally:
        # Whatever happens, nothing is left waiting.
        box.take_back(id)
        lock.close()
        box.discard(id, "lock")


def _answer(port: "Port[Any]", box: Box, id: str, window: str) -> dict[str, Any]:
    """Waits until there is an answer, the window closes or the time is over."""
    start = looked = time.monotonic()
    taken: float | None = None
    while True:
        if (v := _collect(box, id)) is not None:
            return v
        now = time.monotonic()
        # What cannot be read now is not known yet: it goes on until the time is over.
        if taken is None and box.there(id, "call") is False:
            taken = now
        if now - looked >= 0.2:
            looked = now
            same = True
            with contextlib.suppress(OSError, Fail):
                same = box.window() == window
            if not same:
                # Another window does not do it: if it finds it first, it refuses it.
                if box.take_back(id) or box.there(id, "call"):
                    raise _closed()
                # It may have answered just before closing.
                if (v := _collect(box, id)) is not None:
                    return v
                box.discard(id, "taken")
                raise _cut()
        if taken is not None:
            if now - taken >= port._call_lasts:
                raise _running(id)
        elif now - start >= port._window_answers:
            if box.take_back(id):
                raise Fail(
                    "window_not_answering",
                    "Nothing was done. The app's window is open, but it is not answering. Try again later, or tell the "
                    "person.",
                )
            if now - start >= port._window_answers + port._call_lasts:
                raise Said(
                    "not_known",
                    "Another program has the file of this call open, so it is not known whether it will be done. Look "
                    f"before repeating it, or ask for its answer later with `result` and the id {id}.",
                )
        time.sleep(0.005 if now - start < 1 else 0.025)


def _collect(box: Box, id: str) -> dict[str, Any] | None:
    """Takes the answer, once. None: it is not there, or it cannot be read now."""
    try:
        data = box.get(id, "answer", ANSWER_MAX)
    except OSError:
        return None
    except ValueError:
        data = b""
    if data is None:
        return None
    box.discard(id, "answer")
    v = _object(data)
    if not v:
        raise Fail("io_error", FOR_READING)
    return v


def result(port: "Port[Any]", id: str) -> tuple[Any, str | None, str | None]:
    """What came out of a call that was still running."""
    box = port._box
    if not _is_id(id):
        raise _no_such_call()
    if (v := _collect(box, id)) is not None:
        return _open(v)
    try:
        data = box.get(id, "taken", LETTER_MAX)
    except ValueError:
        data = b""
    if data is None:
        # It may have ended between the two looks, or somebody has it open.
        there = box.there(id, "answer") is not False
        if (v := _collect(box, id)) is not None:
            return _open(v)
        raise _running(id) if there else _no_such_call()
    of, known = _object(data).get("window"), True
    window = None
    try:
        window = box.window()
    except (OSError, Fail):
        known = False
    if not known or (window is not None and not isinstance(of, str)):
        # The call or the window cannot be read, so nothing is said about what was done.
        raise Said(
            "not_known",
            "It started, and it is not known now whether it has finished. Do not call it again: ask later with `result` "
            f"and the id {id}.",
        )
    if window is not None and window == of:
        raise _running(id)
    # It may have answered just before closing.
    if (v := _collect(box, id)) is not None:
        return _open(v)
    box.discard(id, "taken")
    raise _cut()


def _no_such_call() -> Fail:
    return Fail(
        "no_such_call",
        "There is no answer with that id. It can be read once, during ten minutes, while the window stays open.",
    )


def _strange() -> Fail:
    return Fail("io_error", "The answer of the window cannot be understood.")


def _open(v: dict[str, Any]) -> tuple[Any, str | None, str | None]:
    """The answer as the window wrote it: the data, the revision and the warning."""
    if v.get("ok") is True:
        return v.get("data"), v.get("revision"), v.get("warning")
    error = v.get("error")
    if isinstance(error, dict) and isinstance(error.get("code"), str) and isinstance(error.get("message"), str):
        raise Fail(error["code"], error["message"])
    raise _strange()
