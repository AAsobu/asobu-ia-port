"""`ai follow`: one line of JSON for each thing that happens, so that an assistant on the command line does not have to
call again and again. It holds no lock while it waits."""

import dataclasses
import time
from collections.abc import Callable
from typing import TYPE_CHECKING, Any

from ._fail import Fail, Said

if TYPE_CHECKING:
    from ._port import Caller, Port


@dataclasses.dataclass(frozen=True)
class Follow:
    """How often somebody who follows your app hears from it, in seconds."""

    check: float = 1
    """Between looks."""
    data: float = 10
    """At least, between two lines when only `Status.quiet` changes."""
    alive: float = 60
    """Without news, how long until a line says that it goes on."""
    longest: float = 3600
    """How long it lasts, unless it is asked for less."""


def follow(port: "Port[Any]", who: "Caller", args: dict[str, Any], write: Callable[[dict[str, Any]], None]) -> bool:
    """Writes until the time is over, or `write` fails because nobody reads. False if it could not start."""
    times = port._follow
    assert times is not None

    def tell(event: str, out: dict[str, Any]) -> None:
        write(port._said.answer({"ok": out["ok"], "event": event, "at": time.time()} | out, True))

    try:
        end = time.monotonic() + _seconds(args, times.longest, port._said["seconds"])
        # Refused from the start, it does not go on in case that changes.
        port._admit(who, port._included["status"])
    except Exception as e:
        tell("error", port._failure("follow", e))
        return False
    event, seen, quiet = "start", "", None
    sent = sent_data = time.monotonic()
    while True:
        try:
            look = port._see(who)
        except Exception as e:
            # Said once. When it can be read again, that is a change.
            mark = f"error {e.code if isinstance(e, Fail) else type(e).__name__}"
            if mark != seen:
                tell("error", port._failure("follow", e))
                event, seen, sent = "change", mark, time.monotonic()
        else:
            now = time.monotonic()
            if look.mark != seen:
                what = event
            else:
                what = "data" if look.quiet != quiet and now - sent_data >= times.data else ""
            if what:
                revision = {} if look.revision is None else {"revision": look.revision}
                tell(what, {"ok": True, "data": look.status} | revision)
                event, seen, quiet, sent, sent_data = "change", look.mark, look.quiet, now, now
        now = time.monotonic()
        if now >= end:
            tell("end", {"ok": True, "because": "time"})
            return True
        if now - sent >= times.alive:
            tell("alive", {"ok": True})
            sent = now
        time.sleep(max(0, min(times.check, end - now)))


def _seconds(args: dict[str, Any], longest: float, seconds: str) -> float:
    longest = min(longest, 1e9)
    most = max(1, int(longest))
    v = args.get(seconds, longest)
    if isinstance(v, str) and v.isascii() and v.isdigit() and len(v) < 10:
        v = int(v)
    if set(args) - {seconds} or (seconds in args and (type(v) is not int or not 1 <= v <= most)):
        raise Said("invalid_argument", f"`follow` takes only `seconds`, from 1 to {most}.")
    return v
