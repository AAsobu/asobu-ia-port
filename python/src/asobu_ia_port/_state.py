"""Where the data of the app is. The port reads it again before each change, because another process may have
written it, and gives your code a fresh copy: if anything fails, that copy is thrown away."""

import dataclasses
import os
import sys
import typing
from collections.abc import Callable
from pathlib import Path
from typing import Any, Generic, TypeVar

from . import _files, _json
from ._fail import Fail

T = TypeVar("T")


def data_folder(name: str) -> Path:
    """A folder for the data of an app of this person, made if it is not there. It is the same one whoever starts the
    app, from any folder, and also when it is packed with PyInstaller.

    `C:\\Users\\you\\.name` on Windows, `~/Library/Application Support/name` on macOS, `~/.local/share/name` on Linux.
    """
    if not name or name in (".", "..") or any(c in name for c in '/\\:*?"<>|'):
        raise Fail("invalid_setup", "That is not a good name for a folder.")
    if sys.platform == "win32":
        # Not in `AppData`: if the assistant's program came from the Microsoft Store or is packed like that, Windows
        # gives what it starts another `AppData`, and the person and the assistant would not have the same data.
        base, name = Path.home(), f".{name}"
    elif sys.platform == "darwin":
        base = Path.home() / "Library" / "Application Support"
    else:
        base = os.environ.get("XDG_DATA_HOME") or Path.home() / ".local" / "share"
    folder = Path(base) / name
    folder.mkdir(parents=True, exist_ok=True)
    return folder


@dataclasses.dataclass
class Status:
    """What the app is doing, for `status`. `phase` is `standby`, `live` or `unknown`."""

    data: Any = None
    phase: str = "standby"
    quiet: Any = None
    """What changes all the time, such as a clock or a percentage. It is told, but it does not end a `wait`, and `follow`
    tells it only from time to time. If it comes from your data, say it in `unwatched` too."""


class State(Generic[T]):
    """Data that your app keeps in its own way, such as a database.

    `load` gives the data as it is saved now, always a new copy. `save` keeps all of it, or fails and keeps nothing.
    If it is not made of dataclasses, dicts, lists and the like, `to_json` and `from_json` say how it goes to plain
    JSON and back: the port compares and undoes with that. `kind` is the type, for when the data does not say what is
    inside it: `State(load, save, kind=list[Task])`.

    `in_memory`: the data exists only while your window is open, in the memory of that program. See `Memory`.
    """

    folder: Path | None = None

    def __init__(
        self,
        load: Callable[[], T],
        save: Callable[[T], None],
        *,
        to_json: Callable[[T], Any] | None = None,
        from_json: Callable[[Any], T] | None = None,
        kind: Any = None,
        in_memory: bool = False,
    ):
        if (to_json is None) != (from_json is None):
            raise Fail("invalid_setup", "`to_json` and `from_json` go together.")
        self._load, self._save = load, save
        self._to_json, self._from_json = to_json, from_json
        self._kind, self.in_memory = kind, in_memory

    def _starts(self, first: Callable[[], T]) -> T:
        """The data of an app that is new, and its type."""
        data = first()
        self._kind = first if isinstance(first, type) or typing.get_origin(first) else type(data)
        # A type that cannot be kept is a mistake of the app: better now than at the first change.
        try:
            return self.settle(data)[0]
        except Fail as e:
            raise Fail("invalid_setup", f"This data cannot be kept as JSON. {e.message}") from None

    def load(self) -> T:
        data = self._load()
        if self._kind is None:
            self._kind = type(data)
        # A copy, even if `load` gives the same object each time: what is refused must not stay in it.
        return self.settle(data)[0]

    def settle(self, data: T) -> tuple[T, Any]:
        """The data as the next one will read it, and its JSON. Fails if something would be lost on the way."""
        plain = self.plain(data)
        try:
            back = self.again(plain)
        except ValueError as e:
            raise Fail("cannot_save", f"This could not be read back, so it was not saved: {e}.") from None
        what = _json.lost(data, back) if self._from_json is None else None
        if what is not None:
            raise Fail("cannot_save", f"{what}. Say it, as in `list[Task]` or `dict[int, str]`. Nothing was saved.")
        return back, self.plain(back)

    def save(self, data: T, plain: Any) -> None:
        self._save(data)

    def plain(self, data: T) -> Any:
        return _json.to_json(data if self._to_json is None else self._to_json(data))

    def again(self, plain: Any) -> T:
        """From JSON. Always a copy. Raises `Misfit` if it does not fit."""
        plain = _json.to_json(plain)
        return _json.from_json(self._kind, plain) if self._from_json is None else self._from_json(plain)


class Saved(State[T]):
    """Your data in one JSON file, replaced whole at each change.

    `first` is what there is while there is no file: a dataclass, or anything that gives the data when it is called,
    such as `dict` or `list[Task]`. A file that cannot be understood is an error, and it is left alone. `upgrade` gets
    the JSON of a file that does not fit this version of your app, and gives back one that does, for example without a
    field that is not used any more.

    Use a full path, for example from `data_folder`: an assistant may start your app from any folder.
    """

    def __init__(self, path: str | os.PathLike[str], first: Callable[[], T], *, upgrade: Callable[[Any], Any] | None = None):
        super().__init__(self._read, lambda _: None)
        self.path, self._first, self._upgrade = Path(os.path.abspath(path)), first, upgrade
        self.folder = self.path.with_suffix(".ia-port")
        if self.folder == self.path:
            raise Fail("invalid_setup", "The file cannot end in `.ia-port`: that is the port's folder.")
        self._starts(first)

    def load(self) -> T:
        return self._load()

    def _read(self) -> T:
        try:
            found = _files.read(self.path)
            if found is None:
                # A copy: it could be the same object each time.
                return self.settle(self._first())[0]
            return self._fit(_json.loads(found))
        except OSError as e:
            why = e.strerror or type(e).__name__
        except _json.Misfit as e:
            why = str(e)
        except ValueError as e:
            # Where, but not what: a value could be a secret.
            why = f"it is not JSON, line {e.lineno}" if hasattr(e, "lineno") else "it is not JSON in UTF-8"
        raise Fail("bad_file", f"The saved data cannot be read, and it was left alone: {why}.")

    def _fit(self, plain: Any) -> T:
        def own(f: Callable[[Any], Any], v: Any) -> Any:
            try:
                return f(v)
            except _json.Misfit:
                raise
            except Exception as e:
                raise _json.Misfit(f"the app's own code did not take it ({type(e).__name__})") from e

        try:
            return own(self.again, plain)
        except _json.Misfit:
            if self._upgrade is None:
                raise
        return own(self.again, own(self._upgrade, plain))

    def save(self, data: T, plain: Any) -> None:
        _files.write_theirs(self.path, _json.dumps(plain, indent=2, ascii=False).encode() + b"\n")


class Memory(State[T]):
    """Data that exists only while your window is open: nothing of it is saved. An assistant starts another program, which
    cannot see that memory, so the window does what they ask each time that it calls `desk.serve()`.

    `first` is what there is when it opens: a dataclass, or anything that gives the data when it is called, such as `dict`
    or `list[Task]`. `data` is what there is now, and another object after each change. Read it as you like; to change it,
    use `desk.change`, so that it can be undone.
    """

    def __init__(self, first: Callable[[], T]):
        super().__init__(lambda: self.data, self._keep, in_memory=True)
        self.data: T = self._starts(first)

    def _keep(self, data: T) -> None:
        self.data = data
