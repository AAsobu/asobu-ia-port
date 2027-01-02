"""The pieces of a panel, for an author who does not write HTML. Here they only become a description, in JSON, which
`pieces.html` draws: that page is the same for every language. What can be known before there is any data is checked
here, when the port starts."""

import re
from collections.abc import Callable, Iterable, Mapping
from typing import TYPE_CHECKING, Any

from . import _json

if TYPE_CHECKING:
    from ._action import Action, Param

WORDS = {
    "send": "Send",
    "refresh": "Refresh",
    "again": "Try again",
    "saving": "Saving…",
    "reading": "Reading…",
    "waits": "Not done yet, it needs your yes. Answer in the app's own window or console:",
    "read_only": "Here you can only look: this chat cannot change anything.",
    "empty": "Nothing here.",
    "more": "Show more",
    "other": "Other",
    "move_to": "Move to:",
    "no_data": "This is not in the data:",
    "bad_data": "This cannot be shown here:",
    "revision_changed": "It had changed, so nothing was done. Look at it again.",
    # These already come with a message. Empty: that one.
    "no_answer": "",
    # The chat answered, and not the app. Without it, the one of `no_answer`.
    "chat_answered": "",
    "window_closed": "",
    "rejected_by_person": "",
    "stale_request": "",
    "not_known": "",
}
"""What the panel says by itself."""

Find = Callable[[str], "Action | None"]
Options = Iterable[str] | Mapping[str, str]


