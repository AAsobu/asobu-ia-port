//! EXPERIMENTAL: a task list that some chats show as a small panel, with boxes to tick. It may change or
//! go away in any version, and is not a feature of the library: it shows what an app can add by itself.
//!
//! - `main.rs`, this file, is an ordinary app. For the panel it has only `mod panel`, one `if` and
//!   a sentence in what `list` says of itself.
//! - `panel.rs` is what the panel adds to the messages, and `panel.html` is the page.
//!
//! Build it with `cargo build --example panel`. In the MCP settings of the chat's program, the command is the
//! full path of `target/debug/examples/panel`, with `.exe` on Windows, and the only argument is `mcp`. In the
//! chat, have it add some tasks, and then show the list.
//!
//! The panel was seen working in the Claude desktop app, in December 2026. A chat that does not show panels
//! gives the list as text, and its actions work the same. `mcp --read-only` has no panel. Anything else
//! after the name works as in the example `todo`.
//!
//! It keeps `panel-tasks.json` and `panel.ia-port` in the folder where it is started, and a chat may start
//! it in another one than you expect: then the list is empty. In an app of yours, use full paths.
//!
//! What to know before copying it:
//! - The panel can only read and mark. A click is never a yes: `clear_done` is not offered to it, and is
//!   asked in the chat or in the console, as without a panel.
//! - It is the chat's program that keeps the panel to that. The app cannot tell a click from a call by the
//!   assistant, and the history gives both the same name. So never trust something for coming from a panel.
//! - The chat's program may not pass a click on, and then the app hears nothing of it. It happened with some
//!   clicks in the Claude desktop app, with its permissions in automatic mode. Why is not known. The page
//!   says that the app did not answer, and what the chat's program says, if it says something.
//! - With the panel, `wait` answers at once, because a click could not be answered while it waits. An
//!   assistant that follows the list has to ask again and again, which costs it more.
//! - What the chat hands to the page can be old: it may load the page again and give it the first answer. So
//!   the page always reads the list itself.
//! - A panel that is already open does not change by itself when the assistant does something. The person can
//!   press "Refresh", or have it read every 10 seconds, which is off at first. If the list is no longer the
//!   one it shows, a click marks nothing, says so, and shows the new list.
//! - Reading every so often is the page's own work, with `EVERY` in `panel.html`. It only calls `list`, not
//!   while something else is being done nor where nobody looks, and it turns itself off if a reading fails.
//!   Just after the tasks change place, a click marks nothing: it was meant for the one that was there.

mod panel;

use asobu_ia_port::{
    Arg, Fail, Options, Port, Request, Saved, ask, change, read, serde_json::json,
};
use serde::{Deserialize, Serialize};
use std::process::ExitCode;

#[derive(Clone, Default, Serialize, Deserialize)]
struct Task {
    title: String,
    done: bool,
}
#[derive(Clone, Default, Serialize, Deserialize)]
struct Todo {
    tasks: Vec<Task>,
}
type App = Saved<Todo>;

fn port() -> Result<Port<App>, Fail> {
    Port::new("panel-example", env!("CARGO_PKG_VERSION"), "panel.ia-port")
        .options(Options::new().yes_in_chat(true))
        .guide("A list of tasks, numbered from 1. Read `list` before using a number: it changes when tasks are removed.")
        .action(read("list", "All the tasks. Some programs also show them as a panel.").run(|app: &App, _| {
            let tasks: Vec<_> = app.tasks.iter().enumerate().map(|(i, t)| json!({"number": i + 1, "title": t.title, "done": t.done})).collect();
            Ok(json!({ "tasks": tasks }))
        }))
        .action(change("add", "Adds a task at the end.").arg(Arg::text("title").required().min(1).max(200)).destructive(false).run(|app: &mut App, call| {
            let title = call.text("title")?.to_owned();
            app.tasks.push(Task { title, done: false });
            Ok(json!({"number": app.tasks.len()}))
        }))
        .action(
            change("mark", "Marks a task as done, or not done.")
                .arg(Arg::integer("number").required().min(1))
                .arg(Arg::flag("done").required())
                .destructive(false)
                .run(|app: &mut App, call| {
                    let n = call.integer("number")?;
                    let task = usize::try_from(n - 1).ok().and_then(|i| app.tasks.get_mut(i));
                    let task = task.ok_or_else(|| Fail::new("no_such_task", format!("There is no task {n}.")))?;
                    task.done = call.flag("done");
                    Ok(json!({}))
                }),
        )
        .action(
            ask("clear_done", "Removes the finished tasks.")
                .request(|app: &App, _| {
                    let titles: Vec<&str> = app.tasks.iter().filter(|t| t.done).map(|t| t.title.as_str()).collect();
                    Request::new(format!("Remove {} finished tasks", titles.len())).details(json!(titles))
                })
                .run(|app: &mut App, _| {
                    let before = app.tasks.len();
                    app.tasks.retain(|t| !t.done);
                    Ok(json!({"removed": before - app.tasks.len()}))
                }),
        )
        .build()
}

fn main() -> Result<ExitCode, Fail> {
    let mut app = Saved::open("panel-tasks.json", Todo::default())?;
    let port = port()?;
    // Only this is for the panel. Without it, `run_from_args` answers `mcp`, and there is no panel.
    if std::env::args_os().skip(1).eq(["mcp"]) {
        return Ok(match panel::serve(&port, &mut app) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        });
    }
    if let Some(code) = port.run_from_args(&mut app) {
        return Ok(code);
    }
    port.desk()?.console().run(&mut app)?;
    Ok(ExitCode::SUCCESS)
}
