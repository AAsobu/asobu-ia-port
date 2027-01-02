"""How an action is declared: a function, its docstring and its annotations."""

import dataclasses
import enum
import inspect
import re
import sys
import types
import typing
from collections.abc import Callable
from typing import Any, Literal

from . import _json
from ._fail import Fail, Said
from ._requests import Answer, Gate, Show
from ._text import clip

Kind = Literal["read", "change", "ask", "person_only"]
MAX_TEXT = 4096
_NAME = re.compile(r"[A-Za-z0-9_.][A-Za-z0-9_.-]{0,63}")


@dataclasses.dataclass(frozen=True)
class Arg:
    """More about an argument: `text: Annotated[str, Arg(max=500)]`.

    `min` and `max` are included, and count letters or items where it is not a number. Mark a `secret` so that the
    port never shows it nor keeps it. With `secrets_in_calls`, it does go through the disk on its way. `name` is for when
    the assistant should see another name.
    """

    help: str = ""
    min: float | None = None
    max: float | None = None
    secret: bool = False
    name: str | None = None


@dataclasses.dataclass
class Call:
    """Add a parameter of this type to your action to know more about the call."""

    args: dict[str, Any]
    """What was sent, without what was left out."""
    by: str
    """The name the assistant gave. Nobody checked it."""
    _gate: Gate | None = None
    reason: str = ""
    """Why, in the assistant's words. Nobody checked it: show it only in quotes. Empty in an action that only reads."""

    def request(
        self, summary: str, details: Any = None, *, only_in_app: bool = False, topic: str | None = None
    ) -> Answer:
        """Like `need_yes`, but a no, or no answer yet, does not stop your code: it gives `accepted`, `rejected` or
        `pending`. Do what was asked only with `accepted`. What you do without it is saved, so say in your answer what
        is left. If the person cannot be asked, it fails. With `yes_in_chat` and no window open, the question only goes out if
        your action fails."""
        return self._asks().answer(Show(summary, details, only_in_app, topic))

    def need_yes(
        self, summary: str, details: Any = None, *, only_in_app: bool = False, topic: str | None = None
    ) -> None:
        """From here on it needs the person: for an action that only asks sometimes. If they have not said yes to
        exactly this, it stops your code here and nothing is saved. So call it before doing anything outside the
        state. Leave secrets out. The rest is as in `Show`."""
        self._asks().request(Show(summary, details, only_in_app, topic))

    def _asks(self) -> Gate:
        if self._gate is None:
            raise Fail("invalid_setup", "An action that only reads does not ask.")
        return self._gate


@dataclasses.dataclass
class Param:
    name: str
    of: str
    """The name in the function."""
    kind: str
    type: Any
    required: bool
    more: Arg = Arg()
    choices: list[str] | None = None
    longest: int = MAX_TEXT
    """Of a text that does not say it."""

    def schema(self) -> dict[str, Any]:
        out: dict[str, Any] = {"type": _SCHEMA[self.kind]}
        low, high = _LIMITS[self.kind]
        if self.kind == "text" and self.more.max is None:
            out["maxLength"] = self.longest
        if self.kind == "texts":
            out["items"] = {"type": "string", "maxLength": self.longest}
        if self.more.min is not None:
            out[low] = self.more.min
        if self.more.max is not None:
            out[high] = self.more.max
        if self.choices is not None:
            out = {"type": "string", "enum": self.choices}
        if self.more.help:
            out["description"] = self.more.help
        return out

    def wrong(self, v: Any) -> str | None:
        """What it has to be, if it is not. The value is not repeated: it could be a secret."""
        low, high = self.more.min, self.more.max
        number = isinstance(v, (int, float)) and not isinstance(v, bool)
        size: Any = v
        if self.kind == "text":
            if not isinstance(v, str):
                return "a text"
            size, high, unit = len(v), self.longest if high is None else high, " letters"
        elif self.kind == "choice":
            return None if isinstance(v, str) and v in self.choices else "one of: " + ", ".join(self.choices)
        elif self.kind == "flag":
            return None if isinstance(v, bool) else "true or false"
        elif self.kind == "texts":
            if not isinstance(v, list) or not all(isinstance(x, str) for x in v):
                return "a list of texts"
            if any(len(x) > self.longest for x in v):
                return f"a list of texts of at most {self.longest} letters"
            size, unit = len(v), " items"
        else:
            if not number or (self.kind == "integer" and not isinstance(v, int)):
                return "a whole number" if self.kind == "integer" else "a number"
            unit = ""
        if low is not None and size < low:
            return f"at least {low}{unit}"
        if high is not None and size > high:
            return f"at most {high}{unit}"
        return None

    def parse(self, text: str, old: Any) -> Any:
        """From the command line, where everything is text. What does not fit stays as it is, and is refused later."""
        if self.kind == "texts":
            return [*(old or []), text]
        if self.kind == "flag":
            return {"true": True, "false": False}.get(text, text)
        if self.kind == "integer" and re.fullmatch(r"[+-]?[0-9]{1,400}", text):
            return int(text)
        if self.kind == "number":
            try:
                return _json.loads(text)
            except ValueError:
                return text
        return text


