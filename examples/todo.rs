//! A task list. Run it with nothing after it for the person's side, `ai ...` for an assistant on the
//! command line, or `mcp` for one that speaks MCP. It keeps `tasks.json` and `todo.ia-port` in the
//! folder where you start it.
//!
//! The person's side is a console here to keep the example short, so an assistant with a console
//! could type into it. In your app, put it in the window.

use asobu_ia_port::{
    Arg, Desk, Fail, Mark, Port, Request, Saved, State, ask, change, person_only, read,
    serde_json::json, visible,
};
use serde::{Deserialize, Serialize};
use std::{
    io::{Write, stdin, stdout},
    process::ExitCode,
};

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
                    if titles.is_empty() {
                        // The person is not asked for nothing.
                        return Err(Fail::new("nothing_done", "No task is finished."));
                    }
                    Ok(Request::new(format!("Remove {} finished tasks", titles.len())).details(json!(titles)))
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

fn main() -> ExitCode {
    let started = Saved::open("tasks.json", Todo::default())
        .and_then(|app| Ok((app.secret("sync_token"), port()?)));
    let (mut app, port) = match started {
        Ok(x) => x,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    if let Some(code) = port.run_from_args(&mut app) {
        return code;
    }
    match port.desk().and_then(|desk| person(&desk, &mut app)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn person(desk: &Desk<App>, app: &mut App) -> Result<(), Fail> {
    println!(
        "add TITLE | undo | yes ID | no ID | never ID | again ID | erase | quit. Enter alone: look again."
    );
    let mut seen = Mark::default();
    loop {
        if desk.changed_since(&mut seen) {
            app.reload()?;
        }
        for (i, t) in app.tasks.iter().enumerate() {
            println!(
                "{:>3} [{}] {}",
                i + 1,
                if t.done { "x" } else { " " },
                visible(&t.title)
            );
        }
        for c in desk.connections()? {
            println!("Connected: {}", c.name.as_deref().unwrap_or("(no name)"));
        }
        for r in desk.requests()? {
            println!("{:?} {} (it says: \"{}\")", r.answer, r.id, r.reason);
            println!("    {}", r.text().replace('\n', "\n    "));
        }
        for b in desk.blocked()? {
            println!("Never asked: {} {}", b.id, b.action);
        }
        print!("> ");
        stdout().flush()?;
        let mut line = String::new();
        if stdin().read_line(&mut line)? == 0 {
            return Ok(());
        }
        let (word, rest) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
        let done = match word {
            "" => Ok(()),
            "quit" => return Ok(()),
            "add" => desk.change(app, "add", |app| {
                app.tasks.push(Task {
                    title: rest.to_owned(),
                    done: false,
                });
                Ok(())
            }),
            "erase" => desk.change(app, "erase", |app| {
                app.tasks.clear();
                Ok(())
            }),
            "undo" => desk.undo(app, None).map(|_| ()),
            "yes" => desk.accept(rest),
            "no" => desk.reject(rest),
            // No to this and to everything else that the same action asks.
            "never" => desk
                .requests()
                .and_then(|l| match l.iter().find(|r| r.id == rest) {
                    Some(r) => desk.block(&r.action, None),
                    None => Err(Fail::new("stale_request", "That request is not there.")),
                }),
            "again" => desk.unblock(rest),
            _ => Err(Fail::new("unknown", "I do not know that word.")),
        };
        if let Err(e) = done {
            println!("{e}");
        }
    }
}
