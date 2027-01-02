"""The local MCP server: reads JSON-RPC messages and writes their answers. It speaks the revision of 2026-07-28, and
also the older ones, which start with a greeting. It only carries calls: the rules are in `_port.py`."""

import contextlib
import dataclasses
import queue
import threading
import time
from collections import deque
from collections.abc import Callable
from typing import TYPE_CHECKING, Any

from . import _chat, _json, _panel
from ._fail import Fail
from ._files import Presence
from ._io import Pipes
from ._port import Caller
from ._text import clip

if TYPE_CHECKING:
    from ._port import Port

MODERN = "2026-07-28"
LEGACY = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"]
META = "io.modelcontextprotocol/"
HELD = 64
"""How many messages are kept for after a `wait`. With more, it stops reading."""


class Wrong(Exception):
    def __init__(self, code: int, message: str, data: Any = None):
        super().__init__(message)
        self.error = {"code": code, "message": message} | ({} if data is None else {"data": data})


class Session:
    """One conversation, without caring how the messages travel."""

    def __init__(self, port: "Port[Any]", read_only: bool = False):
        self.port, self.read_only = port, read_only or port._read_only
        self.greeted, self.name = False, ""
        self.chat = _chat.Chat(port._lasts)
        self.clicks: _panel.Clicks = deque(maxlen=_panel.CLICKS)
        self.inbox: Inbox | None = None
        """Only where clicks can be answered while the assistant waits."""
        self.presence: Presence | None = None
        """Its place on the list of who is connected, if it has one."""

    def handle(self, message: str | bytes) -> str | None:
        """Answers one message, with one line of ASCII. None if it takes no answer."""
        try:
            v = _json.loads(message)
        except ValueError:
            return _json.dumps(_reply(None, error=Wrong(-32700, "This is not JSON in UTF-8.").error))
        if isinstance(v, list) and v and self.greeted:
            # Several in one message: 2025-03-26 has it, and nobody after.
            some = [a for x in v if (a := self._one(x)) is not None]
            return _json.dumps(some) if some else None
        out = self._one(v)
        return None if out is None else _json.dumps(out)

    def _one(self, v: Any) -> dict[str, Any] | None:
        if not isinstance(v, dict):
            return _reply(None, error=Wrong(-32600, "One object for each message.").error)
        method, id = v.get("method"), v.get("id")
        if not isinstance(method, str):
            # An answer to something never asked is ignored; the rest is a mistake.
            if "result" in v or "error" in v:
                return None
            return _reply(None, error=Wrong(-32600, "It has no method.").error)
        if "id" not in v:
            # Notifications take no answer, and everything is over by the time a cancellation arrives.
            return None
        if not isinstance(id, (str, int)) or isinstance(id, bool) or v.get("jsonrpc") != "2.0":
            return _reply(None, error=Wrong(-32600, "It is not a JSON-RPC 2.0 request.").error)
        try:
            params = v.get("params", {})
            if not isinstance(params, dict):
                raise Wrong(-32602, "`params` has to be an object.")
            return _reply(id, result=self._answer(method, params))
        except Wrong as e:
            return _reply(id, error=e.error)
        except OSError as e:
            return _reply(id, error=Wrong(-32603, f"A file could not be used: {e.strerror or type(e).__name__}.").error)

    def _answer(self, method: str, p: dict[str, Any]) -> dict[str, Any]:
        about = {"name": self.port.name, "version": self.port.version}
        if method == "initialize":
            self.greeted, self.name = True, _name(p.get("clientInfo"))
            self._present(self.name)
            asked = p.get("protocolVersion")
            return {
                "protocolVersion": asked if asked in LEGACY else LEGACY[0],
                "capabilities": _panel.capabilities(self.port),
                "serverInfo": about,
                "instructions": self._instructions(),
            }
        meta = p.get("_meta")
        meta = meta if isinstance(meta, dict) else {}
        modern, name = META + "protocolVersion" in meta, self.name
        if modern:
            version = meta[META + "protocolVersion"]
            if not isinstance(version, str):
                raise Wrong(-32602, f"`{META}protocolVersion` has to be a text.")
            if version != MODERN:
                raise Wrong(-32022, "Unsupported protocol version.", {"supported": [MODERN], "requested": version})
            name = _name(meta.get(META + "clientInfo"))
            self._present(name)
        if not self.greeted and not modern or modern and not isinstance(meta.get(META + "clientCapabilities"), dict):
            raise Wrong(-32602, f"`_meta` has to carry `{META}protocolVersion` and `{META}clientCapabilities`.")
        out: dict[str, Any]
        if method == "server/discover" and modern:
            can = _panel.capabilities(self.port)
            out = {"supportedVersions": [MODERN], "capabilities": can, "instructions": self._instructions()}
            out["_meta"] = {META + "serverInfo": about}
        elif method == "ping" and not modern:
            out = {}
        elif method == "tools/list":
            if p.get("cursor") is not None:
                raise Wrong(-32602, "There is only one page.")
            out = {"tools": self._tools()}
        elif method == "tools/call":
            out = self._tool(p, name, modern and _chat.able(meta[META + "clientCapabilities"]))
        elif self.port._panels and method in ("resources/list", "resources/templates/list", "resources/read"):
            found = _panel.answer(self.port, method, p.get("uri"), self.read_only)
            if found is None:
                raise Wrong(-32602, "There is no such page.")
            out = found
        else:
            raise Wrong(-32601, "Unknown method.")
        if modern:
            out.setdefault("resultType", "complete")
            if method != "tools/call":
                out |= {"ttlMs": 60_000, "cacheScope": "private"}
        return out

    def _present(self, name: str) -> None:
        if self.presence is not None:
            self.presence.named(name)

    def _instructions(self) -> str:
        return f"Controls {self.port.name} on this computer, under the limits its owner set. " + self.port._said.text(
            "Call `status` first; `help` "
            "has the guide. If something answers `needs_person`, tell the person what to accept and where: in the app's "
            "own window or console, not in the chat. Then do what that answer says."
        )

    def _tools(self) -> list[dict[str, Any]]:
        out = []
        for a in self.port._all():
            if a.kind == "person_only" or (self.read_only and a.changes):
                continue
            hints = {"readOnlyHint": not a.changes}
            if a.changes and a.destructive is not None:
                hints["destructiveHint"] = a.destructive
            help = f"{a.help} The person has to accept it first." if a.kind == "ask" else a.help
            out.append({"name": a.name, "description": help, "inputSchema": a.schema(), "annotations": hints})
        _panel.announce(self.port, out, self.read_only)
        return out

    def _tool(self, p: dict[str, Any], client: str, able: bool) -> dict[str, Any]:
        name, args = p.get("name"), p.get("arguments")
        if not isinstance(name, str):
            raise Wrong(-32602, "`name` is missing.")
        if args is None:
            args = {}
        if not isinstance(args, dict):
            raise Wrong(-32602, "`arguments` has to be an object.")
        client = client or "(no name)"
        clicked = _panel.from_page(self.port, client, self.read_only, self.clicks, name, args)
        if clicked is not None:
            return _told(clicked, clicked["ok"])
        known = self.port._find(name) is not None
        asking = self.chat.call(able, name, args, p) if self.port._yes_in_chat and not self.read_only else None
        out = self.port._answer(Caller(client, "mcp", self.read_only, asking, pause=self._meanwhile), name, args)
        if asking is not None and (question := self.chat.ask(asking, name, args, out)) is not None:
            return question
        if not known:
            raise Wrong(-32602, out["error"]["message"])
        return _told(self.port._tell(name, out), out["ok"])

    def _meanwhile(self, seconds: float) -> bool:
        """Lets them go by, or less if a page asked for something: that may be what the assistant waits for."""
        # Taken out, so that what is answered here cannot come here again.
        inbox, self.inbox = self.inbox, None
        if inbox is None:
            time.sleep(seconds)
            return True
        try:
            end = time.monotonic() + seconds
            while len(inbox.held) < HELD:
                try:
                    line = inbox.lines.get(timeout=max(0, end - time.monotonic()))
                except queue.Empty:
                    return True
                if isinstance(line, bytes) and self._is_for_page(line):
                    inbox.pipes.write(self.handle(line) or "")
                    return True
                # The assistant's turn comes when `wait` is over.
                inbox.held.append(line)
                if line is None:
                    return False
            time.sleep(max(0, end - time.monotonic()))
            return True
        finally:
            self.inbox = inbox

    def _is_for_page(self, line: bytes) -> bool:
        try:
            v = _json.loads(line)
        except ValueError:
            return False
        # Without a number it takes no answer.
        return isinstance(v, dict) and "id" in v and _panel.is_for_page(self.port, v)


