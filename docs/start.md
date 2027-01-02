# Your app in 15 minutes

[Español](start-es.md) · [简体中文](start-zh.md)

For Rust. All that a simple app needs is here. [The main page](../README.md) says what the library does.

**1. Add it.** On Windows, Rust also needs the C++ build tools of Microsoft: without them, building can stop with `link: extra operand`. For a new app, run `cargo new notes` in a terminal and go into its folder with `cd notes`. Then, in the folder of the app:

```sh
cargo add asobu-ia-port
cargo add serde --features derive
```

**2. Hand over your state and declare your actions.** Your type needs serde and `Clone`. `Saved` reads it, saves it safely, goes back when something fails, and makes undo and revisions work. `.guide(...)` is what an assistant should know: one sentence is enough for a simple app, and [this](app-guide.md) helps with the rest. This is all of `notes/src/main.rs`, instead of what it has:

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
    // Started by the person: your window goes here. Without one, this is enough.
    port.desk()?.console().run(&mut app)?;
    Ok(std::process::ExitCode::SUCCESS)
}
```

- **Your file.** `notes.json` is created at the first change, as indented JSON. If it exists but cannot be understood, `open` fails and the file is left alone.
- **The port's folder.** `notes.ia-port` has the port's own files. The port creates it, and the folders above it.
- **Use full paths for both.** An assistant may start your app from any folder, and a relative path would give it another, empty state. On Windows, write them with an `r` in front: `r"C:\Users\you\Documents\notes.json"`. **There, do not keep data in `AppData`**: some assistants' programs get another one from Windows, so the person and the assistant would see different data, and requests would never reach the person.

**3. Try it**, from the `notes` folder:

```sh
cargo run -- ai
cargo run -- ai --name me add text="Buy milk"
cargo run -- ai list
```

To see a permission, run `cargo run` in another terminal: that is the person's side. Call `cargo run -- ai clear`, answer `yes` there, and call it again.

`--text "Buy milk"` also works. Apart from what cargo says, every answer is one line of JSON: `{"ok":true,"data":...,"revision":...}` or `{"ok":false,"error":{"code":...,"message":...}}`. If your app fails before `run_from_args`, there is only whatever your app prints. `help` tells assistants all this, and what follows. Windows PowerShell 5 takes away the quotes inside an argument, so text with quotes goes through the standard input, with accents written as `\u00e9`:

```powershell
'{"text": "Read \"Dune\""}' | cargo run -- ai add --json -
```

**4. Connect an assistant.** In its MCP settings, the command is the full path of your executable and the only argument is `mcp`. Cargo leaves it in `target/debug/notes`, with `.exe` on Windows, where you have to close what is using it before building again. The GitHub Copilot desktop app does not load the `.mcp.json` of a folder until you trust that folder. Add `--read-only` for a connection that can never change anything. If your app already uses `ai` or `mcp` for something else, see `start_words` in [the settings](settings.md).

**5. Give the person their side.** Call `port.desk()` once and keep it while your window is open. It has to be open when the assistant asks and when it calls again: a program that opens it, answers and ends is no use, because the requests and the yes end with it, and the assistant gets `window_closed`. Without it, `ask` actions can never run, unless you let the person [answer in the chat](chat.md). That is weaker: it does not protect from the program that shows the chat.

- **Without a window**, the console of Notes is enough. [`examples/todo.rs`](../examples/todo.rs) also shows its state and has its own commands: in a copy of this repository, `cargo run --example todo`.
- **With a window:** show `desk.requests()`, asking for it only as you draw it, with a button for `desk.accept(&r.id)` and another for `desk.reject(&r.id)`. Accepting runs nothing: the assistant has to call again. Show the whole `r.text()` with the buttons under it, and `r.reason` and the names in quotes, because the assistant chooses them. A yes counts only after 0.8 seconds on the screen, so that a second click cannot accept something unread. [The person's side](window.md) has the rest.

Two rules keep your window and an assistant from overwriting each other:

- **Save only through `desk.change(&mut app, "add", |app| { ...; Ok(()) })`**, and make the changes inside: whatever `app` had and was not saved is lost.
- **Call `desk.reload(&mut app)?` before showing the state.** An assistant may have changed it.

## The four kinds of action

| | What happens |
|---|---|
| `read` | Runs. Your code cannot change the state by accident |
| `change` | Runs, is saved, and can be undone |
| `ask` | Does nothing until the person accepts. Then the assistant calls again and it runs once. The yes is only for that action, those arguments and what was shown |
| `person_only` | Never runs, so it takes no arguments. The assistant is told to tell the person, so say in its description where it is and what to choose |

What the person will see can be made exact with [`.request(...)`](actions.md#asking). Leave secrets out of its text and details: they are shown and kept in a file. Mark secret arguments with `.secret()`. For what does not live in your state, such as opening a program, add `.outside_state()`: there is no undo for it, so consider `ask`. The port adds `help`, `status`, `requests`, `changes`, `undo` and `wait`.

## Writing actions

| Argument | In your code |
|---|---|
| `Arg::text("a")`, `Arg::choice("a", &["x", "y"])` | `call.text("a")?` gives `&str` |
| `Arg::integer("a")`, `Arg::number("a")` | `call.integer("a")?` gives `i64`, and `call.number("a")?` gives `f64` |
| `Arg::flag("a")`, `Arg::texts("a")` | `call.flag("a")` and `call.texts("a")`: false and empty if they were not sent |

- Add `.required()`, `.secret()`, `.help("...")`, `.min(1)` and `.max(200)`. Limits are included, and count letters or items where it is not a number. They take whole numbers of up to 32 bits, or `f64`.
- For an optional argument, `call.get("a")` gives `None` when it is missing. `text`, `integer` and `number` fail with `missing_argument`.
- To refuse, return `Err(Fail::new("no_such_note", "There is no note 7."))`. The assistant sees both; choose any code. Nothing is saved.

Before you give your app to anybody, read [what the port does not protect from](../README.md#what-it-does-not-protect-from).
