"""The port's own files: requests, undo, history and the locks, in one folder that all the processes of the app
share. What cannot be read must never end up giving a permission."""

import contextlib
import os
import secrets
import stat
import sys
import time
import weakref
from collections.abc import Callable
from pathlib import Path
from typing import Any, TypeVar

from . import _json
from ._fail import Fail

T = TypeVar("T")

VERSION = 1001
"""The first number in the file `key`, in every language. Each one has its own, so that none uses the folder of
another. Change it when this version could misread something of the one before."""
HISTORY_MAX = 2 << 20
PERMITTED_MAX = 1000


def random_id() -> str:
    return secrets.token_hex(16)


def _is_id(s: str) -> bool:
    return len(s) == 32 and all(c in "0123456789abcdef" for c in s)


# ---- locks: the system lets go of them if the program is cut

if sys.platform == "win32":
    import ctypes
    import msvcrt
    from ctypes import wintypes

    class _Overlapped(ctypes.Structure):
        _fields_ = [
            ("Internal", ctypes.c_size_t),
            ("InternalHigh", ctypes.c_size_t),
            ("Offset", wintypes.DWORD),
            ("OffsetHigh", wintypes.DWORD),
            ("hEvent", wintypes.HANDLE),
        ]

    _kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    _lock_file = _kernel.LockFileEx
    _lock_file.argtypes = [wintypes.HANDLE] + [wintypes.DWORD] * 4 + [ctypes.POINTER(_Overlapped)]
    _lock_file.restype = wintypes.BOOL

    def _try_lock(fd: int, shared: bool) -> bool:
        # 1: fail at once. 2: only for one. `msvcrt.locking` cannot share it, and looking would look like holding.
        flags = 1 if shared else 3
        if _lock_file(msvcrt.get_osfhandle(fd), flags, 0, 1, 0, ctypes.byref(_Overlapped())):
            return True
        error = ctypes.get_last_error()
        if error in (33, 997):
            return False
        raise ctypes.WinError(error)

else:
    import fcntl

    def _try_lock(fd: int, shared: bool) -> bool:
        try:
            fcntl.flock(fd, (fcntl.LOCK_SH if shared else fcntl.LOCK_EX) | fcntl.LOCK_NB)
            return True
        except BlockingIOError:
            return False


_held: "weakref.WeakSet[Lock]" = weakref.WeakSet()


class Lock:
    """Held until it is closed. An empty file of its own, because on Windows a locked file cannot be read."""

    def __init__(self, fd: int):
        self._fd: int | None = fd
        _held.add(self)

    def close(self, *, here: bool = False) -> None:
        fd, self._fd = self._fd, None
        if fd is not None:
            if sys.platform != "win32" and not here:
                # Not only closed: a process forked from this one could have it too.
                fcntl.flock(fd, fcntl.LOCK_UN)
            os.close(fd)

    def __enter__(self) -> "Lock":
        return self

    def __exit__(self, *_: object) -> None:
        self.close()


def _after_fork() -> None:
    """A fork gets a copy of each lock, and would hold it after this process ends."""
    for lock in list(_held):
        lock.close(here=True)


if hasattr(os, "register_at_fork"):
    os.register_at_fork(after_in_child=_after_fork)

# ---- files


def _insist(f: Callable[[], T], times: int = 100) -> T:
    """While another process has a file open, or an antivirus, Windows can refuse it for an instant."""
    if sys.platform == "win32":
        for _ in range(times - 1):
            try:
                return f()
            except PermissionError:
                time.sleep(0.01)
    return f()


def read(path: Path) -> bytes | None:
    try:
        return _insist(path.read_bytes)
    except FileNotFoundError:
        return None


def write_whole(
    path: Path,
    data: bytes,
    *,
    sure: bool = True,
    end: str = ".tmp",
    beside: Path | None = None,
    new: int = 0o600,
    mode: int | None = None,
    times: int = 100,
) -> None:
    """Writes beside the file and puts it in its place, so a cut never leaves half a file. `sure` also waits for
    the disk, in case the power goes. `mode` is who can read it, if it was already there; if not, `new`."""
    beside = beside or path.with_name(path.name + end)
    flags = os.O_WRONLY | os.O_CREAT | os.O_TRUNC | getattr(os, "O_BINARY", 0)
    fd = _insist(lambda: os.open(beside, flags, new), times)
    try:
        with os.fdopen(fd, "wb") as f:
            if mode is not None and sys.platform != "win32":
                os.fchmod(fd, mode)
            f.write(data)
            f.flush()
            if sure:
                os.fsync(f.fileno())
        _insist(lambda: os.replace(beside, path), times)
    except OSError:
        with contextlib.suppress(OSError):
            os.remove(beside)
        raise


