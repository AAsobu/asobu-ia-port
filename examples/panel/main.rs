//! A task list that some chats show as a small panel, with boxes to tick. The panel is only what is in
//! `.panel(...)`, without HTML. For bigger ones, see the examples `sales` and `cards`, and `editor`, with a page of
//! its own.
//!
//! Build it with `cargo build --example panel`. In the MCP settings of the chat's program, the command is the
//! full path of `target/debug/examples/panel`, with `.exe` on Windows, and the only argument is `mcp`. In the
//! chat, have it add some tasks, and then show the list.
//!
//! A chat that does not show panels gives the list as text, and its actions work the same. Anything else after
//! the name works as in the example `todo`.
//!
//! It keeps `panel-tasks.json` and `panel.ia-port` in the folder where it is started, and a chat may start
//! it in another one than you expect: then the list is empty. In an app of yours, use full paths.
//!
//! The panel can only read and mark. `clear_done` is not offered to it, and is asked in the chat or in the
//! console, as without a panel. `docs/panel.md` says what to know before making one.

use asobu_ia_port::{
    Arg, Fail, Options, Panel, Part, Port, Request, Saved, ask, change, read, serde_json::json,
};
use serde::{Deserialize, Serialize};
use std::process::ExitCode;

#[derive(Clone, Default, Serialize, Deserialize)]
struct Task {
    /// Its own, so a click that comes late is never for another task.
    number: i64,
    title: String,
    done: bool,
}
#[derive(Clone, Default, Serialize, Deserialize)]
struct Todo {
    tasks: Vec<Task>,
    /// The last number given. It is not given again when its task is removed.
    last: i64,
}
type App = Saved<Todo>;

fn port() -> Result<Port<App>, Fail> {
    Port::new("panel-example", env!("CARGO_PKG_VERSION"), "panel.ia-port")
        .options(Options::new().yes_in_chat(true))
        .guide("A list of tasks. A task keeps its number.")
        .action(
            read(
                "list",
                "All the tasks. Some programs also show them as a panel.",
            )
            .run(|app: &App, _| Ok(json!({ "tasks": app.tasks }))),
        )
        .action(
            change("add", "Adds a task at the end.")
                .arg(Arg::text("title").required().min(1).max(200))
                .destructive(false)
                .run(|app: &mut App, call| {
                    let title = call.text("title")?.to_owned();
                    app.last += 1;
                    let number = app.last;
                    app.tasks.push(Task {
                        number,
                        title,
                        done: false,
                    });
                    Ok(json!({ "number": number }))
                }),
        )
        .action(
            change("mark", "Marks a task as done, or not done.")
                .arg(Arg::integer("number").required().min(1))
                .arg(Arg::flag("done").required())
                .destructive(false)
                .run(|app: &mut App, call| {
                    let n = call.integer("number")?;
                    let task = app.tasks.iter_mut().find(|t| t.number == n);
                    let task = task.ok_or_else(|| {
                        Fail::new("no_such_task", format!("There is no task {n}."))
                    })?;
                    task.done = call.flag("done");
                    Ok(json!({}))
                }),
        )
        .action(
            ask("clear_done", "Removes the finished tasks.")
                .request(|app: &App, _| {
                    let titles: Vec<&str> = app
                        .tasks
                        .iter()
                        .filter(|t| t.done)
                        .map(|t| t.title.as_str())
                        .collect();
                    Request::new(format!("Remove {} finished tasks", titles.len()))
                        .details(json!(titles))
                })
                .run(|app: &mut App, _| {
                    let before = app.tasks.len();
                    app.tasks.retain(|t| !t.done);
                    Ok(json!({"removed": before - app.tasks.len()}))
                }),
        )
        .panel(Panel::parts(
            "list",
            [
                Part::heading("Tasks"),
                Part::list("tasks", [Part::check("mark", "done").label("{title}")]),
            ],
        ))
        .build()
}

fn main() -> Result<ExitCode, Fail> {
    let mut app = Saved::open("panel-tasks.json", Todo::default())?;
    let port = port()?;
    if let Some(code) = port.run_from_args(&mut app) {
        return Ok(code);
    }
    port.desk()?.console().run(&mut app)?;
    Ok(ExitCode::SUCCESS)
}