class Part:
    """One piece of a panel. In a text, `{name}` shows what is called like that in the data, and `{owner.name}` what is
    inside something. In a list, a table or a board, the names are those of each row.

    A control is an action and one of its arguments, which says its limits and its options. The other required arguments
    come from the data with the same name, or from `fixed`. Each one shows the data called like its argument, or the one
    in `value`.
    """

    def __init__(self, kind: str, parts: Iterable["Part"] = (), columns: Mapping[str, "Part"] | None = None, **keys: Any):
        # Use the functions below.
        self._kind, self._parts, self._columns = kind, list(parts), dict(columns or {})
        self._keys = {k.rstrip("_"): v for k, v in keys.items() if v is not None}

    @staticmethod
    def heading(text: str) -> "Part":
        """A title."""
        return Part("heading", text=text)

    @staticmethod
    def text(text: str, *, dim: bool = False) -> "Part":
        """A line, softer with `dim`."""
        return Part("text", text=text, dim=dim or None)

    @staticmethod
    def figure(text: str, label: str) -> "Part":
        """A big number, with what it is under it."""
        return Part("figure", text=text, label=label)

    @staticmethod
    def bar(
        name: str, *, label: str | None = None, max: float | str = 100, low: tuple[float, str] | None = None
    ) -> "Part":
        """How much there is, of `max`: a number, or the name of one in the data. `low=(30, "Low")` says so under 30."""
        top: dict[str, Any] = {"max": 100, "max_from": max} if isinstance(max, str) else {"max": max}
        return Part("bar", of=name, label=label, low=low and {"under": low[0], "text": low[1]}, **top)

    @staticmethod
    def chart(rows: str, x: str, y: str, *, label: str | None = None, bars: bool = False) -> "Part":
        """A line, or `bars`, with the `x` and the `y` of each row of a list."""
        return Part("chart", of=rows, x=x, y=y, label=label, bars=bars or None)

    @staticmethod
    def row(*parts: "Part") -> "Part":
        """Side by side."""
        return Part("row", parts)

    @staticmethod
    def section(title: str, *parts: "Part") -> "Part":
        """Under a title."""
        return Part("section", parts, label=title)

    @staticmethod
    def list(rows: str, *parts: "Part") -> "Part":
        """The same parts for each row of a list."""
        return Part("list", parts, of=rows)

    @staticmethod
    def table(rows: str, columns: Mapping[str, "Part"]) -> "Part":
        """`columns` has the part of each title: `{"Product": Part.text("{name}")}`. The titles sort it."""
        return Part("table", columns=columns, of=rows)

    @staticmethod
    def board(
        rows: str,
        column: str,
        *parts: "Part",
        options: Options | None = None,
        moves: str | None = None,
        fixed: Mapping[str, Any] | None = None,
    ) -> "Part":
        """Cards in columns. `column` is the name of the data that says in which one each card is, and
        `options={"todo": "To do"}` names them. `moves` is the action with which the person moves a card: it has an argument
        called like `column`."""
        return Part("board", parts, of=rows, by=column, options=_options(options), do=moves, with_=fixed and dict(fixed))

    @staticmethod
    def button(action: str, label: str, *, fixed: Mapping[str, Any] | None = None) -> "Part":
        """Also for `undo`."""
        return Part("button", do=action, label=label, with_=fixed and dict(fixed))

    @staticmethod
    def check(action: str, argument: str, **more: Any) -> "Part":
        """A box to tick, for an argument that is true or false. Takes `label`, `value` and `fixed`."""
        return _control("check", action, argument, **more)

    @staticmethod
    def choice(action: str, argument: str, *, options: Options | None = None, **more: Any) -> "Part":
        """For an argument with options: a `Literal` or an `Enum`. `options={"week": "A week"}` names them, or says which
        there are for a text. Takes `label`, `value` and `fixed`."""
        return _control("choice", action, argument, options=_options(options), **more)

    @staticmethod
    def slider(action: str, argument: str, **more: Any) -> "Part":
        """For a number with `min` and `max`. Takes `label`, `value` and `fixed`."""
        return _control("slider", action, argument, **more)

    @staticmethod
    def field(action: str, argument: str, **more: Any) -> "Part":
        """A box to write a text. It starts empty: to change one that is there, say its name in `value`. Takes `label`,
        `value` and `fixed`."""
        return _control("field", action, argument, **more)

    def _uses(self) -> Iterable[str]:
        if "do" in self._keys:
            yield self._keys["do"]
        for p in [*self._parts, *self._columns.values()]:
            if isinstance(p, Part):  # Otherwise `_describe` says it.
                yield from p._uses()

    def _describe(self, shown: str, find: Find) -> dict[str, Any]:
        """For the page. Raises `ValueError` if it cannot work."""
        kind, keys = self._kind, self._keys
        for p in [*self._parts, *self._columns.values()]:
            if not isinstance(p, Part):
                raise ValueError(f"a `{kind}` has something that is not a `Part`.")
        for k in ("text", "label", "do", "arg", "of", "x", "y", "by", "from", "max_from"):
            if k in keys and not isinstance(keys[k], str):
                raise ValueError(f"a `{kind}` has something that should be a text.")
        for k in ("text", "label"):
            _names(keys.get(k, ""))
        for k in ("of", "x", "y", "by", "from", "max_from"):
            if k in keys and not _is_name(keys[k]):
                raise ValueError(f"`{keys[k]}` is not a name of the data.")
        out = {"part": kind} | keys
        if "do" in keys:
            try:
                out |= self._call(shown, find)
            except ValueError as e:
                raise ValueError(f"a `{kind}` of `{keys['do']}`: {e}") from None
        elif kind == "board" and "options" not in keys:
            raise ValueError("a `board` needs the names of its columns, or the action that moves the cards.")
        if kind in ("row", "section", "list", "board"):
            out["parts"] = [p._describe(shown, find) for p in self._parts]
        if kind == "table":
            if not self._columns:
                raise ValueError("a `table` needs a column.")
            out["columns"] = [{"title": t, "part": p._describe(shown, find)} for t, p in self._columns.items()]
        return _json.to_json(out)

    def _call(self, shown: str, find: Find) -> dict[str, Any]:
        kind, name, a = self._kind, self._keys["do"], find(self._keys["do"])
        if a is None:
            raise ValueError("there is no such action.")
        again = name == shown
        if not (a.kind in ("change", "ask") and a.included in ("", "undo") or again and kind != "board"):
            raise ValueError("it has to change something, or be the action that the panel shows.")
        params = {p.name: p for p in a.params if p.kind != "revision"}

        def get(name: str) -> "Param":
            if name not in params:
                raise ValueError(f"it has no argument `{name}`.")
            if params[name].more.secret:
                raise ValueError(f"`{name}` is secret, and a page has none.")
            return params[name]

        fixed = self._keys.get("with") or {}
        for n, v in fixed.items():
            if wrong := get(n).wrong(v):
                raise ValueError(f"`{n}` has to be {wrong}.")
        arg = {"button": "", "board": self._keys.get("by", "")}.get(kind, self._keys.get("arg", ""))
        needs = [n for n, p in params.items() if p.required and n != arg and n not in fixed]
        for n in needs:
            get(n)
        # Reading again keeps the arguments that it was read with.
        out: dict[str, Any] = {"needs": [] if again else needs}
        return out | self._argument(get(arg)) if arg else out

    def _argument(self, p: "Param") -> dict[str, Any]:
        kind, own = self._kind, self._keys.get("options")
        types = {"text": "string", "choice": "string", "integer": "number", "number": "number", "flag": "boolean"}
        if types.get(p.kind) != {"check": "boolean", "slider": "number"}.get(kind, "string"):
            raise ValueError(f"`{p.name}` is not an argument for a `{kind}`.")
        out: dict[str, Any] = {"arg": p.name}
        if kind == "slider" and (p.more.min is None or p.more.max is None):
            raise ValueError(f"`{p.name}` needs a `min` and a `max`.")
        if kind in ("choice", "board"):
            if own is None and p.choices is None:
                raise ValueError(f"`{p.name}` has no options to choose from.")
            if own is None:
                out["options"] = [[c, c] for c in p.choices or []]
            elif p.choices is not None and (wrong := [o for o, _ in own if o not in p.choices]):
                raise ValueError(f"`{p.name}` has no option {_json.dumps(wrong[0])}.")
        if kind in ("slider", "field"):
            limits = {"min": p.more.min, "max": p.more.max, "step": 1 if p.kind == "integer" else None}
            out |= {k: v for k, v in limits.items() if v is not None}
        if kind not in ("field", "board") and "from" not in self._keys:
            out["from"] = p.name
        return out