def write_theirs(path: Path, data: bytes) -> None:
    """The same for a file of the app: it can be a link to where it really is, and who can read it stays."""
    if path.is_symlink():
        path = Path(os.path.realpath(path))
    mode = None
    try:
        mode = stat.S_IMODE(path.stat().st_mode)
    except FileNotFoundError:
        path.parent.mkdir(parents=True, exist_ok=True)
    write_whole(path, data, end=".ia-port.tmp", new=0o666 if mode is None else 0o600, mode=mode)


class Files:
    def __init__(self, folder: Path, in_memory: bool = False):
        self.folder = folder
        self._lists: dict[str, bytes] | None = {} if in_memory else None
        """Where the lists are if the app keeps its data in memory: they have parts of it."""
        self._saves = 0
        key = self._read_key()
        folder.mkdir(parents=True, exist_ok=True, mode=0o700)
        if key is None:
            with self._wait_lock("state.lock", 5):
                key = self._read_key()
                if key is None:
                    # With another key no request that is there matches, so none is a yes.
                    old = read(folder / "key")
                    if old is not None:
                        self._put_aside("key", old)
                    key = random_id()
                    write_whole(folder / "key", f"{VERSION} {key}".encode())
        self.key = key

    def _read_key(self) -> str | None:
        """None if there is no good one. If another version wrote it, nothing in the folder is read nor written."""
        data = read(self.folder / "key")
        if data is None:
            return None
        first, _, key = data.decode("utf-8", "replace").partition(" ")
        if first == str(VERSION):
            return key if _is_id(key) else None
        if _is_id(first) or first.lstrip("+-").isdecimal():
            raise Fail(
                "other_version",
                "The port's folder was written by another version of this app. Nothing was done, and nothing in it was "
                "used or changed. Use that version. If you do not need its undo and history, close the app and remove "
                "that folder: the app's own data is not there.",
            )
        return None

    # ---- locks

    def _open(self, name: str) -> int:
        return _insist(lambda: os.open(self.folder / name, os.O_RDWR | os.O_CREAT, 0o600))

    def _wait_lock(self, name: str, seconds: float) -> Lock:
        fd, end = self._open(name), time.monotonic() + seconds
        try:
            while not _try_lock(fd, False):
                if time.monotonic() >= end:
                    raise Fail("busy", "Somebody else is changing this right now. Try again in a few seconds.")
                time.sleep(0.015)
        except BaseException:
            os.close(fd)
            raise
        return Lock(fd)

    def lock(self) -> Lock:
        """One change at a time, in any process. Taking it twice in a row fails with `busy`."""
        # With the data in memory only the window comes here, and it cannot stop.
        lock = self._wait_lock("state.lock", 5 if self._lists is None else 0.1)
        try:
            # Another program may have taken the folder while this one was open, or somebody removed it.
            if self._read_key() != self.key:
                raise Fail("busy", "The port's folder is not the one it was. Start this program again.")
        except BaseException:
            lock.close()
            raise
        return lock

    def window(self) -> Lock:
        """Held by the window while it is open. Take `lock` first, unless the lists are in memory."""
        try:
            return self._wait_lock("window.lock", 0.5)
        except Fail as e:
            if e.code != "busy":
                raise
            raise Fail("window_open", "Another window of this app is already open.") from None

    def window_open(self) -> bool:
        fd = self._open("window.lock")
        try:
            return not _try_lock(fd, True)
        finally:
            os.close(fd)

    # ---- lists

    def _put_aside(self, name: str, data: bytes) -> None:
        """Keeps what cannot be understood, the last one of each name."""
        path = self.folder / f"{name}.damaged"
        if read(path) != data:
            write_whole(path, data)

    def forget(self) -> None:
        """For a window that opens: what there was in memory was about another one."""
        if self._lists is not None:
            self._lists, self._saves = {}, self._saves + 1

    def _get(self, name: str, on_disk: bool = False) -> bytes | None:
        return read(self.folder / f"{name}.json") if self._lists is None or on_disk else self._lists.get(name)

    def _list(self, name: str, one: Callable[[Any], T], on_disk: bool = False) -> list[T] | None:
        """None if it cannot be understood. Then no permission comes out of it."""
        data = self._get(name, on_disk)
        if data is None:
            return []
        try:
            found = _json.loads(data)
            if not isinstance(found, list):
                raise ValueError("not a list")
            return [one(x) for x in found]
        except (ValueError, KeyError, TypeError, AttributeError):
            self._put_aside(f"{name}.json", data)
            return None

    def _save(self, name: str, found: list[Any]) -> None:
        data = _json.dumps(found).encode()
        if self._lists is None:
            write_whole(self.folder / f"{name}.json", data)
        else:
            self._lists[name], self._saves = data, self._saves + 1

    def requests(self) -> list[Any]:
        from ._requests import Request

        return self._list("requests", Request._from_json) or []

    def save_requests(self, found: list[Any]) -> None:
        self._save("requests", [r._to_json() for r in found])

    def undo(self) -> list[Any]:
        from ._undo import Undo

        return self._list("undo", Undo.from_json) or []

    def save_undo(self, found: list[Any]) -> None:
        self._note_permitted()
        self._save("undo", [u.to_json() for u in found])

    def permitted(self) -> list[list[str]]:
        """Every field that was ever changed with a permission. Undo looks here, because its own list forgets. An
        empty path stands for all of them: too many to list, or a list that was lost or cannot be read."""

        def path(p: Any) -> list[str]:
            if not isinstance(p, list) or not all(isinstance(k, str) for k in p):
                raise ValueError("not a path")
            return p

        if self._get("permitted") is None:
            from ._undo import Undo

            return [] if self._list("undo", Undo.from_json) == [] else [[]]
        found = self._list("permitted", path)
        return [[]] if found is None else found

    def _note_permitted(self) -> None:
        # From the first change on there is always a list: so not being there means that it was lost.
        if self._get("permitted") is None:
            self._save("permitted", self.permitted())

    def add_permitted(self, paths: list[list[str]]) -> None:
        self._note_permitted()
        found = self.permitted()
        new = [p for p in paths if not any(p[: len(q)] == q for q in found)]
        if new:
            found += new
            self._save("permitted", found if len(found) <= PERMITTED_MAX else [[]])

    # ---- history

    def log(self, entry: dict[str, Any]) -> None:
        """Called with the lock held."""
        path = self.folder / "history.jsonl"
        if path.exists() and path.stat().st_size > HISTORY_MAX:
            _insist(lambda: os.replace(path, self.folder / "history.old.jsonl"))
        flags = os.O_RDWR | os.O_CREAT | os.O_APPEND | getattr(os, "O_BINARY", 0)
        with os.fdopen(_insist(lambda: os.open(path, flags, 0o600)), "r+b", buffering=0) as f:
            line = _json.dumps(entry).encode() + b"\n"
            if f.seek(0, os.SEEK_END) > 0:
                f.seek(-1, os.SEEK_END)
                if f.read(1) != b"\n":
                    # The last one was cut: this one does not go on in its line.
                    line = b"\n" + line
            f.write(line)

    def history(self, most: int) -> list[dict[str, Any]]:
        out = []
        for name in ("history.old.jsonl", "history.jsonl"):
            for line in (read(self.folder / name) or b"").splitlines():
                try:
                    entry = _json.loads(line)
                except ValueError:
                    continue
                if isinstance(entry, dict):
                    out.append(entry)
        return out[-most:] if most > 0 else []

    # ---- who is there, and what they called: only to show it. Always on the disk, because it has no data of the app, and
    # the program of an assistant also notes what did not get to the window.

    def activity(self) -> list[dict[str, Any]]:
        kinds = {"at": (int, float), "by": str, "via": str, "action": str, "error": (str, type(None)), "times": int}
        return self._list("activity", lambda v: _with(kinds, v), on_disk=True) or []

    def log_activity(self, new: dict[str, Any], keep: int) -> None:
        """Repeating the same call only counts it, so that one that asks all the time does not push out the rest."""
        if keep <= 0:
            return
        with self._wait_lock("activity.lock", 1 if self._lists is None else 0.05):
            found = self.activity()
            if found and all(found[-1][k] == new[k] for k in ("by", "via", "action", "error")):
                found[-1] |= {"at": new["at"], "times": found[-1]["times"] + 1}
            else:
                found.append(new | {"times": 1})
            write_whole(self.folder / "activity.json", _json.dumps(found[-keep:]).encode(), sure=False)

    def connect(self, read_only: bool) -> "Presence":
        # An app without a window never looks at them, and what cut programs left would stay there.
        self.connections()
        return Presence(self, read_only)

    def connections(self) -> list[dict[str, Any]]:
        """Who is connected now, oldest first. What was left by programs that were cut is cleaned up: only names of our
        own, one by one."""
        out, folder = [], self.folder / "connections"
        try:
            names = sorted(os.listdir(folder))
        except FileNotFoundError:
            return []
        for name in names:
            id, _, end = name.partition(".")
            path, data = folder / name, folder / f"{id}.json"
            if not _is_id(id) or end not in ("json", "lock", "json.tmp"):
                continue
            with contextlib.suppress(OSError):
                if end != "json" and (data.exists() or time.time() - path.stat().st_mtime < 60):
                    # Of one that is starting, or it goes with its data.
                    continue
                # The data is written after taking the lock, so data without a held lock is a leftover.
                if not self._is_held(folder / f"{id}.lock"):
                    for old in (path, folder / f"{id}.lock"):
                        with contextlib.suppress(FileNotFoundError):
                            os.remove(old)
                elif end == "json":
                    with contextlib.suppress(ValueError):
                        kinds = {"name": str, "read_only": bool, "since": (int, float)}
                        out.append(_with(kinds, _json.loads(read(path) or b"")))
        return sorted(out, key=lambda c: (c["since"], c["name"]))

    def _is_held(self, path: Path) -> bool:
        try:
            fd = os.open(path, os.O_RDWR)
        except FileNotFoundError:
            return False
        try:
            return not _try_lock(fd, True)
        finally:
            os.close(fd)

    # ---- to know that something changed

    def touch(self) -> None:
        write_whole(self.folder / "last_change", random_id().encode(), sure=False)

    def note_opened(self) -> None:
        """Another text each time that a window opens."""
        write_whole(self.folder / "opened", random_id().encode(), sure=False)

    def opened(self) -> str:
        return (read(self.folder / "opened") or b"").decode("utf-8", "replace")

    def stamps(self) -> list[tuple[int, int] | None]:
        out: list[tuple[int, int] | None] = [(0, self._saves)]
        for name in ("last_change", "requests.json", "undo.json", "history.jsonl", "activity.json", "connections"):
            try:
                s = os.stat(self.folder / name)
                out.append((s.st_mtime_ns, s.st_size))
            except OSError:
                out.append(None)
        return out


