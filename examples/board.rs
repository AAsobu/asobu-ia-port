//! A board of notes that exists only while this program is open: nothing is saved. Run it with nothing
//! after it for the person's side, `ai ...` for an assistant on the command line, or `mcp` for one
//! that speaks MCP. It keeps only the port's folder, `board.ia-port`, where you start it.
//!
//! In a window, call `desk.serve` once for each frame, and have `desk.on_call` ask for a new frame.

use asobu_ia_port::{
    Arg, Desk, Fail, Memory, Port, Request, Status, ask, change, read, serde_json::json, visible,
};
use serde::{Deserialize, Serialize};
use std::{io::stdin, process::ExitCode, sync::mpsc, thread};

#[derive(Clone, Default, Serialize, Deserialize)]
struct Board {
    notes: Vec<String>,
}
type App = Memory<Board>;

fn port() -> Result<Port<App>, Fail> {
    Port::new("board-example", env!("CARGO_PKG_VERSION"), "board.ia-port")
        .guide("Notes that last while the window is open.")
        .action(read("list", "All the notes.").run(|app: &App, _| Ok(json!({"notes": app.notes}))))
        .action(
            change("add", "Adds a note.")
                .arg(Arg::text("text").required().min(1).max(200))
                .destructive(false)
                .run(|app: &mut App, call| {
                    app.notes.push(call.text("text")?.to_owned());
                    Ok(json!({"number": app.notes.len()}))
                }),
        )
        .action(
            ask("clear", "Removes every note.")
                .request(|app: &App, _| {
                    if app.notes.is_empty() {
                        return Err(Fail::new("no_notes", "There are no notes."));
                    }
                    Ok(Request::new(format!("Remove {} notes", app.notes.len()))
                        .details(json!(app.notes)))
                })
                .run(|app: &mut App, _| {
                    app.notes.clear();
                    Ok(json!({}))
                }),
        )
        .build()
}

/// What wakes this program up.
enum Event {
    Call,
    Line(String),
    End,
}

fn main() -> ExitCode {
    let mut app = Memory::new(Board::default())
        .status(|b| Status::live().data(json!({"notes": b.notes.len()})));
    let done = port().and_then(|port| {
        if let Some(code) = port.run_from_args(&mut app) {
            return Ok(code);
        }
        person(&port.desk()?, &mut app).map(|()| ExitCode::SUCCESS)
    });
    done.unwrap_or_else(|e| {
        eprintln!("{e}");
        ExitCode::FAILURE
    })
}

fn person(desk: &Desk<App>, app: &mut App) -> Result<(), Fail> {
    println!("add TEXT | list | requests | yes ID | no ID | undo | quit");
    let (send, events) = mpsc::channel();
    let calls = send.clone();
    desk.on_call(move || {
        let _ = calls.send(Event::Call);
    })?;
    thread::spawn(move || {
        for line in stdin().lines() {
            let _ = send.send(line.map_or(Event::End, Event::Line));
        }
        let _ = send.send(Event::End);
    });
    for event in events {
        let line = match event {
            Event::Call => {
                if let Err(e) = desk.serve(app) {
                    // Closing here would lose the notes. The next time it may work.
                    eprintln!("{e}");
                }
                continue;
            }
            Event::Line(l) => l,
            Event::End => break,
        };
        let (word, rest) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
        let done = match word {
            "quit" => break,
            "add" => desk.change(app, "add", |app| {
                app.notes.push(rest.to_owned());
                Ok(())
            }),
            "list" => {
                for n in &app.notes {
                    println!("- {}", visible(n));
                }
                Ok(())
            }
            "requests" => desk.requests().map(|l| {
                for r in l {
                    println!("{:?} {} {}", r.answer, r.id, r.text().replace('\n', " "));
                }
            }),
            "yes" => desk.accept(rest),
            "no" => desk.reject(rest),
            "undo" => desk.undo(app, None).map(|_| ()),
            _ => Err(Fail::new("unknown", "I do not know that word.")),
        };
        match done {
            Ok(()) => println!("ok"),
            Err(e) => println!("{e}"),
        }
    }
    Ok(())
}
