"""Which fields changed between two states, which are secret, and how to put them back. It reads no files."""

import re
from typing import Any

from ._json import dumps, same

NOTHING = object()
"""The field did not exist: not the same as a null."""


class Field:
    """One field that changed. A list counts as one field."""

    def __init__(self, path: list[str], before: Any = NOTHING, after: Any = NOTHING, secret: bool = False):
        self.path, self.before, self.after, self.secret = path, before, after, secret

    @property
    def name(self) -> str:
        return ".".join(self.path)

    @property
    def shown(self) -> str:
        """The name in a sentence for the person. An AI can choose a key, so one that is not a plain word goes as
        JSON: it cannot look like the rest of the sentence."""
        if not self.path:
            return "all the data"
        if all(re.fullmatch(r"[\w-]+", k) for k in self.path):
            return f"`{self.name}`"
        return ".".join(dumps(k, ascii=False) for k in self.path)

    def told(self) -> dict[str, Any]:
        """For the history."""
        out = {"field": self.name} | {k: v for k, v in self.to_json().items() if k in ("before", "after")}
        return out | {"secret": True} if self.secret else out

    def to_json(self) -> dict[str, Any]:
        out: dict[str, Any] = {"path": self.path, "secret": self.secret}
        for k in ("before", "after"):
            if getattr(self, k) is not NOTHING:
                out[k] = getattr(self, k)
        return out

    @classmethod
    def from_json(cls, v: dict[str, Any]) -> "Field":
        path, secret = v["path"], v["secret"]
        if not isinstance(path, list) or not all(isinstance(p, str) for p in path) or not isinstance(secret, bool):
            raise ValueError("not a field")
        return cls(path, v.get("before", NOTHING), v.get("after", NOTHING), secret)


def _equal(a: Any, b: Any) -> bool:
    if a is NOTHING or b is NOTHING:
        return a is b
    return same(a, b)


def diff(before: Any, after: Any) -> list[Field]:
    out: list[Field] = []

    def walk(a: Any, b: Any, path: list[str]) -> None:
        if _equal(a, b):
            return
        if isinstance(a, dict) and isinstance(b, dict):
            for k in sorted({*a, *b}):
                walk(a.get(k, NOTHING), b.get(k, NOTHING), [*path, k])
            return
        out.append(Field(path, a, b))

    walk(before, after, [])
    return out


def without(v: Any, field: str) -> Any:
    """`v`, which is JSON, without that field: `job.percent`, or `jobs.*.percent` in every item of a list or a dict."""
    if isinstance(v, list):
        first, _, rest = field.partition(".")
        return [(without(x, rest) if rest else None) if first in ("*", str(i)) else x for i, x in enumerate(v)]
    if not isinstance(v, dict):
        return v
    out = {}
    for k, x in v.items():
        # A key can have dots of its own.
        for start in ("*", k):
            if field == start:
                break
            if field.startswith(f"{start}."):
                x = without(x, field[len(start) + 1 :])
        else:
            out[k] = x
    return out


def _reach(path: list[str], secret: str | None) -> int | None:
    """How many keys of `path` it takes to get to the secret, or all of them if it is further in. A key can have
    dots of its own, so every way of reading the secret counts."""
    if not path or secret is None:
        return 0
    best = None
    for start in ("*", path[0]):
        if not secret.startswith(start):
            continue
        rest = secret[len(start) :]
        if rest and not rest.startswith("."):
            continue
        n = _reach(path[1:], rest[1:] if rest else None)
        if n is not None and (best is None or n + 1 < best):
            best = n + 1
    return best


