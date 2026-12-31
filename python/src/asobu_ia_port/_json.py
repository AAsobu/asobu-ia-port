"""JSON, strictly: what cannot be written and read back as it was is refused. Also from and to dataclasses."""

import dataclasses
import datetime
import enum
import hashlib
import json
import math
import pathlib
import types
import typing
from typing import Any

from ._fail import Fail


def loads(text: str | bytes) -> Any:
    """Reads JSON. It raises ValueError for anything that JSON does not have, such as NaN or half a character."""

    def number(s: str) -> float:
        n = float(s)
        if not math.isfinite(n):
            raise ValueError("a number is too large")
        return n

    def constant(_: str) -> None:
        raise ValueError("not JSON")

    if isinstance(text, bytes):
        text = text.decode("utf-8-sig")
    try:
        value = json.loads(text, parse_float=number, parse_constant=constant)
        # Half of a surrogate pair could not be written anywhere.
        json.dumps(value, ensure_ascii=False).encode("utf-8")
    except RecursionError:
        raise ValueError("too deep") from None
    return value


def dumps(value: Any, *, indent: int | None = None, ascii: bool = True, sort: bool = False) -> str:
    return json.dumps(value, ensure_ascii=ascii, allow_nan=False, indent=indent, sort_keys=sort)


def same(a: Any, b: Any) -> bool:
    """Whether two values are the same JSON. In Python, `1 == True` and `1 == 1.0`."""
    return a is b or dumps(a, sort=True) == dumps(b, sort=True)


def mark(key: str, value: Any, *, sort: bool = True) -> str:
    """A short text that is another one when `value` is another one. It is no use outside this folder."""
    h = hashlib.sha256(key.encode() + b"\0" + dumps(value, sort=sort).encode())
    return h.hexdigest()[:32]


def to_json(value: Any) -> Any:
    """Dataclasses, enums, sets, dates and paths become plain JSON. Always a copy."""
    try:
        return _to(value)
    except RecursionError:
        raise Fail("cannot_save", "This is too deep to be kept.") from None


def _to(v: Any) -> Any:
    if isinstance(v, enum.Enum):
        return _to(v.value)
    if v is None or isinstance(v, bool):
        return v
    if isinstance(v, int):
        try:
            str(v)
        except ValueError:
            # Python writes up to 4300 digits.
            raise Fail("cannot_save", "A number has too many digits to be kept.") from None
        return int(v)
    if isinstance(v, float):
        if not math.isfinite(v):
            raise Fail("cannot_save", "A number that is not finite cannot be kept.")
        return float(v)
    if isinstance(v, str):
        try:
            v.encode("utf-8")
        except UnicodeEncodeError:
            raise Fail("cannot_save", "A text has a character that cannot be kept.") from None
        return str(v)
    if dataclasses.is_dataclass(v) and not isinstance(v, type):
        return {f.name: _to(getattr(v, f.name)) for f in dataclasses.fields(v)}
    if isinstance(v, dict):
        out = {}
        for k, x in v.items():
            k = _to(k)
            if isinstance(k, int) and not isinstance(k, bool):
                k = str(k)
            if not isinstance(k, str) or k in out:
                raise Fail("cannot_save", "The keys of a dict have to be different texts or whole numbers.")
            out[k] = _to(x)
        return out
    if isinstance(v, (list, tuple)):
        return [_to(x) for x in v]
    if isinstance(v, (set, frozenset)):
        # A set has no order, and another order would look like a change.
        return sorted((_to(x) for x in v), key=lambda x: dumps(x, sort=True))
    if isinstance(v, (datetime.datetime, datetime.date)):
        return v.isoformat()
    if isinstance(v, pathlib.PurePath):
        return str(v)
    raise Fail("cannot_save", f"A `{type(v).__name__}` cannot be kept as JSON.")


def lost(a: Any, b: Any, where: str = "") -> str | None:
    """What of `a` did not come back in `b`, which is the same after going through JSON. None if all did."""
    dot = f"{where}." if where else ""
    if isinstance(a, dict) and isinstance(b, dict):
        if any(k not in b for k in a):
            return f"The keys of {_place(where)} are not texts, and its type does not say so"
        return next((m for k, x in a.items() if (m := lost(x, b[k], f"{dot}{k}"))), None)
    if isinstance(a, (list, tuple)) and isinstance(b, (list, tuple)) and (type(a) is type(b) or type(a) is tuple):
        return next((m for i, (x, y) in enumerate(zip(a, b)) if (m := lost(x, y, f"{dot}{i}"))), None)
    if type(a) is type(b):
        if dataclasses.is_dataclass(a):
            names = (f.name for f in dataclasses.fields(a))
            return next((m for n in names if (m := lost(getattr(a, n), getattr(b, n), dot + n))), None)
        if isinstance(a, (set, frozenset)):
            return None if a == b else f"The type of {_place(where)} does not say what is inside"
        return None
    if type(b) in (str, int, float) and isinstance(a, (str, int, float)) and not isinstance(a, enum.Enum):
        return None
    return f"There is a `{type(a).__name__}` in {_place(where)}, and its type does not say so"


def _place(where: str) -> str:
    return f"`{where}`" if where else "the data"


