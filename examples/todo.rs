//! A task list. Run it with nothing after it for the person's side, `ai ...` for an assistant on the
//! command line, or `mcp` for one that speaks MCP. It keeps `tasks.json` and `todo.ia-port` in the
//! folder where you start it.
//!
//! The person's side is a console here to keep the example short, so an assistant that can use a whole
//! terminal could type into it. In an app with a window, put it there.

use asobu_ia_port::{
    Arg, Fail, Port, Request, Saved, ask, change, person_only, read, serde_json::json,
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
    /// Stands for something that must not leak.
    #[serde(default)]
    sync_token: String,
}
type App = Saved<Todo>;

fn port() -> Result<Port<App>, Fail> {
    let place = |app: &App, n: i64| {
        usize::try_from(n - 1)
            .ok()
            .filter(|i| *i < app.tasks.len())
            .ok_or_else(|| Fail::new("no_such_task", format!("There is no task {n}.")))
    };
    Port::new("todo-example", env!("CARGO_PKG_VERSION"), "todo.ia-port")
        .guide("A list of tasks, numbered from 1. Read `list` before using a number: it changes when tasks are removed.")
        .action(read("list", "All the tasks.").run(|app: &App, _| {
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
                .run(move |app: &mut App, call| {
                    let i = place(app, call.integer("number")?)?;
                    app.tasks[i].done = call.flag("done");
                    Ok(json!({}))
                }),
        )
        .action(change("set_token", "Sets the token for syncing.").arg(Arg::text("token").required().secret()).run(|app: &mut App, call| {
            app.sync_token = call.text("token")?.to_owned();
            Ok(json!({}))
        }))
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
        .action(person_only("erase_everything", "Empties the list. In the app: `erase`."))
        .build()
}

fn main() -> Result<ExitCode, Fail> {
    let mut app = Saved::open("tasks.json", Todo::default())?.secret("sync_token");
    let port = port()?;
    if let Some(code) = port.run_from_args(&mut app) {
        return Ok(code);
    }
    let desk = port.desk()?;
    desk.console()
        .show(|app: &App| {
            let line = |(i, t): (usize, &Task)| {
                format!(
                    "{:>3} [{}] {}",
                    i + 1,
                    if t.done { "x" } else { " " },
                    t.title
                )
            };
            app.tasks.iter().enumerate().map(line).collect()
        })
        .command("add", "TITLE", |desk, app, title| {
            desk.change(app, "add", |app| {
                app.tasks.push(Task {
                    title: title.to_owned(),
                    done: false,
                });
                Ok(())
            })
        })
        .command("erase", "", |desk, app, _| {
            desk.change(app, "erase", |app| {
                app.tasks.clear();
                Ok(())
            })
        })
        .run(&mut app)?;
    Ok(ExitCode::SUCCESS)
}
