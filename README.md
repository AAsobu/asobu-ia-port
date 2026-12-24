# Asobu IA-Port

Let a person's AI assistant use your app, under rules your app enforces. For Rust. ("IA" is "AI" in Spanish.)

You say what an assistant may do. The port adds a command line and a local MCP server, and takes care of:

- **Permissions**: each action is free to use, needs the person's yes, or is only for the person.
- **Not overwriting** what the person changed meanwhile.
- **Undo**, field by field, without touching anything newer.
- **History** and an **activity list**, for your window to show.

There is no network code and no helper program: the assistant starts your own executable a second time. It works with any assistant that can run a command or speak MCP.

> **Today it is for apps that keep their state on disk.** If yours keeps it only in memory, read [that section](#apps-that-keep-data-only-in-memory) first.

## Your app in 15 minutes

**1. Add it.** There is no published version yet, so point to the folder:

```toml
[dependencies]
asobu-ia-port = { path = "../ia_port" }
serde = { version = "1", features = ["derive"] }
```

**2. Hand over your state and declare your actions.** Your type needs serde and `Clone`. `Saved` reads it, saves it safely, goes back when something fails, and makes undo and revisions work.

```rust,no_run
use asobu_ia_port::{Arg, Fail, Port, Saved, ask, change, person_only, read, serde_json::json};
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize)]
struct Notes {
    notes: Vec<String>,
}
type App = Saved<Notes>;

fn port() -> Result<Port<App>, Fail> {
    Port::new("notes", env!("CARGO_PKG_VERSION"), "notes.ia-port")
        .guide("Short notes, in order.")
        .action(read("list", "All the notes.").run(|app: &App, _| Ok(json!({ "notes": app.notes }))))
        .action(change("add", "Adds a note.").arg(Arg::text("text").required().max(500)).run(|app: &mut App, call| {
            app.notes.push(call.text("text")?.to_owned());
            Ok(json!({}))
        }))
        .action(ask("clear", "Removes every note.").run(|app: &mut App, _| {
            app.notes.clear();
            Ok(json!({}))
        }))
        .action(person_only("print", "Prints the notes. In the File menu."))
        .build()
}

fn main() -> Result<std::process::ExitCode, Fail> {
    let mut app = Saved::open("notes.json", Notes::default())?;
    let port = port()?;
    // Started by an assistant: `notes ai ...` or `notes mcp`.
    if let Some(code) = port.run_from_args(&mut app) {
        return Ok(code);
    }
    // Started by the person: your window goes here.
    let desk = port.desk()?;
    desk.change(&mut app, "add", |app| {
        app.notes.push("Written by the person".into());
        Ok(())
    })?;
    Ok(std::process::ExitCode::SUCCESS)
}
```

- **Your file.** `notes.json` is created at the first change. If it exists but cannot be understood, `open` fails and the file is left alone. It is written as indented JSON.
- **The port's folder.** `notes.ia-port` is a folder with the port's own files. Deleting it while the app is closed loses undo and history, not your data.
- **Use full paths for both.** An assistant may start your app from any folder, and a relative path would give it another, empty state. Take them from the place where your app already keeps its data.

**3. Try it.**

```sh
notes ai
notes ai --name me add text="Buy milk"
notes ai list
```

Every answer to `ai` is one line of JSON: `{"ok":true,"data":...,"revision":...}` or `{"ok":false,"error":{"code":...,"message":...}}`. If your app fails before `run_from_args`, for example because `open` could not read the file, there is only whatever your app prints.

**4. Connect an assistant.** In its MCP settings, the command is your executable and the only argument is `mcp`. Add `--read-only` for a connection that can never change anything.

**5. Give the person their side.** Call `port.desk()` once and keep it while your window is open, or for the whole loop of a console app. Without a desk, `ask` actions can never run. Its type is `Desk<App>`, if you pass it around.

| For | Use |
|---|---|
| Saving what the person does | `desk.change(&mut app, "add", \|app\| { ...; Ok(()) })`. The text is only a label for the history |
| What is waiting | `desk.requests()`: show `r.text()` in full, and `r.reason` as the assistant's own words |
| Answering | `desk.accept(&r.id)` or `desk.reject(&r.id)`. Accepting runs nothing: the assistant has to call again |
| Undo | `desk.undo(&mut app, None)` undoes the last change, by anyone. `desk.undo_list()` gives the ids for `Some(id)` |
| What to draw | `desk.connections()`, `desk.activity()`, `desk.history(50)` |
| When to draw again | `desk.changed_since(&mut mark)`, with `mark` starting as `Mark::default()` |

All of these but `changed_since` return a `Result`, and nothing fails quietly: an id that is gone or having nothing to undo is an `Err`. In a loop, print it (`println!("{e}")`) and go on. A request stays on the list until it is used, runs out or the desk closes; `r.answer` says how it is.

Two rules keep your window and an assistant from overwriting each other:

- **Save only through `desk.change`.** It reads the file again before running your code, so make the changes inside: whatever `app` had and was not saved is lost.
- **Call `app.reload()` before showing the state**, with `use asobu_ia_port::State`. An assistant may have changed it.

Text from an assistant can carry characters that hide or reorder what is around it, or that a console obeys. `r.text()`, `r.reason` and `r.by` are already safe. Pass anything else through `asobu_ia_port::visible(...)` before showing it.

`cargo run --example todo` is a complete app.

## The four kinds of action

| | What happens |
|---|---|
| `read` | Runs. Your code cannot change the state by accident |
| `change` | Runs, is saved, and can be undone |
| `ask` | Does nothing until the person accepts. Then the assistant calls again and it runs once. The yes is only for that action, those arguments and what was shown |
| `person_only` | Never runs. The assistant is told to tell the person |

- `.outside_state()` is for things that do not live in your state, such as opening a program. There is no undo for them, so consider `ask`. They can ask the person only once.
- To ask only sometimes, call `call.need_yes(Request::new("..."))?` inside a `change`, before doing anything.
- Actions run with a lock held. Keep them short: everybody else waits up to 5 seconds and then gets `busy`.
- An assistant can undo only what assistants did. If it touches anything that was ever changed with the person's yes, undoing asks them too.
- Included: `help`, `status`, `requests`, `changes`, `undo` and `wait`. Declare one with the same name to replace it.

## Following the app

An assistant does not have to ask again and again to know what is going on or whether the person has answered.

- **`wait`, for everybody.** It answers as soon as something changes, or after `seconds` (20 if it is not sent, 50 at most). The answer carries a `mark`: sent back as `since`, nothing that happened in between is missed. An MCP connection does nothing else while it waits.
- **`ai follow`, on the command line.** It writes one line of JSON for each thing that happens, for one hour or `seconds=N`:

| `event` | When |
|---|---|
| `start` | At once, with what `status` answers |
| `change` | The state, the status or a request to the person changed, whoever did it |
| `data` | Only the quiet data changed, at most every 10 seconds |
| `alive` | Nothing to tell for a minute |
| `error` | The state cannot be read now. It keeps trying |
| `end` | The time is over. Call it again to go on |

Both look at `status` once a second and hold no lock. What moves all the time, such as a clock or a percentage, goes in `Status::live().quiet(json!(...))`: it is told, but it does not count as a change. The times are in `Options::follow`, and `Follow::off()` removes both.

## Writing actions

| Argument | In your code |
|---|---|
| `Arg::text("a")`, `Arg::choice("a", &["x", "y"])` | `call.text("a")?` gives `&str` |
| `Arg::integer("a")` | `call.integer("a")?` gives `i64` |
| `Arg::number("a")` | `call.number("a")?` gives `f64` |
| `Arg::flag("a")` | `call.flag("a")`, false if it was not sent |
| `Arg::texts("a")` | `call.texts("a")`, empty if it was not sent |

- Add `.required()`, `.secret()`, `.help("...")`, `.min(1)` and `.max(200)`. Limits are included, and count letters or items where it is not a number. They take whole numbers of up to 32 bits, or `f64`.
- For an optional argument, `call.get("a")` gives `None` when it is missing, and the others fail with `missing_argument`.
- To refuse, return `Err(Fail::new("no_such_note", "There is no note 7."))`. The assistant sees both; choose any code. Nothing is saved.
- To say exactly what an `ask` will do, put `.request(|app: &App, call| Request::new("Remove 3 notes").details(json!(app.notes)))` before `.run(...)`. `r.text()` shows both. If either changes before the assistant calls again, the person is asked again.

## Settings

You decide how strict to be. All of this is in `Options`:

| Setting | Default |
|---|---|
| `read_only` | No |
| `revision` | Checked when it is sent. `Required` refuses changes without it |
| `undo` | The last 30 changes |
| `max_requests`, `max_reason` | 10 waiting, 200 letters |
| `permission_lasts` | 10 minutes, and only while that window is open |
| `history` | Who, what, when and which fields. `Values` adds the values |
| `activity` | The last 20 calls, without arguments or values |
| `max_text`, `max_message` | 4096 letters, 1 MiB |
| `follow` | On: changes at once, quiet data every 10 seconds, for one hour |
| `access` | The same for every assistant. You can set limits by the name it gives |

`Saved` has its own, after `open`:

| | |
|---|---|
| `.secret("token")` | A field whose values the port never writes in its own files. Inside others: `accounts.*.password`, where `*` is any key. A wrong name does nothing |
| `.can_change(\|s\| ...)` | Return `Err(Fail::new(...))` to refuse changes by assistants for now, for example while a job runs |
| `.check(\|s\| ...)` | Return an error to refuse saving a state that makes no sense |
| `.status(\|s\| Status::live().data(json!(...)))` | What `status` answers: `standby()`, `live()` or `unknown("why")` |

For full control, implement `State` for your own type.

## What it does not protect from

- **Another program running as the same user.** It can read your files, or answer in the person's place.
- **An assistant lying about its name.** `access` keeps things tidy; it is not security.
- **What your own actions do and return.** The port hides only what you mark as secret, and only in its own files and in requests. Your state file still holds it, and an action that returns it gives it away. Mark both the argument and the field that stores it.
- **Old values on disk.** Undo keeps them, except the ones marked as secret.
- **Files your action creates or renames by itself.** They do not go back.
- **Two versions of your app on the same file.** The old one drops the fields it does not know. `#[serde(deny_unknown_fields)]` on your type makes it refuse instead.

## Apps that keep data only in memory

The assistant starts a second process, and that one cannot see the memory of your window. A local bridge between both, without network, is planned.

What you write now will still be good: actions do not know where a call came from. `Port::session` already takes MCP messages one at a time and gives back the answers, so if you have your own way to carry them into the window's process, you can use it today.

## MCP

Revision 2026-07-28, and clients from 2024-11-05 to 2025-11-25. Only tools: no resources, prompts, progress or subscriptions. To know when something changes there is the tool `wait`, which works with any client. A program without a console on Windows still works, because the assistant gives it its input and output.

## State of this

First version, not published yet. Meant for Windows, Linux and macOS, but only tested on Windows. Needs Rust 1.89.

## License

MIT. See [LICENSE](LICENSE).