Line = bytes | Wrong | OSError | None
"""One message as it came, or what is wrong with it. None when the input ends."""


@dataclasses.dataclass
class Inbox:
    """What another thread reads, so that a click does not have to wait until `wait` is over."""

    pipes: Pipes
    longest: int
    lines: "queue.Queue[Line]" = dataclasses.field(default_factory=lambda: queue.Queue(HELD))
    held: "deque[Line]" = dataclasses.field(default_factory=deque)
    """Came while the assistant waited, and is not from a page."""

    def read(self) -> None:
        while True:
            line: Line
            try:
                line = _next(self.pipes, self.longest)
            except OSError as e:
                line = e
            self.lines.put(line)
            if line is None or isinstance(line, OSError):
                return

    def next(self) -> Line:
        return self.held.popleft() if self.held else self.lines.get()


def _told(out: dict[str, Any], good: bool) -> dict[str, Any]:
    """The answer of a tool."""
    text = {"type": "text", "text": _json.dumps(out, ascii=False)}
    return {"content": [text], "structuredContent": out, "isError": not good}


def _name(info: Any) -> str:
    name = info.get("name") if isinstance(info, dict) else None
    return clip(name, 40) if isinstance(name, str) else ""


def _reply(id: Any, **what: Any) -> dict[str, Any]:
    return {"jsonrpc": "2.0", "id": id, **what}