class Presence:
    """One live connection. It ends when it is closed, or the program is cut."""

    def __init__(self, files: Files, read_only: bool):
        (files.folder / "connections").mkdir(mode=0o700, exist_ok=True)
        self._path = files.folder / "connections" / f"{random_id()}.json"
        self._lock = files._wait_lock(f"connections/{self._path.stem}.lock", 1)
        self._about = {"name": "", "read_only": read_only, "since": time.time()}
        self._write()

    def _write(self) -> None:
        write_whole(self._path, _json.dumps(self._about).encode(), sure=False)

    def named(self, name: str) -> None:
        if name and name != self._about["name"]:
            self._about["name"] = name
            # Being on the list is only to show it.
            with contextlib.suppress(OSError):
                self._write()

    def close(self) -> None:
        self._lock.close()
        for path in (self._path, self._path.with_suffix(".lock")):
            with contextlib.suppress(OSError):
                os.remove(path)


def _with(kinds: dict[str, Any], v: Any) -> dict[str, Any]:
    """Only these, of these types. What somebody else wrote there is made safe to show."""
    from ._text import visible

    out = {k: v.get(k) for k in kinds} if isinstance(v, dict) else {}
    if not out or not all(isinstance(out[k], kind) for k, kind in kinds.items()):
        raise ValueError("not what it should be")
    return {k: visible(x) if isinstance(x, str) else x for k, x in out.items()}
