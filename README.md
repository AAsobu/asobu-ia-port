<h1><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/banner-dark.png"><img src="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/banner-light.png" alt="Asobu IA-Port. AI assistants use your app. Your app sets the rules. A drawing of a plug and a socket with four holes: read and change are open, ask has a cover, and person only is closed."></picture></h1>

A library that lets a person's AI assistant use your app, under rules your app enforces. ("IA" is "AI" in Spanish.) Free, MIT, for Windows, Linux and macOS.

**Rust:** [crates.io](https://crates.io/crates/asobu-ia-port), [guide](docs/start.md), [API](https://docs.rs/asobu-ia-port), [Español](docs/es.md), [简体中文](docs/zh.md)<br>
**Python:** [PyPI](https://pypi.org/project/asobu-ia-port/), [guide](python/README.md), [Español](docs/python-es.md), [简体中文](docs/python-zh.md)

## It asks before what matters

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/demo-dark.webp"><img src="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/demo-light.webp" alt="A drawing: an assistant adds a note to an app by itself. To remove all the notes, it has to wait until the person accepts in the app."></picture>

You say what an assistant may do, and each action is of one of four kinds:

| | What happens |
|---|---|
| `read` | Runs. Your code cannot change the state by accident |
| `change` | Runs, is saved, and can be undone |
| `ask` | Does nothing until the person accepts. Then the assistant calls again and it runs once, and only that |
| `person_only` | Never runs. The assistant is told to tell the person |

## Both can work at the same time

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/demo-editor-dark.webp"><img src="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/demo-editor-light.webp" alt="A drawing: in a video editor, an assistant makes a trailer in many steps from one request. The person changes the title meanwhile, so the next step is refused until the assistant reads the project again, and the new title stays. To export the video, it waits until the person accepts."></picture>

If the person changed something meanwhile, the assistant has to look again before it goes on. This is checked when the assistant says which version it saw, as `help` asks it to; [a setting](docs/settings.md) can make it required.

## Your app, inside the chat

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/panels-dark.webp"><img src="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/panels-light.webp" alt="Three real panels in a chat. In the sales of a shop, the person chooses 30 days and the chart changes. In a board, they move a card to Done, and the assistant adds another one. In a video editor, they drag a clip to another place and turn up the volume."></picture>

Say what the panel has, such as a list, a table, a chart or a board, and the library makes the page. It is experimental, and not every chat shows panels: there, the assistant gets the same data as text. [How to make one](docs/panel.md).

## What it takes care of

<p>
<a href="docs/window.md"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/card-ask-dark.png"><img width="270" src="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/card-ask-light.png" alt="The person's yes. It waits until they accept, and then it runs once."></picture></a>
<a href="docs/actions.md"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/card-undo-dark.png"><img width="270" src="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/card-undo-light.png" alt="Undo, field by field. Only what it changed goes back. Anything newer stays."></picture></a>
<a href="docs/settings.md"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/card-keep-dark.png"><img width="270" src="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/card-keep-light.png" alt="No overwriting. If something changed meanwhile, it has to look again first."></picture></a>
<a href="docs/panel.md"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/card-panel-dark.png"><img width="270" src="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/card-panel-light.png" alt="Panels in the chat. A small page of your app. Experimental."></picture></a>
<a href="docs/window.md"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/card-history-dark.png"><img width="270" src="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/card-history-light.png" alt="History and activity. Who did what, and when, ready for your window."></picture></a>
<a href="docs/app-guide.md"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/card-guide-dark.png"><img width="270" src="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/card-guide-light.png" alt="A guide of your app. What an assistant should know to use it well."></picture></a>
</p>

Also [a yes in the chat](docs/chat.md), [limits for each assistant](docs/settings.md), and [apps with data only in memory](docs/memory.md).

## How it works

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/how-dark.png"><img src="https://raw.githubusercontent.com/AAsobu/asobu-ia-port/main/docs/img/how-light.png" alt="A drawing: the assistant starts your app a second time, and the port in it checks every call before it gets to your data. Your window, open at the same time, is where the person says yes. Nothing to host and no account."></picture>

The library adds a command line and a local MCP server to your app. There is no network code and no helper program: the assistant starts your own executable. It works with any assistant that can run a command or speak MCP. If your app already saves, checks and undoes by itself, [this](docs/own-rules.md) says what to turn off.

## Start

```sh
cargo add asobu-ia-port
cargo add serde --features derive
```

For Python, run `python -m pip install asobu-ia-port` and follow [its guide](python/README.md). This is a whole app in Rust, with one action of each kind:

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

Try it in a terminal:

```sh
cargo run -- ai add text="Buy milk"
cargo run -- ai list
```

Before you connect an assistant, write full paths for `notes.json` and `notes.ia-port`, and on Windows not in `AppData`: otherwise it may see other data than the person. Its MCP settings need the full path of your program and one argument, `mcp`. **[Your app in 15 minutes](docs/start.md)** goes step by step: the files, the window where the person says yes, and how to write actions.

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
- **What stops an assistant that goes too far?** It has only the actions you declare, each of [its kind](#it-asks-before-what-matters). Read also [what the port does not protect from](#what-it-does-not-protect-from).

## More

- **Making your app:** [the person's side](docs/window.md), [more about actions](docs/actions.md), [settings](docs/settings.md), [the guide of your app](docs/app-guide.md).
- **Assistants:** [which ones were tried, and how each one behaves](docs/assistants.md).
- **This library:** [how the code is arranged](docs/code.md), [writing the port in another language](docs/other-languages/README.md).

## State of this

For Rust, from version 1.0 until a 2.0, names and codes keep their meaning. The one for Python is younger: while it is 0.x, names can change, and [some things are missing](python/README.md#what-it-does-not-have-yet). Later versions can add more, and change the wording of messages. The panel is experimental. Needs Rust 1.89, or Python 3.11. MCP revision 2026-07-28, and clients from 2024-11-05 to 2025-11-25; only tools, and the page of a panel: no other resources, prompts, progress or subscriptions. A program without a console on Windows still works. Made for Windows, Linux and macOS. The automatic tests pass on the three. Only on Windows was it also tried by hand, with a real console, a graphical window and [three assistants](docs/assistants.md); the one for Python, with one of them.

## License and support

MIT. See [LICENSE](LICENSE). It is free and will stay free. If it is useful to you, you can [buy me a coffee](https://ko-fi.com/aasobu).