_SCHEMA = {
    "text": "string", "choice": "string", "integer": "integer", "number": "number", "flag": "boolean", "texts": "array",
}  # fmt: skip
_LIMITS = {
    "text": ("minLength", "maxLength"), "texts": ("minItems", "maxItems"),
    "integer": ("minimum", "maximum"), "number": ("minimum", "maximum"),
    "flag": ("", ""), "choice": ("", ""),
}  # fmt: skip


@dataclasses.dataclass
class Action:
    name: str
    kind: Kind
    help: str
    run: Callable[..., Any] | None = None
    params: list[Param] = dataclasses.field(default_factory=list)
    call: str | None = None
    """The parameter that gets the `Call`."""
    outside: bool = False
    destructive: bool | None = None
    request: Callable[..., Any] | None = None
    included: str = ""
    """The usual name of one of the port. `name` can be another."""

    @property
    def changes(self) -> bool:
        return self.kind in ("change", "ask")

    def schema(self) -> dict[str, Any]:
        return {
            "type": "object",
            "properties": {p.name: p.schema() for p in self.params},
            "required": [p.name for p in self.params if p.required],
            "additionalProperties": False,
        }

    def check(self, args: dict[str, Any]) -> dict[str, Any]:
        """Lets through only what was declared. A null counts as not sent, except for a revision: whoever sends one
        wants it checked, and without it the change would be done anyway."""
        known = {p.name: p for p in self.params}
        for name, v in args.items():
            if name not in known and v is not None:
                raise Fail(
                    "unknown_argument",
                    f"`{self.name}` has no argument `{clip(name, 40)}`. It takes: {', '.join(known) or 'none'}.",
                )
        out = {k: v for k, v in args.items() if v is not None}
        for p in self.params:
            if p.name in out:
                if wrong := p.wrong(out[p.name]):
                    raise Fail("invalid_argument", f"`{p.name}` has to be {wrong}.")
            elif p.kind == "revision" and p.required:
                raise Said("revision_needed", "Read first, and send the `revision` you got.")
            elif p.kind == "revision" and p.name in args:
                raise Said("invalid_argument", "`revision` is empty, and nothing was done. Send the one you last read.")
            elif p.required:
                raise Fail("missing_argument", f"`{p.name}` is missing.")
        return out

    def shown(self, args: dict[str, Any]) -> dict[str, Any]:
        secret = {p.name for p in self.params if p.more.secret}
        return {k: "(hidden)" if k in secret else v for k, v in args.items()}

    def values(self, args: dict[str, Any]) -> dict[str, Any]:
        """For the function: with its own names and types, and always a copy."""
        args = _json.to_json(args)
        return {p.of: _json.from_json(p.type, args[p.name]) for p in self.params if p.name in args and p.of}

    def show(self, data: Any, args: dict[str, Any]) -> Show:
        """What the person will see."""
        if self.request is None:
            return Show(self.help)
        assert self.run is not None
        names = inspect.signature(self.request).parameters
        ours = {k: p.default for k, p in _signature(self.run).parameters.items() if p.default is not p.empty}
        ours |= self.values(args)
        if not any(p.kind is p.VAR_KEYWORD for p in names.values()):
            first = next(iter(names), None)
            ours = {k: v for k, v in ours.items() if k in names and k != first}
        out = self.request(data, **ours)
        return out if isinstance(out, Show) else Show(out)


class _Revision(Param):
    def wrong(self, v: Any) -> str | None:
        good = isinstance(v, (str, int, float)) and not isinstance(v, bool)
        return None if good and len(str(v)) <= 200 else "the one you last read"

    def schema(self) -> dict[str, Any]:
        text = "The one you last read. If the state is another one by now, nothing is done."
        return {"type": "string", "description": text}

    def parse(self, text: str, old: Any) -> Any:
        return text


def for_the_port(revision: bool, needed: bool, word: Callable[[str], str]) -> list[Param]:
    why = Arg(help="Why, in one sentence. The person reads it if they have to accept this.")
    return [
        *([_Revision(word("revision"), "", "revision", str, needed)] if revision else []),
        Param(word("reason"), "", "text", str, False, why),
    ]


