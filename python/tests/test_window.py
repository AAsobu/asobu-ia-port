"""The example with a window, in a real one: its buttons are pressed while an assistant calls from another process."""

import json
import os
import subprocess
import sys
import time
import unittest
from pathlib import Path

from common import QUIET, Case

EXAMPLES = Path(__file__).parents[1] / "examples"
# Runs the example, and somebody who presses its buttons.
PERSON = r"""
import json, runpy, subprocess, sys, time, tkinter as tk
from tkinter import ttk
example, python = sys.argv[1], sys.argv[2]
sys.argv = [example]
quiet = json.loads(sys.stdin.readline())

def ai(*args):
    p = subprocess.run([python, example, "ai", *args], stdin=subprocess.DEVNULL, capture_output=True, timeout=30, **quiet)
    return json.loads(p.stdout)

def all_of(w, kind):
    out = [w] if type(w) is kind else []
    for c in w.winfo_children():
        out += all_of(c, kind)
    return out

def steps(root):
    def button(text):
        return next((b for b in all_of(root, ttk.Button) if b["text"] == text), None)
    def notes():
        return list(all_of(root, tk.Listbox)[0].get(0, "end"))
    entry = all_of(root, ttk.Entry)[0]
    entry.insert(0, "mine")
    entry.focus_force()
    root.update()
    entry.event_generate("<Return>")
    yield lambda: notes() == ["mine"]
    assert ai("add", "text=its")["ok"]
    yield lambda: notes() == ["mine", "its"]
    assert ai("--name", "Robot", "clear", "reason=tidy")["error"]["code"] == "needs_person"
    said = lambda: all_of(root, tk.Text)[0].get("1.0", "end")
    yield lambda: "Remove these 2 notes" in said()
    assert '"mine"' in said() and '"Robot"' in said() and '"tidy"' in said(), said()
    # Too soon: it does nothing.
    button("Yes, once").invoke()
    assert ai("clear")["error"]["code"] == "needs_person"
    yield lambda: str(button("Yes, once")["state"]) == "normal"
    if "PAUSE" in __import__("os").environ:
        end = time.monotonic() + 8
        yield lambda: time.monotonic() > end
    button("Yes, once").invoke()
    yield lambda: "You said yes to: clear" in said()
    assert ai("clear")["ok"]
    yield lambda: notes() == []
    assert ai("undo")["error"]["code"] == "needs_person"
    yield lambda: '- Comes back to `notes`: "mine"\n- Comes back to `notes`: "its"' in said()
    assert "back_to" not in said() and "change" not in said(), said()
    button("No").invoke()
    button("Undo").invoke()
    yield lambda: notes() == ["mine", "its"]
    assert ai("clear")["error"]["code"] == "needs_person"
    yield lambda: str(button("No")["state"]) == "normal"
    button("No").invoke()
    assert ai("clear")["error"]["code"] == "rejected_by_person"
    # With a lot to read and little room, the buttons are still there.
    for i in range(3):
        ai("add", f"text=long {i} " + "x" * 480)
    ai("clear")
    yield lambda: "Remove these 5 notes" in said()
    root.geometry("420x380")
    root.update()
    assert button("Yes, once").winfo_ismapped() and button("No").winfo_ismapped()
    # And no yes until it was read to the end.
    end = time.monotonic() + 1.5
    yield lambda: time.monotonic() > end
    assert str(button("Yes, once")["state"]) == "disabled" and str(button("No")["state"]) == "normal"
    all_of(root, tk.Text)[0].yview_moveto(1)
    yield lambda: str(button("Yes, once")["state"]) == "normal"
    from pathlib import Path
    file = next(Path(__import__("os").environ["HOME"]).rglob("notes.json"))
    whole = file.read_bytes()
    file.write_bytes(b"{oops")
    ai("requests")
    (file.parent / "notes.ia-port/last_change").write_text("x")
    yield lambda: any("bad_file" in str(l["text"]) for l in all_of(root, ttk.Label))
    file.write_bytes(whole)
    yield lambda: not any("bad_file" in str(l["text"]) for l in all_of(root, ttk.Label))

def mainloop(root, n=0):
    todo, end = steps(root), [time.monotonic() + 30]
    now = [next(todo)]
    def look():
        try:
            if now[0]():
                now[0], end[0] = next(todo), time.monotonic() + 30
            assert time.monotonic() < end[0], "it never happened"
        except StopIteration:
            print("done", flush=True)
            root.destroy()
            return
        except BaseException:
            import traceback
            traceback.print_exc()
            root.destroy()
            return
        root.after(50, look)
    root.after(50, look)
    real(root, n)

real, tk.Tk.mainloop = tk.Tk.mainloop, mainloop
runpy.run_path(example, run_name="__main__")
"""


class Window(Case):
    def setUp(self):
        super().setUp()
        try:
            import tkinter

            tkinter.Tk().destroy()
        except Exception as e:
            self.skipTest(f"no windows here: {type(e).__name__}")
        src = str(Path(__file__).parents[1] / "src")
        self.env = os.environ | {"PYTHONPATH": src, "PYTHONDONTWRITEBYTECODE": "1"}
        self.env |= dict.fromkeys(("USERPROFILE", "HOME", "XDG_DATA_HOME"), str(self.folder))

    def test_a_real_one(self):
        self.press(sys.executable)

    def test_without_a_console(self):
        w = Path(sys.executable).with_name("pythonw.exe")
        if not w.exists():
            self.skipTest("there is no pythonw here")
        self.press(str(w))

    def press(self, python: str):
        code = self.folder / "person.py"
        code.write_text(PERSON)
        args = [python, str(code), str(EXAMPLES / "window.py"), python]
        p = subprocess.run(args, input=json.dumps(QUIET) + "\n", text=True, capture_output=True, env=self.env, timeout=90)
        self.assertEqual((p.stdout, p.stderr), ("done\n", ""))

    def test_a_second_window(self):
        example = str(EXAMPLES / "window.py")
        first = subprocess.Popen([sys.executable, example], env=self.env, **QUIET)
        try:
            end = time.monotonic() + 20
            while time.monotonic() < end:
                p = subprocess.run([sys.executable, example, "ai", "status"], env=self.env, capture_output=True, **QUIET)
                if json.loads(p.stdout)["data"]["window_open"]:
                    break
            second = subprocess.run([sys.executable, example], env=self.env, capture_output=True, timeout=20, **QUIET)
            self.assertEqual(second.returncode, 1)
            self.assertIn(b"already open", second.stderr)
        finally:
            first.kill()
            first.wait()


if __name__ == "__main__":
    unittest.main()
