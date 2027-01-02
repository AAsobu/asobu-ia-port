# Asobu IA-Port for Python

[Español](https://github.com/AAsobu/asobu-ia-port/blob/main/docs/python-es.md) · [简体中文](https://github.com/AAsobu/asobu-ia-port/blob/main/docs/python-zh.md)

Let a person's AI assistant use your desktop app, under rules your app enforces.

It is for programs that a person opens on their own computer: a window, a tool in a terminal, a packed `.exe`. **It is not for web pages or servers**: the person who gives permission is the one sitting in front of the program.

You say what an assistant may do. The port adds a command line and a local MCP server, and takes care of:

- **Permissions**: each action is free to use, needs the person's yes, or is only for the person.
- **Not overwriting** what the person changed meanwhile.
- **Undo**, field by field, without touching anything newer.
- **History** and a **list of activity**, for your window to show.

It is written in Python only, with nothing else to install. There is no network code: the assistant starts your own program a second time. It works with any assistant that can run a command or speak MCP. Needs Python 3.11.

It is younger than [the one for Rust](https://github.com/AAsobu/asobu-ia-port), and has nearly all that it has. See [what it does not have yet](#what-it-does-not-have-yet).

## Your app in 10 minutes

**1. Install it.** In a terminal, in the folder of your app:

```powershell
py -m venv .venv
.venv\Scripts\python -m pip install asobu-ia-port
```

On Linux and macOS, it is `python3 -m venv .venv` and `.venv/bin/python`. To install it without [PyPI](https://pypi.org/project/asobu-ia-port/), download the `.whl` from the [releases](https://github.com/AAsobu/asobu-ia-port/releases) and write its name instead of `asobu-ia-port`.

**2. Write it.** This is a whole app, `notes.py`:

```python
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
```

- **Your data** is a dataclass, or a `dict` or a `list` of plain JSON. Say what is inside, as in `list[str]` or `list[Task]`: without that, something that would not come back the same is refused with `cannot_save`. `Saved` keeps it in one JSON file, which is created at the first change. If the file exists but cannot be understood, everything fails with `bad_file` and the file is left alone.
- **`data_folder("notes")`** is a folder of the person for this app: `C:\Users\you\.notes` on Windows. Use it or another full path, because an assistant may start your app from any folder. **On Windows, do not keep data in `AppData`**: some assistants' programs get another one from Windows, so the person and the assistant would see different data, and requests would never reach the person. The port keeps its own files beside yours, in `notes.ia-port`.
- **Each action** is a normal function. Its docstring is what the assistant reads, and its annotations are what it can send.
- **`guide`** is what an assistant should know of the whole app. One sentence is enough for a simple one. [How to write a longer one](https://github.com/AAsobu/asobu-ia-port/blob/main/docs/app-guide.md).

**3. Try it.**

```powershell
.venv\Scripts\python notes.py ai add text="Buy milk"
.venv\Scripts\python notes.py ai list
```

To see a permission, run `.venv\Scripts\python notes.py` in another terminal: that is the person's side. Call `ai clear`, answer `yes` there, and call it again.

Every answer is one line of JSON: `{"ok": true, "data": ..., "revision": ...}` or `{"ok": false, "error": {"code": ..., "message": ...}}`. `ai help` tells an assistant all it needs. Windows PowerShell 5 takes away the quotes inside an argument, so text with quotes goes in like this:

```powershell
'{"text": "Read \"Dune\""}' | .venv\Scripts\python notes.py ai add --json -
```

**4. Connect an assistant.** Its MCP settings take a command and its arguments. Use full paths, and the Python of your virtual environment: with it there is nothing to activate.

```json
{
  "command": "C:\\path\\to\\your\\app\\.venv\\Scripts\\python.exe",
  "args": ["C:\\path\\to\\your\\app\\notes.py", "mcp"]
}
```

Add `"--read-only"` at the end for a connection that can never change anything.

## The four kinds of action

| | What happens |
|---|---|
| `@port.read` | Runs. It gets a copy, so it cannot change your data by accident |
| `@port.change` | Runs, is saved, and can be undone |
| `@port.ask` | Does nothing until the person accepts. Then the assistant calls again and it runs once. The yes is only for that action, those arguments and what was shown |
| `port.person_only(name, help)` | Never runs. The assistant is told to tell the person, so say where it is in your app |

An action gets your data first. Change it there, and return what the assistant should know, or nothing. The port adds `help`, `status`, `requests`, `changes`, `undo` and `wait`.

| Annotation | The assistant sends |
|---|---|
| `str`, `int`, `float`, `bool` | That |
| `list[str]` | Several texts |
| `Literal["first", "last"]`, or an `Enum` of texts | One of them |
| `int = 1`, `str \| None = None` | It can be left out |
| `Annotated[str, Arg(max=500)]` | With limits (`min`, `max`), a description (`help`), or `secret=True` |

- **To refuse**, `raise Fail("no_such_note", "There is no note 7.")`. The assistant sees both, and nothing is saved.
- **To say exactly what is asked**, give a function: `@port.ask(request=lambda app: Show(f"Remove {len(app.notes)} notes", app.notes))`. It can also take the arguments of the action, by their names. Leave secrets out of it.
- **To ask only sometimes**, add a parameter `call: Call` to a `change`, and use `call.need_yes("Remove 12 notes")` before doing anything, and before starting any thread. If part of it can be done without the yes, `call.request(...)` does not stop your code: do what needs the yes only if it gives `"accepted"`, and if it gives `"pending"`, say in your answer what is left. A question [in the chat](#a-yes-in-the-chat) only goes out if your action fails, so there use `need_yes`. `call.reason` is why the assistant wants it, in its own words.
- **For what is not in your data**, such as sending something or opening a program, use `outside=True`. There is no undo for it, so consider `ask`. Your data is not saved in it: note there what was sent with another action.
- **Actions in a class**: declare them from an object, `port.change(self.add)`.
- **Secrets**: mark the argument, `Arg(secret=True)`, and the field that keeps it, `Port(..., secrets=["token"])`. Your own file still has it. Mark both: with only one, the other way in can still show it.

## The person's side

**In a terminal**, `port.run()` is enough. `show` says what to print of your data, and `commands={"add": add_mine}` adds yours: each one gets the desk and what was typed after it.

**With a window**, give a function: `port.run(window)`. It gets the `desk`, and the program ends when it does. [`examples/window.py`](https://github.com/AAsobu/asobu-ia-port/blob/main/python/examples/window.py) is this app with tkinter; its class `Requests` can go into any tkinter window. No threads are needed, and no `asyncio`: look a few times each second, with `after` or the timer that your library has.

```python
def tick():
    root.after(200, tick)
    if desk.changed():
        draw(desk.read())          # an assistant may have changed it
    for r in desk.requests():      # only while they can be seen
        ...                        # r.text whole, and then the buttons:
                                   # desk.accept(r.id), desk.reject(r.id), desk.block(r.action)
```

- **Save only like this**, and make the changes inside. It reads your data again first, so you and an assistant do not overwrite each other:

  ```python
  with desk.change("add") as app:
      app.notes.append(text)
  ```

- **Accepting runs nothing**: the assistant has to call again. Requests and permissions end when the window closes, so keep it open.
- A yes counts only after 0.8 seconds on the screen, so that a second click cannot accept something unread. `desk.can_accept(r.id)` says when.
- `r.reason` and `r.asked_by` are the assistant's own words. Show them in quotes.
- **To refuse only one topic**, such as one profile and not the rest, say what each request is about, `Show(..., topic=profile.name)`, and give the person a button with `desk.block(r.action, r.topic)`. Take the topic from your data and not from what the assistant wrote: written in another way, it would be another topic. `desk.blocked()` and `desk.blocked_topics()` say what is blocked, and `desk.unblock(action, topic)` takes it back.
- `desk.connections()` says who is connected by MCP now, and `desk.activity()` the last 20 calls, without arguments nor values. The names are those that they gave: nobody checked them. `Port(..., activity=0)` keeps none.
- `desk.undo()`, `desk.changes()` and `desk.history()` are for the person too. What cannot be done raises `Fail`: show its `message`. `desk.read()` does too, if the file is damaged.

If your app already has its own start, call `port.run_from_args()` before opening anything, and then `with port.desk() as desk:`.

## Only if you need it

### A yes in the chat

For an app whose window is often closed, or that has none:

```python
port = Port(..., yes_in_chat=True)
```

Your actions stay as they are. When one needs a yes and no window or console of your app is open, the assistant's program shows the question in the chat, with a box. Only sending it ticked is a yes, and it is good for that one call. With a window open, it is asked only there.

**Who gives that yes** is whatever the program that started your app says. A normal chat asks the person. But another program, also an assistant with a command line, can start your app and answer yes itself, and some chats can be set up to answer alone. It avoids mistakes; it does not protect. So it is off unless you turn it on. For what cannot be taken back, use `person_only`, or `Show(..., only_in_app=True)`, which is never asked in the chat.

It needs MCP 2026-07-28 and a program that can show forms. With another one the assistant gets `cannot_ask`, and the person can open your app and answer there. [What each answer does](https://github.com/AAsobu/asobu-ia-port/blob/main/docs/chat.md) is the same as in the version for Rust.

### A panel in the chat

Some chats can show a small page of your app, to tick or move things in it. It is experimental, and it may change in a later version.

Panels came in version 0.2.0. If yours is older, close what is using your app and run `.venv\Scripts\python -m pip install -U asobu-ia-port`.

In the app above, add `Part` to what you import, change the `list` action for this one, and put the panel after all the actions, before `if __name__`:

```python
@port.read("list")
def all_notes(app: Notes):
    """All the notes."""
    return {"notes": [{"text": text} for text in app.notes]}

port.panel("list", [
    Part.list("notes", Part.text("{text}")),
    Part.field("add", "text", label="New note"),
])
```

When an assistant uses `list`, the chat shows the notes and a box to add another. The chat asks what your app has only when it connects: after changing the panel, connect it again. A chat that cannot show pages gives the same data as text.

**To see that it works**, ask in a new conversation: "Show me my notes." If only text comes out, `.venv\Scripts\python notes.py ai help` has to say "came through the app's page" in its `rules`. If it does not, the panel is missing or the version is older. If it does, what is left is the chat: [what to look at](https://github.com/AAsobu/asobu-ia-port/blob/main/docs/panel.md#see-it-in-the-chat).

- **A text with braces shows data**, `"{done} of {total}"`. In a list, a table or a board, the names are those of each row, so each row is a `dict` or a dataclass.
- **A control is an action and one of its arguments**, with the limits and options that it already has. The other required arguments come from the data with the same name, or from `fixed={"done": True}`. Say which row with something that stays with it, such as a number of its own, never with its place in the list.
- **The chat may ask for permission** for each thing that the panel does, reading included, or stop a click. That permission is the chat's: it is not the yes of an `ask`. [What the person can do](https://github.com/AAsobu/asobu-ia-port/blob/main/docs/panel.md#when-the-chat-asks-for-permission).
- **A click is never a yes.** An `ask` still waits for the person in your window or console. It cannot do more than the assistant of that conversation, and only what the panel names. `via` is then `panel`.

| To show | To change something |
|---|---|
| `Part.heading(text)`, `Part.text(text, dim=True)` | `Part.button(action, label)`, also `undo` |
| `Part.figure(text, label)` | `Part.check(action, argument)` |
| `Part.bar(name, max="total", low=(30, "Low"))` | `Part.choice(action, argument, options={"week": "A week"})` |
| `Part.chart(rows, x, y, bars=True)` | `Part.slider(action, argument)`, with `min` and `max` |
| `Part.table(rows, {"Product": part})`, `Part.list(rows, *parts)` | `Part.field(action, argument)`. To change a text that is there, `value="name"` |
| `Part.board(rows, column, *parts, options=...)` | The same, with `moves="move_card"` |
| `Part.row(*parts)`, `Part.section(title, *parts)` | |

A wrong name of an action stops the start and says which one. A wrong name in the data only shows with data: call `port.check_panels()` in a test of your app. `words={"send": "Enviar"}` says in another language what the panel says by itself.

For what the parts do not do, write the page: `port.panel("list", html=page, can=["add"])`. What goes in it is the same for every language: [A page of your own](https://github.com/AAsobu/asobu-ia-port/blob/main/docs/panel.md#with-a-page-of-your-own).

Examples: [`panel.py`](https://github.com/AAsobu/asobu-ia-port/blob/main/python/examples/panel.py), a list to tick, and [`cards.py`](https://github.com/AAsobu/asobu-ia-port/blob/main/python/examples/cards.py), a board.

### Following your app

An assistant can already `wait` for a change. On the command line there is also `ai follow`, which goes on writing one line for each thing that happens, for one hour or `seconds=60`:

```powershell
.venv\Scripts\python notes.py ai follow seconds=60
```

`event` says what each line is: `start`, `change` and `data` come with what `status` answers, `error` when your data cannot be read, `alive` after a minute with no news, and `end`. You do not have to write anything for it. What it tells about your app is what you give in `status`:

```python
def status(app: Copies) -> Status:
    return Status({"file": app.file}, "live" if app.file else "standby", quiet={"percent": app.percent})

port = Port(..., status=status, unwatched=["percent"])
```

- **`quiet`** is for what moves all the time. It is told every 10 seconds at most, in a line `data`, and it does not end a `wait`.
- **`unwatched`** is the same for a field of your data, `percent` or `jobs.*.percent`. Without it, each step makes another `revision`, and what an assistant read is never good by the time it sends a change.
- `follow=Follow(check=0.5)` changes the times, and `follow=None` takes away both `follow` and `wait`.

### Limits for each assistant

```python
def limits(who: Caller):
    if who.by == "claude-code":
        return "all"
    return ["list", "add"]

port = Port(..., access=limits)
```

It gives `"all"`, `"read"`, `"nothing"`, or a list with the names of some actions. `help`, `status` and `wait` do not have to be in it. With a panel that has an `ask`, put `requests` in it: the page uses it to know what the person answered. An assistant that calls something else gets `not_allowed`. It only takes away: an `ask` still asks, and `person_only` stays for the person.

`who.by` is the name that the assistant gave, or `(no name)`; to see how each one calls itself, let it do something and look at `by` in `desk.history()`. And **nobody checks it**: an assistant can call itself anything. This keeps things tidy, and it does not protect. So give the least to a name you do not know, and keep `ask` for what matters. `who.via` is `mcp`, `cli`, or `panel` for a page of your app in a chat, which can do only what both `panel` and `mcp` can.

### Other words

```python
port = Port(..., words={"undo": "revert", "needs_person": "ask_user"})
port.run(words={"yes": "si", "pending": "TE TOCA"})
```

The first ones are what an assistant sees of the port: the names of the included actions and their arguments, the keys of an answer and the codes. What your actions return stays as it is, and so does what each thing does. A page of your own gets these words only inside the `data` of `undo` and `changes`. With `Memory`, what `result` brings keeps the usual keys inside `data`. Where you name an included action, in `access` or in `can`, use its new name. To change `ai` and `mcp`, it is `start_words=("robot", "robot-mcp")`.

The second ones are what the console says to the person, for another language. They are also an argument of `desk.console`. Two that would be the same, or a `yes` called like another command, stop the start with an error that says which.

### Other limits

All of these are arguments of `Port`. Without them it works as the rest of this guide says.

- **`history`** is `"fields"`: who, what, when and which fields. With `"values"`, `desk.history()` also has what was sent and the values before and after, except what you marked as secret, and they stay in a file. An argument such as `value`, which can carry a secret or something else, is written as it came: mark it with `Arg(secret=True)`. With `"nothing"` there is no history: nobody can tell later what an assistant did.
- **`undo_details=lambda now, back: ...`** adds what undoing means to what the person reads, when an assistant wants to undo something that needed them: `{"played again": ["Night"]}`. They always see the fields. It gets your data as it is and as it would be. Leave secrets out.
- **`undo`**, 30, is how many changes can be undone. With 0, none.
- **`max_text`**, 4096 letters, is for each text that does not say its own `Arg(max=...)`. **`max_reason`**, 200, is what the person sees of the reason that an assistant gives. **`max_message`**, 1 MiB, is for each message.
- **`max_requests`**, 10, is how many questions can wait for the person at once.
- **`revision=False`** takes away the check of what the assistant last read: it can then write over what you or another assistant did meanwhile, and nobody notices. Use it only if that does not matter, or if an argument of yours has to be called `revision`. Not in an app with a panel: it is what stops an old click.

### Data that is only in your window

If nothing should be saved, use `Memory` in place of `Saved`, and call `serve` many times each second from where your window draws:

```python
port = Port("board", "1.0", Memory(Board), folder=data_folder("board") / "port")

def tick():
    root.after(50, tick)
    desk.serve()
```

Your actions stay as they are. An assistant starts another program, which cannot see the memory of your window, so it leaves the call in a small file and the window does it and answers. `port.run()` with the console already serves by itself: [examples/board.py](https://github.com/AAsobu/asobu-ia-port/blob/main/python/examples/board.py).

- **After each change, `data` is another object, with its fields and nothing else.** What should not go through JSON, such as a picture or a draft, goes in an object of your own beside it.
- **A slow action stops your window**, as a slow button would. For long work, start it, return at once, and tell in `status` how it goes.
- **If the window is closed**, the assistant gets `window_closed`, and `status` says `closed`. If it does not serve for 5 seconds, `window_not_answering`: nothing was done. If the action takes more than 45, `still_running` and an id, and `result` gives the answer later. If it is cut in the middle, `window_cut`: what was in memory is gone. Nothing is done twice.
- **Calls and answers go through the disk** for a moment, with what they carry, in the port's folder. They are deleted once read, and when the window closes. After a cut, what was left goes when the next window opens, or after ten minutes the next time an assistant calls. Deleting does not always erase the content from the disk. A secret argument is refused with `secret_not_carried`, unless you set `secrets_in_calls=True`. Requests and undo stay in memory.
- **The history and the activity stay on the disk**: who, which action, when and which fields changed, without their values unless you turned them on. The keys of a `dict` are part of the name of a field, so they are there: do not use something private as a key.
- Change your data with `desk.change`, and look at it with `desk.read()`. One window at a time: a second one gets `window_open`.
- If your data lives in objects of your own, use `State(load, save, in_memory=True)`. For a window that sleeps until something happens, there is `desk.on_call`. The times are `window_answers` and `call_lasts`.
- Keep the folder out of what is shared or synchronised with a cloud: whoever can write there can make calls.

## Things of Python

- **`print` is safe** once `Port(...)` exists. When an assistant started the program, what your app prints, and what the programs it starts print, goes to the error output. So create the port before importing what prints as it loads.
- **`input` finds nothing** then: there is nobody at that keyboard. Ask with `@port.ask`.
- **Keep the start light.** By command line, each call starts your app again. Import what is heavy inside the function that uses it, or connect by MCP, which starts it once.
- **`pythonw` and windows without a console** work: put `pythonw.exe` in the command.
- **PyInstaller**: the command is your `.exe` and the only argument is `mcp`. It also works with `--windowed`. Do not keep data beside `__file__`: with `--onefile` that folder is deleted at the end. `data_folder` is the same one before and after packing. If your app has a panel, add `--collect-data asobu_ia_port` when you pack it: without the files of the page, it does not start, and says so.
- **Accents** go in and out well by MCP. On a command line they depend on the terminal, so the answers write them as `\u00e9`.
- **Another way to keep your data**, such as a database: `Port("tasks", "1.0", State(load, save), folder=data_folder("tasks") / "port")`. `load` gives all your data and `save` keeps all of it, or nothing. If it is a list of objects, say it: `State(load, save, kind=list[Task])`.
- **A new version of your app.** New fields only need a default. If you remove or change one, `Saved(path, Notes, upgrade=convert)` calls `convert` with the JSON of a file that does not fit any more, and it gives back one that does. If only the meaning of a value changes, give the field a new name.
- **A new version of this library.** Close the window and connect the assistants again after updating. An old one and a new one at the same time can lose requests and what can be undone. They never give a yes by mistake.

## What it does not protect from

- **Another program running as the same user.** It can read and change your files, or answer in the person's place. An assistant that can run any command is one of them: the port sets limits to what it does through your app, not to the rest.
- **An assistant lying about its name.**
- **What your own actions do and return.** An action that returns a secret gives it away.
- **Old values on disk.** Undo keeps them, except the ones marked as secret.

## What it does not have yet

These are in the version for Rust:

- **Another place for the port's own lists**, such as your database (`Store`). Here they are files in its folder, or in memory with `Memory`.
- **Carrying the messages of MCP yourself** (`Session`). Here `mcp` always talks through the standard input and output. To carry calls in a way of your own, there is `port.call`.
- **An app that already undoes and checks by itself** (`impl State`, and its `validate`, `revision` and `undo`). Here `State` takes how you read and save, and `check` sees only how the data would be.

Both speak the same way to assistants and pass [the same tests](https://github.com/AAsobu/asobu-ia-port/tree/main/conformance). They do not share a folder: if you write your app again in another language, the port starts a new one.

MCP revision 2026-07-28, and clients from 2024-11-05 to 2025-11-25; only tools, and the page of a panel. Made for Windows, Linux and macOS. The automatic tests pass on the three. Only on Windows was it also tried by hand, with a real console, a tkinter window and a real assistant: Claude Code, over MCP. While it is 0.x, names can change.

## License

MIT. See [LICENSE](https://github.com/AAsobu/asobu-ia-port/blob/main/LICENSE).