def _signature(f: Callable[..., Any]) -> inspect.Signature:
    if sys.version_info >= (3, 14):
        import annotationlib

        return inspect.signature(f, annotation_format=annotationlib.Format.FORWARDREF)
    return inspect.signature(f)


def good_name(name: Any) -> bool:
    return isinstance(name, str) and _NAME.fullmatch(name) is not None


def declare(
    kind: Kind,
    run: Callable[..., Any],
    name: str | None,
    help: str | None,
    request: Callable[..., Any] | None = None,
    outside: bool = False,
    destructive: bool | None = None,
) -> Action:
    name = getattr(run, "__name__", None) if name is None else name

    def wrong(what: str) -> Fail:
        return Fail("invalid_setup", f"`{name}`: {what}")

    if not good_name(name):
        raise wrong("a name takes 1 to 64 letters without accents, digits, `_`, `-` or `.`.")
    if inspect.iscoroutinefunction(run) or inspect.isgeneratorfunction(run):
        raise wrong("an action is a normal function, not `async` nor with `yield`.")
    text = inspect.cleandoc(help or run.__doc__ or "").strip()
    if not text:
        raise wrong("say what it does, in a docstring. The assistant reads it.")
    out = Action(name, kind, " ".join(text.split()), run, outside=outside, destructive=destructive, request=request)
    params = list(_signature(run).parameters.values())
    if not params or params[0].kind not in (params[0].POSITIONAL_ONLY, params[0].POSITIONAL_OR_KEYWORD):
        raise wrong("the first parameter is the data of your app.")
    if params[0].name == "self":
        raise wrong("this is a method. Declare it from an object, as in `port.change(self.add)`.")
    for p in params[1:]:
        if p.kind not in (p.POSITIONAL_OR_KEYWORD, p.KEYWORD_ONLY):
            raise wrong(f"`{p.name}` cannot be `*args`, `**kwargs` nor only by position.")
        kind_of = p.annotation
        if isinstance(kind_of, (str, typing.ForwardRef)):
            text = kind_of if isinstance(kind_of, str) else kind_of.__forward_arg__
            try:
                kind_of = eval(text, getattr(run, "__globals__", {}))
            except Exception:
                raise wrong(f"the type of `{p.name}` cannot be found.") from None
        if kind_of is Call:
            out.call = p.name
            continue
        param = _param(p.name, kind_of, p.default is p.empty)
        if param is None:
            raise wrong(
                f"`{p.name}` needs one of these types: `str`, `int`, `float`, `bool`, `list[str]`, `Literal['a', 'b']` or "
                "an `Enum` of texts."
            )
        if not good_name(param.name) or param.name.startswith("-"):
            raise wrong(f"`{param.name}` is not a good name for an argument.")
        if any(o.name == param.name for o in out.params):
            raise wrong(f"`{param.name}` is already used.")
        low, high = param.more.min, param.more.max
        if param.kind in ("flag", "choice") and (low is not None or high is not None):
            raise wrong(f"`{param.name}` takes no `min` nor `max`.")
        if param.choices == [] or (low is not None and high is not None and low > high):
            raise wrong(f"nothing would fit in `{param.name}`.")
        out.params.append(param)
    if request is not None:
        ours = [p.of for p in out.params]
        for p in list(_signature(request).parameters.values())[1:]:
            if p.kind is not p.VAR_KEYWORD and p.default is p.empty and p.name not in ours:
                raise wrong(f"`request` wants `{p.name}`, which is not an argument of it: {', '.join(ours) or 'none'}.")
    return out


def _param(name: str, kind: Any, required: bool) -> Param | None:
    more = Arg()
    if typing.get_origin(kind) is typing.Annotated:
        kind, *rest = typing.get_args(kind)
        more = next((x for x in rest if isinstance(x, Arg)), more)
    if typing.get_origin(kind) in (typing.Union, types.UnionType):
        # `str | None`: a null is the same as not sending it.
        some = [k for k in typing.get_args(kind) if k is not type(None)]
        if len(some) != 1:
            return None
        inside = _param(name, some[0], required)
        if inside is not None and more != Arg():
            inside.more, inside.name = more, more.name or name
        return inside
    choices = None
    if typing.get_origin(kind) is typing.Literal:
        what, choices = "choice", list(typing.get_args(kind))
    elif isinstance(kind, type) and issubclass(kind, enum.Enum):
        what, choices = "choice", [x.value for x in kind]
    elif kind == list[str]:
        what = "texts"
    else:
        kinds = ((str, "text"), (int, "integer"), (float, "number"), (bool, "flag"))
        what = next((name for k, name in kinds if k is kind), "")
    if not what or (choices is not None and not all(isinstance(c, str) for c in choices)):
        return None
    return Param(more.name or name, name, what, kind, required, more, choices)
