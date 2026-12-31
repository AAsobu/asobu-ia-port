"""Short notes. You use it in this console, and an assistant can use it too."""

from dataclasses import dataclass, field
from typing import Annotated

from asobu_ia_port import Arg, Port, Saved, data_folder


@dataclass
class Notes:
    notes: list[str] = field(default_factory=list)


port = Port("notes", "1.0", Saved(data_folder("notes") / "notes.json", Notes), guide="Short notes, in order.")


@port.read("list")
def all_notes(app: Notes):
    """All the notes."""
    return {"notes": app.notes}


@port.change
def add(app: Notes, text: Annotated[str, Arg(max=500)]):
    """Adds a note at the end."""
    app.notes.append(text)


@port.ask
def clear(app: Notes):
    """Removes every note."""
    app.notes.clear()


port.person_only("print", "Prints the notes. In the File menu.")

if __name__ == "__main__":
    port.run(show=lambda app: app.notes)
