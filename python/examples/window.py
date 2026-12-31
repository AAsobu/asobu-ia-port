"""The same notes in a window, with tkinter. Copy `Requests`: it is the part that any window needs."""

import tkinter as tk
from dataclasses import dataclass, field
from tkinter import messagebox, ttk
from typing import Annotated

from asobu_ia_port import Arg, Desk, Fail, Port, Saved, Show, data_folder, visible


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


class Requests(ttk.LabelFrame):
    """What the assistants ask, one at a time, with its buttons always in sight."""

    def __init__(self, parent: tk.Misc, desk: Desk):
        super().__init__(parent, text="Nothing to answer")
        self.desk, self.now, self.drawn = desk, None, None
        self.yes = ttk.Button(self, text="Yes, once", command=lambda: self.press(desk.accept))
        self.no = ttk.Button(self, text="No", command=lambda: self.press(desk.reject))
        self.text = tk.Text(self, height=8, width=50, wrap="word", state="disabled")
        bar = ttk.Scrollbar(self, command=self.text.yview)
        self.text["yscrollcommand"] = bar.set
        self.yes.grid(row=1, column=0, padx=6, pady=6)
        self.no.grid(row=1, column=1, sticky="w")
        self.more = ttk.Label(self)
        self.more.grid(row=2, column=0, columnspan=2, sticky="w", padx=6)
        self.text.grid(row=0, column=0, columnspan=2, sticky="nsew")
        bar.grid(row=0, column=2, sticky="ns")
        self.columnconfigure(1, weight=1)

    def look(self) -> None:
        """Call it a few times each second, while it can be seen."""
        found = self.desk.requests()
        waiting = [r for r in found if r.answer == "pending"]
        accepted = [r.action for r in found if r.answer == "accepted"]
        if (waiting, accepted) != self.drawn:
            self.drawn, self.now = (waiting, accepted), waiting[0] if waiting else None
            self.draw(len(waiting), accepted)
        # Not until the person had time to read it, and got to the end of it.
        ended = self.text.yview()[1] >= 1
        ready = self.now is not None and ended and self.desk.can_accept(self.now.id)
        self.more["text"] = "" if ended else "There is more below: read it to the end to say yes."
        self.yes["state"] = "normal" if ready else "disabled"
        self.no["state"] = "normal" if self.now else "disabled"

    def draw(self, waiting: int, accepted: list[str]) -> None:
        said, r = [], self.now
        if r is not None:
            said += [r.text, "", "Asked by: " + ", ".join(f'"{visible(name)}"' for name in r.asked_by)]
            if r.reason:
                said.append(f'It says: "{r.reason}"')
        elif accepted:
            said.append(f"You said yes to: {', '.join(accepted)}. It is not done until the assistant goes on.")
        more = f" (1 of {waiting})" if waiting > 1 else ""
        self["text"] = f"An assistant asks{more}" if r else "Nothing to answer"
        self.text["state"] = "normal"
        self.text.delete("1.0", "end")
        self.text.insert("1.0", "\n".join(said))
        self.text["state"] = "disabled"

    def press(self, answer) -> None:
        try:
            answer(self.now.id)
        except Fail as e:
            messagebox.showinfo("Notes", e.message)


def window(desk: Desk[Notes]) -> None:
    root = tk.Tk()
    root.title("Notes")
    entry = ttk.Entry(root)
    entry.pack(fill="x", padx=8, pady=8)
    problem = ttk.Label(root, wraplength=380)
    problem.pack(fill="x", padx=8)
    # Before the list, so that if the window is small it is the list that shrinks.
    requests = Requests(root, desk)
    requests.pack(side="bottom", fill="x", padx=8, pady=8)
    undo = ttk.Button(root, text="Undo", command=lambda: do(desk.undo))
    undo.pack(side="bottom", anchor="w", padx=8, pady=8)
    notes = tk.Listbox(root, height=8)
    notes.pack(fill="both", expand=True, padx=8)

    def do(work) -> None:
        try:
            work()
        except Fail as e:
            messagebox.showinfo("Notes", e.message)

    def add_mine() -> None:
        with desk.change("add") as app:
            app.notes.append(entry.get())
        entry.delete(0, "end")

    def look() -> None:
        if desk.changed() or problem["text"]:
            mine = desk.read().notes
            notes.delete(0, "end")
            notes.insert("end", *mine)
        if root.state() == "iconic":
            desk.hidden()
        else:
            requests.look()

    def tick() -> None:
        root.after(200, tick)
        try:
            look()
            problem["text"] = ""
        except (Fail, OSError) as e:
            # It stays on the screen, and it tries again.
            problem["text"] = str(e)

    entry.bind("<Return>", lambda _: do(add_mine))
    tick()
    root.mainloop()


if __name__ == "__main__":
    port.run(window)
