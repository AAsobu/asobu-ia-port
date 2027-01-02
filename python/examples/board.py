"""A board of notes that exists only while this program is open: nothing of it is saved."""

from dataclasses import dataclass, field
from typing import Annotated

from asobu_ia_port import Arg, Memory, Port, Show, data_folder


@dataclass
class Board:
    notes: list[str] = field(default_factory=list)


port = Port("board", "1.0", Memory(Board), folder=data_folder("board") / "port", guide="Notes for this moment.")


@port.read("list")
def all_notes(app: Board):
    """All the notes."""
    return {"notes": app.notes}


@port.change(destructive=False)
def add(app: Board, text: Annotated[str, Arg(max=500)]):
    """Adds a note at the end."""
    app.notes.append(text)


@port.ask(request=lambda app: Show(f"Remove these {len(app.notes)} notes", app.notes))
def clear(app: Board):
    """Removes every note."""
    app.notes.clear()


def add_mine(desk, text):
    with desk.change("add") as app:
        app.notes.append(text)


if __name__ == "__main__":
    port.run(show=lambda app: app.notes, commands={"add": add_mine})
