# Apps that keep data only in memory

The assistant starts a second process, and that one cannot see the memory of your window. So it hands each call to the window, which does it under the same rules, and waits for the answer. There is no network: calls and answers are small files in the port's folder. What changes in [the guide](../README.md):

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

[`examples/board.rs`](../examples/board.rs) is a complete app. In a copy of this repository: `cargo run --example board`.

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

The times are `window_answers` and `call_lasts` in `Options`. [The mailbox](other-languages/mailbox.md) describes the files, for other languages.
