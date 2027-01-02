# Settings

You decide how strict to be. All of this is in `Options`:

| Setting | Default |
|---|---|
| `read_only` | No |
| `revision` | Checked when it is sent; an empty one (`null`) is refused. `Required` refuses changes without it. With `Off`, an action of yours can have an argument called `revision` |
| `undo` | The last 30 changes |
| `max_requests`, `max_reason` | 10 waiting, 200 letters |
| `permission_lasts` | 10 minutes, and only while that window is open |
| `yes_after` | 0.8 seconds. Zero takes away the protection from double clicks: it is for tests |
| `yes_in_chat` | No. For apps [inside the chat](chat.md), and weaker than a window |
| `history` | Who, what, when, which fields and where the yes was given. `Values` adds the values |
| `activity` | The last 20 calls, without arguments or values |
| `max_text`, `max_message` | 4096 letters, 1 MiB |
| `follow` | On: changes at once, quiet data every 10 seconds, for one hour |
| `access` | The same for every assistant. You can set limits by the name it gives and how it calls: `.access(\|who\| if who.via() == "mcp" { Access::ReadOnly } else { Access::All })`. A click on a [panel](panel.md) comes as `panel`, and can do only what both `panel` and `mcp` can. It only takes away, and it is not security: the name is not checked, and an assistant with a terminal can call in another way. `help` and the list of tools of MCP also show the actions that it does not let use: they are refused when called |
| `words` | None. `.words([("undo", "revert"), ("needs_person", "ask_user")])` changes what assistants see of the port: the names of included actions and their arguments, keys and codes. Not what your actions return. In your own Rust code, call an included action by its new name, `port.call(&mut app, &who, "revert", args)`, but compare a failure with the old code: `e.code == "needs_person"`. Only what goes out to an assistant says `ask_user` |
| `start_words` | `ai` and `mcp`, the first argument that `run_from_args` looks for, and what `help` and some messages tell assistants |
| `.store(yours)`, on the port and not in `Options` | Files in the port's folder. With a [`Store`](../src/store.rs) of two functions, `read` and `write`, you keep requests, undo, history and activity where you want: encrypted, in your database. Accept any name: a later version can keep more lists. It has to be exact, because permissions depend on it: a `write` that returned `Ok` is what every process reads from then on, and an old copy of `requests` must never come back. If a list that a call needs fails, that call does nothing; a failure in history or activity does not stop a change. The names of the fields that needed a yes stay in the port's folder, not encrypted; [the file](../src/store.rs) says how to hide them |

`Saved` has its own, after `open`:

| | |
|---|---|
| `.secret("token")` | A field whose values the port never writes in its own files. With `Memory`, what an action returns does go through a file until the assistant collects it, so do not return it. Inside others: `accounts.*.password`, where `*` is any key. A wrong name does nothing |
| `.can_change(\|s\| ...)` | Return `Err(Fail::new(...))` to refuse changes by assistants for now, for example while a job runs |
| `.unwatched("percent")` | A field that moves by itself. It does not make another revision |
| `.keep(\|old, new\| new.draft = old.draft.clone())` | Only for fields with `#[serde(skip)]`. Undo and reading the file make your type again from JSON, and without this those fields come out empty |
| `.check(\|s\| ...)` | Return an error to refuse saving a state that makes no sense. The assistant reads its message, so leave secrets out. If it depends on how the state was before, implement `State` and its `validate` |
| `.status(\|s\| Status::live().data(json!(...)))` | What `status` answers: `standby()`, `live()` or `unknown("why")` |

For full control, implement `State` for your own type. If your app already saves, checks and undoes by itself, see [your app already has its rules](own-rules.md).

## The port's folder

It has a version, in `key`. If another version of the port wrote it, building the port fails with `other_version`: nothing in it counts as a permission, and nothing is changed. A program that was already open stops at its next change.

A file that is damaged never gives a permission either, and the app goes on: requests are asked again, what was in `undo.json` cannot be undone, and without a good `permitted.json` every undo asks the person. The damaged one is kept beside the new one, as `undo.json.damaged`. With a store of yours, keeping a copy is up to it.

Deleting the folder while the app is closed loses undo and history, not your data.
