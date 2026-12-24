# Asobu IA-Port

Let a person's AI assistant use your app, under rules your app enforces. For Rust. ("IA" is "AI" in Spanish.)

You say what an assistant may do. The port adds a command line and a local MCP server, and takes care of:

- **Permissions**: each action is free to use, needs the person's yes, or is only for the person.
- **Not overwriting** what the person changed meanwhile.
- **Undo**, field by field, without touching anything newer.
- **History** and an **activity list**, for your window to show.

There is no network code and no helper program: the assistant starts your own executable a second time. It works with any assistant that can run a command or speak MCP.

> **Your data can be in a file or only in memory.** The guide uses a file. If yours exists only while your window is open, read [that section](#apps-that-keep-data-only-in-memory) too.

## Your app in 15 minutes

**1. Add it.** There is no published version yet, so put this repository beside your app:

```toml
[dependencies]
asobu-ia-port = { path = "../asobu-ia-port" }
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
- **Use full paths for both.** An assistant may start your app from any folder, and a relative path would give it another, empty state. Take them from the place where your app already keeps its data. The port creates its folder, and the ones above it.

**3. Try it.**

```sh
notes ai
notes ai --name me add text="Buy milk"
notes ai list
```

Every answer to `ai` is one line of JSON: `{"ok":true,"data":...,"revision":...}` or `{"ok":false,"error":{"code":...,"message":...}}`. If your app fails before `run_from_args`, for example because `open` could not read the file, there is only whatever your app prints.

Arguments are `text="Buy milk"` or `--text "Buy milk"`. Windows PowerShell 5 takes away the quotes inside an argument, so text with quotes goes as JSON through the standard input:

```powershell
'{"text": "Read \"Dune\""}' | notes ai add --json -
```

That PowerShell also turns accents into `?` there. Written as `\u00e9`, they arrive. `help` tells assistants all this.

**4. Connect an assistant.** In its MCP settings, the command is your executable and the only argument is `mcp`. Add `--read-only` for a connection that can never change anything. If your app already uses `ai` or `mcp` for something else, see `start_words` in [Settings](#settings).

**5. Give the person their side.** Call `port.desk()` once and keep it while your window is open. If another window of the app is open, it fails with `window_open`. Without a desk, `ask` actions can never run, unless you let the person [answer in the chat](docs/chat.md). Its type is `Desk<App>`, if you pass it around. In code for any state, write `S: State + 'static`.

**Without a window**, that side is already made: `port.desk()?.console().run(&mut app)?`. The person sees the requests in the terminal and types `yes 1`, `no 1`, `never 1` (no to everything that action asks), `allow 2` (takes that back), `undo` or `quit`. Show your state with `.show(...)`, add commands with `.command(...)` and change the texts with `.words(...)`: `cargo run --example todo` is a complete app. Your commands get the whole desk, which can also accept, so what they do with it is up to you. `run` fails with `no_person` outside a terminal, so nobody accepts through a pipe; an assistant that can use a whole terminal could still type there. `run_with`, for tests or a terminal of your own, does not check who is there.

With a window, or to do it your way:

| For | Use |
|---|---|
| Saving what the person does | `desk.change(&mut app, "add", \|app\| { ...; Ok(()) })`. The text is only a label for the history |
| What is waiting | `desk.requests()`: show `r.text()` in full, and `r.reason` as the assistant's own words. `r.asked_by()` has the names of all who asked for exactly the same: one yes is good for one call, by any of them |
| Answering | `desk.accept(&r.id)` or `desk.reject(&r.id)`. Accepting runs nothing: the assistant has to call again. After a no, asking exactly the same gives it `rejected_by_person` until the desk closes, and the person is not asked |
| Undo | `desk.undo(&mut app, None)` undoes the last change, by anyone. It returns the names of the secret fields that it had to leave as they are, almost always none. `desk.undo_list()` gives the ids for `Some(id)` |
| What to draw | `desk.connections()`, `desk.activity()`, `desk.history(50)` |
| When to draw again | `desk.changed_since(&mut mark)`, with `mark` starting as `Mark::default()` |

All of these but `changed_since` return a `Result`, and nothing fails quietly: an id that is gone or having nothing to undo is an `Err`. In a loop, print it (`println!("{e}")`) and go on. A request stays on the list until it is used, runs out or the desk closes; `r.answer` says how it is.

Two rules keep your window and an assistant from overwriting each other:

- **Save only through `desk.change`.** It reads the file again before running your code, so make the changes inside: whatever `app` had and was not saved is lost. Your code gets `&mut App`, runs once, and can fail: then nothing changes. If it changes nothing, there is nothing to undo.
- **Call `app.reload()` before showing the state**, with `use asobu_ia_port::State`. An assistant may have changed it.

Text from an assistant can carry characters that hide or reorder what is around it, or that a console obeys. `r.text()`, `r.reason` and `r.by` are already safe; `r.reason` is empty if it gave none. Pass anything else through `asobu_ia_port::visible(...)` before showing it.

## The four kinds of action

| | What happens |
|---|---|
| `read` | Runs. Your code cannot change the state by accident |
| `change` | Runs, is saved, and can be undone |
| `ask` | Does nothing until the person accepts. Then the assistant calls again and it runs once. The yes is only for that action, those arguments and what was shown |
| `person_only` | Never runs, so it takes no arguments. The assistant is told to tell the person, so say in its description where it is and what to choose |

- `.outside_state()` is for things that do not live in your state, such as opening a program. There is no undo for them, so consider `ask`. They can ask the person only once.
- To ask only sometimes, call `call.need_yes(Request::new("..."))?` inside a `change`, before doing anything.
- Actions run with a lock held. Keep them short: everybody else waits up to 5 seconds and then gets `busy`.
- Undo goes field by field. A list is one field: if somebody changed it later, an older change to it cannot be undone.
- An assistant can undo only what assistants did. If it touches anything that was ever changed with the person's yes, undoing asks them too, after checking your rules.
- Included: `help`, `status`, `requests`, `changes`, `undo` and `wait`. Declare one with the same name to replace it, or give the included one another name with `Options::words` and keep both. The same goes for `follow` on the command line. Apps that keep data only in memory also have `result`, which cannot be replaced.

## Following the app

An assistant does not have to ask again and again to know what is going on or whether the person has answered.

- **`wait`, for everybody.** It answers as soon as something changes, or after `seconds` (20 if it is not sent, 50 at most). The answer carries a `mark`: sent back as `since`, nothing that happened in between is missed. `answered` has what the person said to the requests of this assistant. An MCP connection does nothing else while it waits. It waits in the assistant's process, never in your window. If you use `Port::session` or `Port::call` yourself, it answers at once unless you say `can_wait(true)`.
- **`ai follow`, on the command line.** It writes one line of JSON for each thing that happens, for one hour or `seconds=N`:

| `event` | When |
|---|---|
| `start` | At once, with what `status` answers |
| `change` | The state, the status or a request to the person changed, whoever did it |
| `data` | Only the quiet data changed, at most every 10 seconds |
| `alive` | Nothing to tell for a minute |
| `error` | The state cannot be read now. It keeps trying, and what comes next is a `change`. If the assistant may not follow, or asked for it wrongly, this is the only line |
| `end` | The time is over. Call it again to go on |

Both look at `status` once a second and hold no lock. What moves all the time, such as a clock or a percentage, goes in `Status::live().quiet(json!(...))`: it is told, but it does not count as a change. If that value is a field of your state, say `.unwatched("percent")` too, or `.unwatched("jobs.*.percent")` inside a list: otherwise each tick is a change, and an assistant could never send a `revision` that is still good. Both use your own `status` if it is a `read` without required arguments, and the included one if not. The times are in `Options::follow`, and `Follow::off()` removes both.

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

## Asking the person well

None of this is needed for a simple app.

- **Refuse the impossible first.** `.request(...)` can also return a `Result`: with `Err(Fail::new("no_such_profile", "..."))` the assistant gets that and the person is not asked. In a `change` that asks, check before `call.need_yes(...)`.
- **Double clicks.** A yes counts only when `desk.requests()` has given the same requests for 0.8 seconds, so a second click cannot accept the next one, unread. Before that, `accept` fails with `too_soon` and nothing changes. In a window, enable the button with `desk.can_accept(&r.id)`.
- **In your own window.**
  - Call `requests()` only while you draw it, not while it is hidden: `changed_since`, a few times a second, is enough to know that something is waiting. The port cannot know that another window covers yours.
  - While a request is waiting, draw again a few times a second. If your window sleeps until something happens, the button would never turn on.
  - Show the whole text with the buttons under it, and let the list scroll as one. In a small box that scrolls by itself, somebody can accept without having seen the end.
  - Put names and reasons in quotes, also in the history. The assistant chooses both, and it can call itself `you`.
- **Enough of that.** A no is for one exact request. `desk.block(&r.action, None)` says no to everything that action asks, until the window closes. `desk.blocked()` lists it and `desk.unblock(&b.id)` takes it back: then it can be asked again, and it never becomes a yes.
- **Only about one thing.** With `Request::new("...").topic("night")`, `desk.block(&r.action, r.topic.as_deref())` refuses only that topic. Take it from your own data, after checking the arguments: if it is a text that the assistant can write in several ways, it gets around the no.
- **What undoing means.** The person sees each field, now and after undoing. If a value says little by itself, such as the name of a profile, add what it holds with `.undo_details(|now, then| json!(...))` on `Saved` or `Memory`. It is kept in a file, so leave secrets out.
- `call.reason()` is why the assistant wants it, in its own words. Nobody checked them.

## Settings

You decide how strict to be. All of this is in `Options`:

| Setting | Default |
|---|---|
| `read_only` | No |
| `revision` | Checked when it is sent. `Required` refuses changes without it |
| `undo` | The last 30 changes |
| `max_requests`, `max_reason` | 10 waiting, 200 letters |
| `permission_lasts` | 10 minutes, and only while that window is open |
| `yes_after` | 0.8 seconds. Zero takes away the protection from double clicks: it is for tests |
| `yes_in_chat` | No. For apps [inside the chat](docs/chat.md), and weaker than a window |
| `history` | Who, what, when, which fields and where the yes was given. `Values` adds the values |
| `activity` | The last 20 calls, without arguments or values |
| `max_text`, `max_message` | 4096 letters, 1 MiB |
| `follow` | On: changes at once, quiet data every 10 seconds, for one hour |
| `access` | The same for every assistant. You can set limits by the name it gives |
| `words` | None. `.words([("undo", "revert"), ("needs_person", "ask_user")])` changes what assistants see of the port: the names of included actions and their arguments, keys and codes. Not what your actions return. In Rust, included actions have the new names too, but failures keep their codes |
| `start_words` | `ai` and `mcp`, the first argument that `run_from_args` looks for |
| `.store(yours)`, on the port and not in `Options` | Files in the port's folder. With a [`Store`](src/store.rs) of two functions, `read` and `write`, you keep requests, undo, history and activity where you want: encrypted, in your database. It has to be exact, because permissions depend on it: a `write` that returned `Ok` is what every process reads from then on, and an old copy of `requests` must never come back. If a list that a call needs fails, that call does nothing; a failure in history or activity does not stop a change. The names of the fields that needed a yes stay in the port's folder, not encrypted; [the file](src/store.rs) says how to hide them |

`Saved` has its own, after `open`:

| | |
|---|---|
| `.secret("token")` | A field whose values the port never writes in its own files. Inside others: `accounts.*.password`, where `*` is any key. A wrong name does nothing |
| `.can_change(\|s\| ...)` | Return `Err(Fail::new(...))` to refuse changes by assistants for now, for example while a job runs |
| `.unwatched("percent")` | A field that moves by itself. It does not make another revision |
| `.keep(\|old, new\| new.draft = old.draft.clone())` | Only for fields with `#[serde(skip)]`. Undo and reading the file make your type again from JSON, and without this those fields come out empty |
| `.check(\|s\| ...)` | Return an error to refuse saving a state that makes no sense |
| `.status(\|s\| Status::live().data(json!(...)))` | What `status` answers: `standby()`, `live()` or `unknown("why")` |

For full control, implement `State` for your own type.

## What it does not protect from

- **Another program running as the same user.** It can read your files, or answer in the person's place.
- **An assistant lying about its name.** `access` keeps things tidy; it is not security.
- **What your own actions do and return.** The port hides only what you mark as secret, and only in its own files and in requests. Your state file still holds it, and an action that returns it gives it away. Mark both the argument and the field that stores it.
- **Old values on disk.** Undo keeps them, except the ones marked as secret. With `Memory` it does not.
- **Files your action creates or renames by itself.** They do not go back.
- **Two versions of your app on the same file.** The old one drops the fields it does not know. `#[serde(deny_unknown_fields)]` on your type makes it refuse instead.

## Apps that keep data only in memory

The assistant starts a second process, and that one cannot see the memory of your window. So it hands each call to the window, which does it under the same rules, and waits for the answer. There is no network: calls and answers are small files in the port's folder. What changes in the guide above:

**1. Use `Memory` instead of `Saved`.** It has the same settings and no file. A value that assistants must never see, such as a password, can simply stay out of it.

```rust,no_run
use asobu_ia_port::{Arg, Fail, Memory, Port, change, serde_json::json};

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Board { notes: Vec<String> }

fn main() -> Result<std::process::ExitCode, Fail> {
    let mut app = Memory::new(Board::default());
    let port = Port::new("board", "1.0", "board.ia-port")
        .action(change("add", "Adds a note.").arg(Arg::text("text").required()).run(|app: &mut Memory<Board>, call| {
            app.notes.push(call.text("text")?.to_owned());
            Ok(json!({}))
        }))
        .build()?;
    if let Some(code) = port.run_from_args(&mut app) {
        return Ok(code);
    }
    let desk = port.desk()?;
    // Only for a window that sleeps until something happens: ask it here for a new frame.
    // It runs in another thread, so do not touch your data.
    desk.on_call(|| {})?;
    loop {
        // Once for each frame, where your data lives.
        if let Err(e) = desk.serve(&mut app) {
            eprintln!("{e}");
        }
        // Draw your window here.
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
}
```

**2. Call `desk.serve(&mut app)` often.** It does what the assistants asked for and returns. It never waits for them, but your actions run there: a slow one stops the window as a slow button would. For long work, start it, return at once, and let `status` tell how it goes. If `serve` fails, the folder could not be read or was busy just now: nothing is lost, so show it and go on. If you also use the port inside the window's own process, call `serve` once right after `port.desk()`: until then those calls fail. `desk.console()` does all this for you.

**3. Change your data as always.** Assistants see direct changes the next time they look. Use `desk.change` for what should be in the history and can be undone. It is also safer: undo notices a direct change only if the value is now different, not if the person chose the same one again. If your type has fields with `#[serde(skip)]`, use `.keep(...)`, or undo empties them. There is nothing to `reload`.

`cargo run --example board` is a complete app.

| If the window is | The assistant gets | Was it done? |
|---|---|---|
| Closed | `window_closed`. `help` still works, and `status` says `closed` | No |
| Open, but it does not serve for 5 seconds | `window_not_answering` | No. The call is taken back |
| Busy with that action for more than 45 seconds | `still_running` and an id. `result` gives the answer later, once, during ten minutes | It is being done |
| Cut in the middle | `window_cut` | What was in memory is gone. Something outside the app may have been done |
| Open, but your action panicked | `action_failed` | No: your data goes back. Something outside the app may have been done |
| Open, but another program has the call's file open all the time | `not_known` and an id | Not known. It is very rare |

- **Nothing is done twice**, and the port never repeats a call by itself.
- **One state.** In the window's process, assistants use the one that you give to `serve`. If you give another one, for another document, undo and requests start empty. If you replace it inside `desk.change` or an action, that can be undone, and only the requests start empty. Undoing it does not empty them again, so say in the `details` of each request which document it is about.
- **Two windows.** The first one that calls `port.desk()` gets the calls. The second gets `window_open`, and can go on without assistants or try again later. If each window is another document, give each one its own folder.
- **What goes through the disk.** Calls and answers, for a moment. Secret arguments are refused with `secret_not_carried` unless you set `secrets_in_calls`. Undo and requests stay in memory, and start empty with each window. History and activity are written as always.
- **Where to put the folder.** In one that belongs only to the person. Not in one that is shared or synchronised with a cloud: anyone who can write there can make calls, and locks may not work.

The times are `window_answers` and `call_lasts` in `Options`. [docs/mailbox.md](docs/mailbox.md) describes the files, for other languages.

## MCP

Revision 2026-07-28, and clients from 2024-11-05 to 2025-11-25. Only tools: no resources, prompts, progress or subscriptions. To know when something changes there is the tool `wait`, which works with any client. A program without a console on Windows still works, because the assistant gives it its input and output.

## State of this

First version, not published yet. Meant for Windows, Linux and macOS, but only tested on Windows. Needs Rust 1.89. What a version in another language has to do is in [docs/protocol.md](docs/protocol.md).

## License

MIT. See [LICENSE](LICENSE).
