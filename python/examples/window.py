"""The same notes in a window, with tkinter. Copy `Requests`: it is the part that any window needs."""

import tkinter as tk
from dataclasses import dataclass, field
from tkinter import messagebox, ttk
from typing import Annotated

from asobu_ia_port import Arg, Desk, Fail, Port, Saved, Show, data_folder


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


@port.ask(request=lambda app: Show(f"Remove these {len(app.notes)} notes", app.notes))
def clear(app: Notes):
    """Removes every note."""
    app.notes.clear()


class Requests(ttk.Frame):
    """What the assistants ask, with its buttons."""

    def __init__(self, parent: tk.Misc, desk: Desk):
        super().__init__(parent)
        self.desk, self.drawn, self.yes = desk, None, {}

    def look(self) -> None:
        """Call it a few times each second, while it can be seen."""
        found = self.desk.requests()
        if found != self.drawn:
            self.drawn, self.yes = found, {}
            for old in self.winfo_children():
                old.destroy()
            for r in found:
                self.draw(r)
        for id, button in self.yes.items():
            # Not until the person had time to read it.
            button["state"] = "normal" if self.desk.can_accept(id) else "disabled"

    def draw(self, r) -> None:
        box = ttk.LabelFrame(self, text={"pending": "An assistant asks", "accepted": "Accepted"}.get(r.answer, "Refused"))
        box.pack(fill="x", pady=4)
        said = [r.text, "", f"Asked by: {', '.join(map(ascii, r.asked_by))}"]
        if r.reason:
            said.append(f'It says: "{r.reason}"')
        ttk.Label(box, text="\n".join(said), wraplength=380, justify="left").pack(anchor="w", padx=6, pady=4)
        if r.answer == "pending":
            self.yes[r.id] = ttk.Button(box, text="Yes, once", command=lambda: self.press(self.desk.accept, r.id))
            self.yes[r.id].pack(side="left", padx=6, pady=6)
            ttk.Button(box, text="No", command=lambda: self.press(self.desk.reject, r.id)).pack(side="left")
        elif r.answer == "accepted":
            ttk.Label(box, text="Not done yet: the assistant has to go on.").pack(anchor="w", padx=6, pady=4)

    def press(self, answer, id: str) -> None:
        try:
            answer(id)
        except Fail as e:
            messagebox.showinfo("Notes", e.message)
        self.look()


def window(desk: Desk[Notes]) -> None:
    root = tk.Tk()
    root.title("Notes")
    root.geometry("420x480")
    entry = ttk.Entry(root)
    entry.pack(fill="x", padx=8, pady=8)
    notes = tk.Listbox(root, height=8)
    notes.pack(fill="both", expand=True, padx=8)
    requests = Requests(root, desk)

    def do(work) -> None:
        try:
            work()
        except Fail as e:
            messagebox.showinfo("Notes", e.message)

    def add_mine(_event=None) -> None:
        with desk.change("add") as app:
            app.notes.append(entry.get())
        entry.delete(0, "end")

    entry.bind("<Return>", lambda _: do(add_mine))
    ttk.Button(root, text="Undo", command=lambda: do(desk.undo)).pack(anchor="w", padx=8, pady=8)
    requests.pack(fill="x", padx=8)

    def tick() -> None:
        root.after(200, tick)
        if desk.changed():
            notes.delete(0, "end")
            notes.insert("end", *desk.read().notes)
        if root.state() == "iconic":
            desk.hidden()
        else:
            requests.look()

    tick()
    root.mainloop()


if __name__ == "__main__":
    port.run(window)