class Misfit(ValueError):
    """Says where, and never what: a value could be a secret."""


def from_json(kind: Any, v: Any, where: str = "") -> Any:
    """Makes a value of that type again. Raises `Misfit` if it does not fit exactly."""

    def bad(want: str) -> Misfit:
        return Misfit(f"`{where or 'the state'}` has to be {want}")

    origin, args = typing.get_origin(kind), typing.get_args(kind)
    if kind is Any or isinstance(kind, typing.TypeVar):
        return v
    if origin is typing.Annotated:
        return from_json(args[0], v, where)
    if isinstance(kind, typing.NewType):
        return from_json(kind.__supertype__, v, where)
    if origin in (typing.Union, types.UnionType):
        for one in args:
            try:
                return from_json(one, v, where)
            except Misfit:
                pass
        raise bad("of one of its types")
    if origin is typing.Literal:
        for one in args:
            if same(_to(one), v):
                return one
        raise bad("one of its values")
    if kind is None or kind is type(None):
        if v is not None:
            raise bad("null")
        return None
    base = origin or kind
    if not isinstance(base, type):
        raise Misfit(f"`{where or 'the state'}` has a type that cannot be read from JSON")
    if dataclasses.is_dataclass(base):
        return _dataclass(base, v, where)
    if issubclass(base, enum.Enum):
        for one in base:
            if same(_to(one.value), v):
                return one
        raise bad("one of its values")
    if typing.is_typeddict(base) or issubclass(base, dict):
        if not isinstance(v, dict):
            raise bad("an object")
        if len(args) != 2:
            return _build(base, v, where) if base is not dict and not typing.is_typeddict(base) else v
        items = {_key(args[0], k, where): from_json(args[1], x, f"{where}.{k}".lstrip(".")) for k, x in v.items()}
        return _build(base, items, where)
    if issubclass(base, (list, tuple, set, frozenset)):
        if not isinstance(v, list):
            raise bad("a list")
        if hasattr(base, "_fields"):
            hints = typing.get_type_hints(base, include_extras=True)
            if len(v) != len(base._fields):
                raise bad(f"a list of {len(base._fields)}")
            return base(*(from_json(hints.get(n, Any), x, f"{where}.{n}") for n, x in zip(base._fields, v)))
        if issubclass(base, tuple) and args and not (len(args) == 2 and args[1] is ...):
            if len(args) != len(v):
                raise bad(f"a list of {len(args)}")
            return tuple(from_json(a, x, f"{where}.{i}") for i, (a, x) in enumerate(zip(args, v)))
        one = args[0] if args else Any
        return _build(base, [from_json(one, x, f"{where}.{i}") for i, x in enumerate(v)], where)
    if base is bool:
        if not isinstance(v, bool):
            raise bad("true or false")
        return v
    if base is int:
        if not isinstance(v, int) or isinstance(v, bool):
            raise bad("a whole number")
        return v
    if base is float:
        if not isinstance(v, (int, float)) or isinstance(v, bool):
            raise bad("a number")
        try:
            return float(v)
        except OverflowError:
            raise bad("a smaller number") from None
    if base is object:
        return v
    if not isinstance(v, str):
        raise bad("a text" if base is str else f"a text with a `{base.__name__}`")
    if base is str:
        return v
    try:
        if issubclass(base, (datetime.datetime, datetime.date)):
            return base.fromisoformat(v)
        if issubclass(base, pathlib.PurePath):
            return base(v)
    except ValueError:
        raise bad(f"a text with a `{base.__name__}`") from None
    raise Misfit(f"`{where or 'the state'}` is a `{base.__name__}`, which cannot be read from JSON")


def _build(kind: Any, v: Any, where: str) -> Any:
    try:
        return kind(v)
    except TypeError:
        raise Misfit(f"`{where or 'the state'}` is a `{kind.__name__}`, which cannot be read from JSON") from None


def _key(kind: Any, k: str, where: str) -> Any:
    if kind is int:
        try:
            if str(int(k)) == k:
                return int(k)
        except ValueError:
            pass
        raise Misfit(f"`{where}` has to have whole numbers as keys")
    return from_json(kind, k, where)


def _dataclass(kind: Any, v: Any, where: str) -> Any:
    if not isinstance(v, dict):
        raise Misfit(f"`{where or 'the state'}` has to be an object")
    try:
        kinds = typing.get_type_hints(kind, include_extras=True)
    except NameError as e:
        raise Misfit(f"`{kind.__name__}` uses the type `{e.name}`, which cannot be found") from None
    fields = {f.name: f for f in dataclasses.fields(kind)}
    dot = f"{where}." if where else ""
    for name in v:
        if name not in fields:
            # Dropping it would lose something of the person at the next change.
            raise Misfit(f"`{dot}{name[:40]}` is not known to this version of the app")
    first, later = {}, {}
    for name, f in fields.items():
        if name in v:
            (first if f.init else later)[name] = from_json(kinds[name], v[name], dot + name)
        elif f.init and f.default is dataclasses.MISSING and f.default_factory is dataclasses.MISSING:
            raise Misfit(f"`{dot}{name}` is missing")
    out = kind(**first)
    for name, x in later.items():
        object.__setattr__(out, name, x)
    return out