def serve(port: "Port[Any]", args: list[str], pipes: Pipes) -> bool:
    if args not in ([], ["--read-only"]) or pipes.input is None:
        import sys

        print(f"Use: {port._words[1]} [--read-only], with somebody at the other end.", file=sys.stderr)
        return False
    session, read = Session(port, bool(args)), lambda: _next(pipes, port._max_message)
    if port._panels:
        session.inbox = inbox = Inbox(pipes, port._max_message)
        threading.Thread(target=inbox.read, daemon=True).start()
        read = inbox.next
    # Being on the list is only to show it.
    with contextlib.suppress(OSError, Fail):
        session.presence = port._files.connect(session.read_only)
    try:
        _talk(session, read, pipes)
    finally:
        if session.presence is not None:
            session.presence.close()
    return True


def _talk(session: Session, read: Callable[[], Line], pipes: Pipes) -> None:
    while (line := read()) is not None:
        if isinstance(line, OSError):
            raise line
        if isinstance(line, Wrong):
            answer: str | None = _json.dumps(_reply(None, error=line.error))
        else:
            answer = session.handle(line) if line.strip() else None
        if answer is not None:
            pipes.write(answer)


def _next(pipes: Pipes, most: int) -> Line:
    assert pipes.input is not None
    line = pipes.input.readline(most + 1)
    if len(line) > most and not line.endswith(b"\n"):
        while line and not line.endswith(b"\n"):
            line = pipes.input.readline(most)
        return Wrong(-32600, f"A message takes at most {most} bytes.")
    return line or None
