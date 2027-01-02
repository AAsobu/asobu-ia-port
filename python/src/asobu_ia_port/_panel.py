"""A page of the app that some chats show (MCP Apps, `io.modelcontextprotocol/ui`). This file announces it, hands it over
with `panel.js` inside, and takes its calls. They go the same way as any other, with the same limits, and a click is
never a yes: `from_page` never lets them bring an answer given in the chat. A chat's program that let a page use the
tools of the assistant would get round that. `announce` tells it not to."""

import dataclasses
import functools
import re
from collections import deque
from importlib import resources
from typing import TYPE_CHECKING, Any

from . import _json
from ._action import Action
from ._fail import Fail
from ._part import WORDS, Part

if TYPE_CHECKING:
    from ._port import Port

PAGE_TYPE = "text/html;profile=mcp-app"
EXTENSION = "io.modelcontextprotocol/ui"
TWIN = "panel_"
"""Each action that the page can use has a twin with this before its name. The chat offers it to the page and not to the
assistant, so what comes through it is known not to be from the assistant, if the chat's program keeps the rules.
Nothing that matters may depend on that."""
ASKED = "asked"
"""With `TWIN` before it: what waits for the person."""
CLICK = "click_id"
PANEL = "panel"
"""The `via` of what comes from a page."""
BY_PAGE = (
    "A change with `via`: `panel` came through the app's page in a chat, where the person can click. `by` is then the "
    "name of that chat's program. It was probably the person, but this is not proof: if it matters, ask them."
)
LAST_BY_PAGE = (
    "The last change in the history came through the app's page in a chat, where the person can click. It may not be what "
    "changed just now. It was probably the person, but this is not proof: if it matters, ask them."
)
CLICKS = 50
"""How many clicks are remembered, so that one that is repeated is not done twice."""


@functools.cache
def _file(name: str) -> str:
    try:
        return resources.files(__package__).joinpath(name).read_text(encoding="utf-8")
    except FileNotFoundError:
        # Better at the start than when a chat asks for the page.
        raise FileNotFoundError(
            f"a panel needs `{name}`, and it is not here. With PyInstaller, add `--collect-data asobu_ia_port`."
        ) from None


@dataclasses.dataclass
class Panel:
    shown: str
    can: list[str]
    """The other actions that it uses."""
    html: str | None
    """`None` if it is made of parts."""
    parts: list[Part]
    words: dict[str, str]
    border: bool
    described: list[dict[str, Any]] | None = None
    """`parts`, with what their actions say."""

    @property
    def uses(self) -> list[str]:
        return [self.shown, *self.can]

    @property
    def page(self) -> str:
        return _file("pieces.html") if self.html is None else self.html


Clicks = deque[tuple[str, Any, dict[str, Any]]]
"""The clicks of one conversation: the number that the page gave, what it was and what was answered."""


def find(port: "Port[Any]", name: str) -> Action | None:
    return port._find(name)


def check(port: "Port[Any]", panels: list[Panel]) -> None:
    """Raises `ValueError` if something is wrong in them, and gives each part what its action says."""
    for n, p in enumerate(panels):
        # So that it fails now if they are not here.
        _file("panel.js"), p.page
        shown = port._actions.get(p.shown)
        if shown is None or shown.kind != "read":
            raise ValueError(f"`{p.shown}` cannot have a panel: it has to be a `read` action of the app.")
        if any(q.shown == p.shown for q in panels[:n]):
            raise ValueError(f"`{p.shown}` has two panels.")
        if p.html is None:
            try:
                if wrong := [k for k in p.words if k not in WORDS]:
                    raise ValueError(f"it has no word `{wrong[0]}`.")
                p.described = [x._describe(p.shown, functools.partial(find, port)) for x in p.parts]
            except ValueError as e:
                raise ValueError(f"The panel of `{p.shown}`: {e}") from None
        for name in p.uses:
            a = find(port, name)
            if a is None or a.kind == "person_only" or (a.included and a.included not in ("undo", "changes")):
                raise ValueError(f"The panel of `{p.shown}` cannot use `{name}`.")
            if len(TWIN + name) > 64:
                raise ValueError(f"`{name}` is too long a name for a panel.")
            if name == ASKED or find(port, TWIN + name) or find(port, TWIN + ASKED):
                raise ValueError(f"With a panel, the port uses `{TWIN}{name}` itself.")
            if CLICK in a.schema()["properties"]:
                raise ValueError(f"`{name}`: with a panel, the port uses `{CLICK}`.")


def actions(port: "Port[Any]") -> list[Action]:
    """The ones that some page can use, each one once."""
    used = {n for p in port._panels for n in p.uses}
    return [a for a in port._all() if a.name in used]


def asks(port: "Port[Any]", read_only: bool) -> bool:
    return not read_only and any(a.changes for a in actions(port))


def announce(port: "Port[Any]", tools: list[dict[str, Any]], read_only: bool) -> None:
    """Adds to the list of tools what the chat's program needs to show the pages. Without a panel it stays as it is."""
    if not port._panels:
        return
    for t in tools:
        # Without this, a page could use every action.
        ui: dict[str, Any] = {"visibility": ["model"]}
        if (p := next((p for p in port._panels if p.shown == t["name"]), None)) is not None:
            ui["resourceUri"] = address(port, p)
        t["_meta"] = {"ui": ui}
    only_page = {"ui": {"visibility": ["app"]}}
    for a in actions(port):
        if read_only and a.changes:
            continue
        schema, hints = a.schema(), {"readOnlyHint": not a.changes}
        if a.changes:
            schema = schema | {"properties": schema["properties"] | {CLICK: {"type": "string", "maxLength": 64}}}
            if a.destructive is not None:
                hints["destructiveHint"] = a.destructive
        help = f"Only for the app's own panel. {a.help}"
        tools.append(
            {"name": TWIN + a.name, "description": help, "inputSchema": schema, "annotations": hints, "_meta": only_page}
        )
    if asks(port, read_only):
        tools.append(
            {
                "name": TWIN + ASKED,
                "description": "Only for the app's own panel. What is waiting for the person.",
                "inputSchema": {"type": "object", "properties": {}, "additionalProperties": False},
                "annotations": {"readOnlyHint": True},
                "_meta": only_page,
            }
        )


