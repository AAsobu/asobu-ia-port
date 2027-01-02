"""The app that the cases in `conformance/` are about. As a program, it is one process of it, as an assistant starts it."""

import json
import os
import sys
from dataclasses import dataclass, field
from pathlib import Path
from typing import Annotated, Literal

sys.path.insert(0, str(Path(__file__).parents[1] / "src"))
from asobu_ia_port import Arg, Call, Fail, Port, Saved, Show


@dataclass
class Notes:
    notes: list[str] = field(default_factory=list)
    token: str = ""


Token = Annotated[str, Arg(secret=True)]


def make(folder: Path, setup: dict) -> Port[Notes]:
    setup = dict(setup)
    setup.pop("notes", None)
    working, panel = setup.pop("working", False), setup.pop("panel", False)

    def can_change(app: Notes) -> None:
        if working:
            raise Fail("job_running", "Later.")

    if "time_to_read" not in setup:
        setup["time_to_read"] = 0
    port = Port(
        "notes",
        "1",
        Saved(folder / "notes.json", Notes),
        folder=folder / "port",
        guide="Short notes.",
        secrets=["token"],
        can_change=can_change,
        status=lambda app: {"notes": len(app.notes)},
        yes_after=setup.pop("time_to_read"),
        **setup,
    )

    @port.read("list")
    def all_notes(app: Notes):
        """All the notes."""
        return {"notes": app.notes}

    @port.change
    def add(
        app: Notes,
        call: Call,
        text: Annotated[str, Arg(max=20)],
        times: Annotated[int, Arg(min=1, max=3)] = 1,
        end: bool = False,
        place: Literal["first", "last"] = "last",
        tags: list[str] = [],
    ):
        """Adds a note."""
        app.notes += [text] * times
        return {"args": call.args}

    @port.change
    def set_token(app: Notes, token: Token):
        """Keeps it."""
        app.token = token

    @port.change
    def broken(app: Notes):
        """Fails."""
        app.notes.append("half")
        raise Fail("on_purpose", "On purpose.")

    @port.change
    def keep(app: Notes, call: Call, n: int):
        """Leaves the first ones."""
        gone = len(app.notes) - max(n, 0)
        if gone > 1:
            call.need_yes(f"Remove {gone} notes")
        del app.notes[max(n, 0) :]

    def every_note(app: Notes) -> Show:
        return Show(f"Remove {len(app.notes)} notes", app.notes)

    def if_any(app: Notes) -> Show:
        if not app.notes:
            raise Fail("nothing_there", "There are no notes.")
        return every_note(app)

    @port.ask(request=if_any)
    def clear(app: Notes, note: str | None = None):
        """Removes every note."""
        app.notes.clear()

    @port.ask
    def log_in(app: Notes, token: Token):
        """Keeps it."""
        app.token = token

    @port.ask(request=lambda app: Show(f"Remove {len(app.notes)} notes", app.notes, only_in_app=True))
    def private(app: Notes):
        """Removes every note."""
        app.notes.clear()

    @port.ask(outside=True)
    def send(app: Notes, fail: bool = False):
        """Sends them."""
        with open(folder / "sent", "a") as f:
            f.write("x")
        if fail:
            raise Fail("on_purpose", "On purpose.")

    port.person_only("print", "Prints them.")
    if panel:
        port.panel("list", html="<p>", can=["add", "clear", "undo"])
    return port


if __name__ == "__main__":
    make(Path(os.environ["NOTES_FOLDER"]), json.loads(os.environ["NOTES_SETUP"])).run()