def _control(
    kind: str,
    action: str,
    argument: str,
    *,
    label: str | None = None,
    value: str | None = None,
    fixed: Mapping[str, Any] | None = None,
    options: Any = None,
) -> Part:
    label = argument if label is None else label
    return Part(
        kind, do=action, arg=argument, label=label, from_=value, with_=fixed and dict(fixed), options=options
    )


def _options(options: Options | None) -> list[list[str]] | None:
    if options is None:
        return None
    return [[k, v] for k, v in options.items()] if isinstance(options, Mapping) else [[o, o] for o in options]


def _is_name(s: str) -> bool:
    return bool(s) and not re.search("[{}]", s) and all(s.split("."))


def _names(text: str) -> list[str]:
    """What a text with braces shows."""
    found = re.findall(r"\{([^{}]*)\}", text)
    if re.search("[{}]", re.sub(r"\{[^{}]*\}", "", text)) or not all(_is_name(n) for n in found):
        raise ValueError(f'"{text}": braces are only for a name of the data, as in "{{name}}".')
    return found


# What can only be known with data, for `Port.check_panels`.


def _get(data: Any, name: str) -> Any:
    for k in name.split("."):
        if not isinstance(data, dict) or k not in data:
            raise ValueError(f"there is no `{name}` in the data.")
        data = data[k]
    return data


def _is(data: Any, name: str, good: Callable[[Any], bool], what: str) -> Any:
    v = _get(data, name)
    if v is not None and not good(v):
        raise ValueError(f"`{name}` is not {what}.")
    return v


def _number(v: Any) -> bool:
    return isinstance(v, (int, float)) and not isinstance(v, bool)


def _plain(v: Any) -> bool:
    return not isinstance(v, (dict, list))


MOST = 9_007_199_254_740_991
"""A page would round a bigger number."""


def _needs(p: dict[str, Any], data: Any) -> None:
    for n in p.get("needs", ()):
        _is(data, n, lambda v: not _number(v) or abs(v) <= MOST, "a number that a page can hold")


def check(p: dict[str, Any], data: Any) -> None:
    """Raises `ValueError` if the data has not what a described part shows."""
    for k in ("text", "label"):
        for n in _names(p.get(k, "")):
            _is(data, n, _plain, "something to write")
    kind = p["part"]
    if kind == "bar":
        for k in ("of", "max_from"):
            if k in p:
                _is(data, p[k], _number, "a number")
    elif kind in ("chart", "list", "table", "board"):
        inside = [*p.get("parts", ()), *(c["part"] for c in p.get("columns", ()))]
        for r in _is(data, p["of"], lambda v: isinstance(v, list), "a list") or ():
            if kind == "chart":
                _is(r, p["x"], _plain, "something to write")
                _is(r, p["y"], _number, "a number")
            if kind == "board":
                # What it needs is in each card.
                _get(r, p["by"])
                _needs(p, r)
            for x in inside:
                check(x, r)
    elif kind in ("row", "section"):
        for x in p["parts"]:
            check(x, data)
    else:
        _needs(p, data)
        if "from" in p:
            good, what = {
                "check": (lambda v: isinstance(v, bool), "true or false"),
                "slider": (_number, "a number"),
            }.get(kind, (lambda v: isinstance(v, str), "a text"))
            _is(data, p["from"], good, what)