def capabilities(port: "Port[Any]") -> dict[str, Any]:
    return {"tools": {}, "resources": {}, "extensions": {EXTENSION: {}}} if port._panels else {"tools": {}}


def address(port: "Port[Any]", p: Panel) -> str:
    """With letters that are good in it. Another name with the same ones makes no difference: each app has its own
    conversation."""
    return f"ui://{re.sub('[^A-Za-z0-9]', '-', port.name).lower()}/{p.shown}.html"


def answer(port: "Port[Any]", method: str, uri: Any, read_only: bool) -> dict[str, Any] | None:
    """`resources/list`, `resources/templates/list` and `resources/read`. `None` if there is no such page."""

    def about(p: Panel) -> dict[str, Any]:
        meta = {"ui": {"prefersBorder": p.border}}
        return {"uri": address(port, p), "name": p.shown, "mimeType": PAGE_TYPE, "_meta": meta}

    if method == "resources/list":
        return {"resources": [about(p) for p in port._panels]}
    if method == "resources/templates/list":
        return {"resourceTemplates": []}
    p = next((p for p in port._panels if address(port, p) == uri), None)
    return None if p is None else {"contents": [about(p) | {"text": page(port, p, read_only)}]}


def page(port: "Port[Any]", p: Panel, read_only: bool) -> str:
    """The page of the app, with `panel.js` before anything of its own runs."""
    setup = {
        "name": port.name,
        "version": port.version,
        "shown": p.shown,
        "can": {a.name: a.changes for a in actions(port) if a.name in p.uses},
        "revision": port._said["revision"] if port._checked else None,
        "readOnly": read_only,
        "asks": asks(port, read_only),
        "chat": port._yes_in_chat and not port._state.in_memory,
        "parts": p.described,
        "words": p.words,
    }
    # So that no name can close the script.
    text = _json.dumps(setup).replace("<", "\\u003c")
    script, html = _file("panel.js").replace("/*SETUP*/null", text, 1), p.page
    at = after_head(html)
    return f"{html[:at]}<script>\n{script}</script>{html[at:]}"


def after_head(html: str) -> int:
    """Where the head of a page starts, or after its `doctype`, or the beginning. A page can be only a piece: the browser
    puts the rest."""
    for tag in ("<head", "<html", "<!doctype"):
        if m := re.search(rf"{tag}(?=[>\s])[^>]*>", html, re.IGNORECASE):
            return m.end()
    return 0


def from_page(port: "Port[Any]", client: str, read_only: bool, clicks: Clicks, name: str, args: dict[str, Any]) -> Any:
    """The answer to what a page asked for, or `None` if it is not one of its tools.

    The name of the way in is `panel`, and there is no chat: with one, a page could answer the question that the port
    sends to the person."""
    from ._port import NOT_ALLOWED, Caller, failed

    if not port._panels or not name.startswith(TWIN):
        return None
    name = name.removeprefix(TWIN)

    def words(a: Action, out: dict[str, Any]) -> dict[str, Any]:
        """What an included action gives has the words of this app, and what is around it, the usual ones."""
        return out | {"data": port._said.said(out["data"])} if a.included and out["ok"] else out

    def call(a: Action, args: dict[str, Any]) -> dict[str, Any]:
        # A page can do no more than the assistant of the same conversation. Otherwise a limit for `mcp` would be worth
        # nothing with a chat's program that offers the twins to the assistant.
        try:
            if not port._allowed(Caller(client, "mcp", read_only), a):
                raise Fail("not_allowed", NOT_ALLOWED)
        except Exception as e:
            return port._failure(a.name, e)
        return port._answer(Caller(client, PANEL, read_only), a.name, args)

    if name == ASKED and asks(port, read_only):
        out = call(port._included["requests"], {})
        if out["ok"]:
            for r in out["data"]["requests"]:
                # Only what the page needs.
                del r["asked_at"]
        return out
    a = next((a for a in actions(port) if a.name == name), None)
    if a is None:
        return None
    if not a.changes or CLICK not in args:
        return words(a, call(a, args))
    args = dict(args)
    click = args.pop(CLICK)
    if not isinstance(click, str) or not 1 <= len(click) <= 64:
        return failed(Fail("invalid_argument", f"`{CLICK}` has to be a short text."))
    for id, old, answer in clicks:
        if id == click:
            # It arrived the first time, and what got lost was the answer.
            if _json.same(old, [name, args]):
                return answer
            return failed(Fail("invalid_argument", f"That `{CLICK}` was for something else."))
    out = words(a, call(a, args))
    clicks.append((click, [name, args], out))
    return out


def is_for_page(port: "Port[Any]", message: Any) -> bool:
    """Whether a message can be answered while the assistant waits: it comes from a page, or is about one."""
    if not isinstance(message, dict):
        return False
    if message.get("method") in ("ping", "resources/list", "resources/templates/list", "resources/read"):
        return True
    params = message.get("params")
    name = params.get("name") if message.get("method") == "tools/call" and isinstance(params, dict) else None
    return isinstance(name, str) and name in {TWIN + n for n in (ASKED, *(a.name for a in actions(port)))}
