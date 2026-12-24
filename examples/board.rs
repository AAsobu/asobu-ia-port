//! A board of notes that exists only while this program is open: nothing is saved. Run it with nothing
//! after it for the person's side, `ai ...` for an assistant on the command line, or `mcp` for one
//! that speaks MCP. It keeps only the port's folder, `board.ia-port`, where you start it.
//!
//! The console does what the assistants ask while the person types. In a window, call `desk.serve` once
//! for each frame, and have `desk.on_call` ask for a new frame.

use asobu_ia_port::{
    Arg, Fail, Memory, Port, Request, Status, ask, change, read, serde_json::json,
};
use serde::{Deserialize, Serialize};
use std::process::ExitCode;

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

fn main() -> Result<ExitCode, Fail> {
    let mut app = Memory::new(Board::default())
        .status(|b| Status::live().data(json!({"notes": b.notes.len()})));
    let port = port()?;
    if let Some(code) = port.run_from_args(&mut app) {
        return Ok(code);
    }
    let desk = port.desk()?;
    desk.console()
        .show(|app: &App| app.notes.iter().map(|n| format!("- {n}")).collect())
        .command("add", "TEXT", |desk, app, text| {
            desk.change(app, "add", |app| {
                app.notes.push(text.to_owned());
                Ok(())
            })
        })
        .run(&mut app)?;
    Ok(ExitCode::SUCCESS)
}
