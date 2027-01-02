"""The command line: turns `app.py ai add text=Hello` into a call, and writes its answer as one line of JSON. Errors
here do not repeat the value of an argument, because it could be a secret."""

import os
from typing import TYPE_CHECKING, Any

from . import _follow, _json
from ._fail import Fail
from ._io import Pipes
from ._port import Caller, failed, stop
from ._text import clip

if TYPE_CHECKING:
    from ._port import Port

MAX_INPUT = 1 << 20


def serve(port: "Port[Any]", args: list[str], pipes: Pipes) -> bool:
    action = ""
    try:
        who, action, values = _parse(port, args, pipes)
    except Fail as e:
        usage = (
            f"Use: {port._words[0]} [--name NAME] [--read-only] ACTION [argument=value ...]. Instead of the arguments, "
            "--json '{...}', or --json - to read that object from the standard input. Repeat a list: tag=a tag=b."
        )
        out = failed(Fail(e.code, f"{e.message} {usage}"))
    else:
        if action == port._said["follow"] and port._follow is not None and action not in port._actions:
            return _follow.follow(port, who, values, lambda line: pipes.write(_json.dumps(line)))
        out = port._answer(who, action, values)
    pipes.write(_json.dumps(port._tell(action, out)))
    return out["ok"]


def _parse(port: "Port[Any]", args: list[str], pipes: Pipes) -> tuple[Caller, str, dict[str, Any]]:
    try:
        "".join(args).encode()
    except UnicodeEncodeError:
        stop("An argument is not UTF-8.")
    rest, name, read_only = iter(args), "", False
    action = port._said["help"]
    for a in rest:
        if a == "--read-only":
            read_only = True
        elif a == "--name":
            name = next(rest, "") or stop("`--name` needs a name.")
        elif a.startswith("-"):
            stop("Unknown option.")
        else:
            action = a
            break
    who = Caller(clip(name, 40) or "(no name)", "cli", read_only)
    left = list(rest)
    if left[:1] == ["--json"]:
        return who, action, _object(left[1:], pipes)
    declared = port._find(action)
    known = {p.name: p for p in declared.params} if declared else {}
    out: dict[str, Any] = {}
    words = iter(left)
    for a in words:
        if a.startswith("--"):
            a = a[2:]
            if a.partition("=")[0] in ("name", "read-only", "json"):
                stop(
                    "`--name` and `--read-only` go before the action, and `--json` alone after it. An argument with that "
                    "name is written name=value, without `--`."
                )
            if "=" not in a:
                v = next(words, None)
                # Some shells drop an empty value, and then what comes next is another argument.
                if v is None or v.startswith("--") or ("=" in v and v.partition("=")[0] in known):
                    stop("An argument has no value. Write name=value, or name= if it is empty.")
                a = f"{a}={v}"
        key, equals, value = a.partition("=")
        if not equals:
            stop("Every argument is written name=value.")
        param = known.get(key)
        if key in out and (param is None or param.kind != "texts"):
            stop(f"`{clip(key, 40)}` is there twice.")
        out[key] = value if param is None else param.parse(value, out.get(key))
    return who, action, out


def _object(rest: list[str], pipes: Pipes) -> dict[str, Any]:
    if len(rest) != 1:
        stop("`--json` takes one object, and nothing after it.")
    text: str | bytes = rest[0]
    if text == "-":
        # Somebody would have to type it, and an assistant would wait for ever.
        if pipes.input is None or os.isatty(pipes.input.fileno()):
            stop("`--json -` needs the object piped into it.")
        text = pipes.input.read(MAX_INPUT + 1)
        if len(text) > MAX_INPUT:
            stop(f"What came through the standard input is longer than {MAX_INPUT} bytes.")
    try:
        out = _json.loads(text)
    except UnicodeDecodeError:
        stop("What came through the standard input is not UTF-8. Write the letters with accents as \\u00e9.")
    except ValueError:
        out = None
    if not isinstance(out, dict):
        stop(
            "`--json` takes one object. If your shell takes the quotes away, pipe the object into `--json -`."
        )
    return out
