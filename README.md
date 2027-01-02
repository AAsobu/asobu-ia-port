# Asobu IA-Port

Let a person's AI assistant use your app, under rules your app enforces. ("IA" is "AI" in Spanish.)

![A drawing: an assistant adds a note to an app by itself. To remove all the notes, it has to wait until the person accepts in the app.](https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/demo.gif)

| Language | Guide | Get it |
|---|---|---|
| Rust | This page. Short ones: [Español](docs/es.md) · [简体中文](docs/zh.md) | [crates.io](https://crates.io/crates/asobu-ia-port) · [API](https://docs.rs/asobu-ia-port) |
| Python, younger | [`python/README.md`](python/README.md). Short ones: [Español](docs/python-es.md) · [简体中文](docs/python-zh.md) | [PyPI](https://pypi.org/project/asobu-ia-port/) |

You say what an assistant may do. The port adds a command line and a local MCP server, and takes care of:

- **Permissions**: each action is free to use, needs the person's yes, or is only for the person.
- **Not overwriting** what the person changed meanwhile.
- **Undo**, field by field, without touching anything newer.
- **History** and an **activity list**, for your window to show.

![A drawing: in a video editor, an assistant makes a trailer in many steps from one request. The person changes the title meanwhile, so the next step is refused until the assistant reads the project again, and the new title stays. To export the video, it waits until the person accepts.](https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/demo-editor.gif)

There is no network code and no helper program: the assistant starts your own executable a second time. It works with any assistant that can run a command or speak MCP. This page is all that a simple app needs. The pages in `docs/` are for programmers who want more. If your data exists only while your window is open, read [this](docs/memory.md) too. If your app already saves, checks and undoes by itself, [this](docs/own-rules.md) says what to turn off.

## Your app in 15 minutes

**1. Add it.** On Windows, Rust also needs the C++ build tools of Microsoft: without them, building can stop with `link: extra operand`. For a new app, run `cargo new notes` in a terminal and go into its folder with `cd notes`. Then, in the folder of the app:

```sh
cargo add asobu-ia-port
cargo add serde --features derive
```

**2. Hand over your state and declare your actions.** Your type needs serde and `Clone`. `Saved` reads it, saves it safely, goes back when something fails, and makes undo and revisions work. `.guide(...)` is what an assistant should know: one sentence is enough for a simple app, and [this](docs/app-guide.md) helps with the rest. This is all of `notes/src/main.rs`, instead of what it has:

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

**4. Connect an assistant.** In its MCP settings, the command is the full path of your executable and the only argument is `mcp`. Cargo leaves it in `target/debug/notes`, with `.exe` on Windows, where you have to close what is using it before building again. The GitHub Copilot desktop app does not load the `.mcp.json` of a folder until you trust that folder. Add `--read-only` for a connection that can never change anything. If your app already uses `ai` or `mcp` for something else, see `start_words` in [the settings](docs/settings.md).

**5. Give the person their side.** Call `port.desk()` once and keep it while your window is open. It has to be open when the assistant asks and when it calls again: a program that opens it, answers and ends is no use, because the requests and the yes end with it, and the assistant gets `window_closed`. Without it, `ask` actions can never run, unless you let the person [answer in the chat](docs/chat.md). That is weaker: it does not protect from the program that shows the chat.

- **Without a window**, the console of Notes is enough. [`examples/todo.rs`](examples/todo.rs) also shows its state and has its own commands: in a copy of this repository, `cargo run --example todo`.
- **With a window:** show `desk.requests()`, asking for it only as you draw it, with a button for `desk.accept(&r.id)` and another for `desk.reject(&r.id)`. Accepting runs nothing: the assistant has to call again. Show the whole `r.text()` with the buttons under it, and `r.reason` and the names in quotes, because the assistant chooses them. A yes counts only after 0.8 seconds on the screen, so that a second click cannot accept something unread. [The person's side](docs/window.md) has the rest.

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

What the person will see can be made exact with [`.request(...)`](docs/actions.md#asking). Leave secrets out of its text and details: they are shown and kept in a file. Mark secret arguments with `.secret()`. For what does not live in your state, such as opening a program, add `.outside_state()`: there is no undo for it, so consider `ask`. The port adds `help`, `status`, `requests`, `changes`, `undo` and `wait`.

## Writing actions

| Argument | In your code |
|---|---|
| `Arg::text("a")`, `Arg::choice("a", &["x", "y"])` | `call.text("a")?` gives `&str` |
| `Arg::integer("a")`, `Arg::number("a")` | `call.integer("a")?` gives `i64`, and `call.number("a")?` gives `f64` |
| `Arg::flag("a")`, `Arg::texts("a")` | `call.flag("a")` and `call.texts("a")`: false and empty if they were not sent |

- Add `.required()`, `.secret()`, `.help("...")`, `.min(1)` and `.max(200)`. Limits are included, and count letters or items where it is not a number. They take whole numbers of up to 32 bits, or `f64`.
- For an optional argument, `call.get("a")` gives `None` when it is missing. `text`, `integer` and `number` fail with `missing_argument`.
- To refuse, return `Err(Fail::new("no_such_note", "There is no note 7."))`. The assistant sees both; choose any code. Nothing is saved.

## What it does not protect from

- **Another program running as the same user.** It can read your files, or answer in the person's place.
- **An assistant lying about its name.** `access` keeps things tidy; it is not security.
- **What your own actions do and return.** The port hides only what you mark as secret, and only in its own files and in requests. Your state file still holds it, and an action that returns it gives it away. Mark both the argument and the field that stores it.
- **Old values on disk.** Undo keeps them, except the ones marked as secret. With `Memory` it does not.
- **Files your action creates or renames by itself.** They do not go back.
- **Two versions of your app on the same file.** The old one drops the fields it does not know. `#[serde(deny_unknown_fields)]` on your type makes it refuse instead.

## What people ask

- **Does it see my account or my API key?** No. The assistant's program opens the app on your computer, and the port asks for neither. What the app answers does reach the company of that assistant.
- **Does it cost tokens?** The port, no. The assistant spends them reading the actions and their answers, so keep both short.
- **What stops an assistant that goes too far?** It has only the actions you declare, each of [its kind](#the-four-kinds-of-action). Read also [what the port does not protect from](#what-it-does-not-protect-from).

## If you need more

| | |
|---|---|
| [The person's side](docs/window.md) | Your window or a terminal: requests, double clicks, saying no for good |
| [The guide of your app](docs/app-guide.md) · [More about actions](docs/actions.md) | What to tell assistants, with a template. Asking only sometimes and saying exactly what for, undo, following the app |
| [Settings](docs/settings.md) | How strict to be, secrets, limits for each assistant, other words, where things are kept |
| [Data only in memory](docs/memory.md) | Apps without a file. An example: [`examples/board.rs`](examples/board.rs) |
| [A yes in the chat](docs/chat.md) | Apps that are used inside the assistant's program. An experimental [page of your app](docs/panel.md) in there |
| [How the code is arranged](docs/code.md) · [Another language](docs/other-languages/README.md) | Changing this library, or writing the port in a language that is not here |

## State of this

Version 1.0: until a 2.0, names and codes keep their meaning. Later versions can add more, and change the wording of messages. The panel is experimental. Needs Rust 1.89. MCP revision 2026-07-28, and clients from 2024-11-05 to 2025-11-25; only tools, and the page of a panel: no other resources, prompts, progress or subscriptions. A program without a console on Windows still works. Made for Windows, Linux and macOS. The automatic tests pass on the three. Only on Windows was it also tried by hand, with a real console, a graphical window and [three assistants](docs/assistants.md).

## License and support

MIT. See [LICENSE](LICENSE). It is free and will stay free. If it is useful to you, you can [buy me a coffee](https://ko-fi.com/aasobu).