def _holds(v: Any, secrets: list[Any]) -> bool:
    """Whether a secret is somewhere in `v`. Short ones have to be the whole text, or they would be everywhere."""

    def text(t: str) -> bool:
        for s in secrets:
            if isinstance(s, list):
                if _holds(t, s):
                    return True
            elif isinstance(s, str):
                s = s.strip()
                if s and (t == s if len(s) < 4 else s in t):
                    return True
            elif isinstance(s, (int, float)) and not isinstance(s, bool) and t == str(s):
                return True
        return False

    if isinstance(v, str):
        return text(v)
    if isinstance(v, bool) or v is None:
        return False
    if isinstance(v, (int, float)):
        numbers = [s for s in secrets if isinstance(s, (int, float)) and not isinstance(s, bool)]
        return text(str(v)) or v in numbers
    if isinstance(v, list):
        return any(_holds(x, secrets) for x in v)
    if isinstance(v, dict):
        return any(text(k) or _holds(x, secrets) for k, x in v.items())
    return False


def hide(fields: list[Field], secrets: list[str], values: list[Any]) -> list[Field]:
    """Drops the values of every field that is a secret, is inside one or contains one. `values` are secrets sent
    in this call: a field that holds one is a secret too, even if nobody said so."""
    out: list[Field] = []
    for f in fields:
        keep = [n for s in secrets if (n := _reach(f.path, s)) is not None]
        keep += [i for i, k in enumerate(f.path) if _holds(k, values)][:1]
        if not keep and any(v is not NOTHING and _holds(v, values) for v in (f.before, f.after)):
            keep = [len(f.path)]
        if keep:
            f = Field(f.path[: min(keep)], secret=True)
            if any(o.secret and o.path == f.path for o in out):
                continue
        out.append(f)
    return out


def related(a: list[str], b: list[str]) -> bool:
    """Whether a change to one can have touched the other: the same, or one inside the other."""
    return all(x == y for x, y in zip(a, b))


def back(f: Field) -> list[str]:
    """What putting it back does, in sentences for the person, with nothing left out."""

    def one(v: Any) -> str:
        return dumps(v, ascii=False)

    def extra(more: list[Any], less: list[Any]) -> list[Any] | None:
        """What `more` has besides all of `less`, in the same order. None if it is not like that."""
        out, i = [], 0
        for v in more:
            if i < len(less) and same(v, less[i]):
                i += 1
            else:
                out.append(v)
        return out if i == len(less) else None

    name, old, new = f.shown, f.before, f.after
    if old is NOTHING:
        return [f"{name} goes away. It is now {one(new)}"]
    if new is NOTHING:
        return [f"{name} comes back: {one(old)}"]
    if isinstance(old, list) and isinstance(new, list):
        if (found := extra(old, new)) is not None:
            return [f"Comes back to {name}: {one(v)}" for v in found]
        if (found := extra(new, old)) is not None:
            return [f"Goes away from {name}: {one(v)}" for v in found]
        if len(old) == len(new):
            pairs = [(i, a, b) for i, (a, b) in enumerate(zip(old, new), 1) if not same(a, b)]
            return [f"Number {i} of {name} goes back to {one(a)}. It is now {one(b)}" for i, a, b in pairs]
    return [f"{name} goes back to {one(old)}. It is now {one(new)}"]


def _at(v: Any, path: list[str]) -> Any:
    for k in path:
        if not isinstance(v, dict) or k not in v:
            return NOTHING
        v = v[k]
    return v


def is_before(v: Any, fields: list[Field]) -> bool:
    """Every field is as before the change: it was never saved, or somebody already put it back."""
    return all(_equal(_at(v, f.path), f.before) for f in fields)


def revert(v: Any, fields: list[Field]) -> tuple[Any, str | None]:
    """Puts those fields back in `v`, which is changed. If one changed later, the second value is its name."""
    for f in fields:
        if not _equal(_at(v, f.path), f.after):
            return v, f.name
    for f in fields:
        if not f.path:
            v = f.before
            continue
        parent = _at(v, f.path[:-1])
        if not isinstance(parent, dict):
            return v, f.name
        if f.before is NOTHING:
            del parent[f.path[-1]]
        else:
            parent[f.path[-1]] = f.before
    return v, None
