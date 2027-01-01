//! A video editor that some chats show as a panel: clips to cut and move, and an export that needs the person's
//! yes. Everything is invented, and there is no video. It shows what a page of your own can do; the page is
//! `editor.html`.
//!
//! Build it with `cargo build --example editor` and add it to the chat's program as in the example `panel`. In the
//! chat, ask to see the timeline. To export, run it once more in a terminal, in the same folder and with
//! nothing after its name: the console is where the person says yes.
//!
//! It keeps `editor.json` and `editor.ia-port` in the folder where it is started.

use asobu_ia_port::{
    Arg, Fail, Options, Panel, Port, Request, Saved, ask, change, read, serde_json::json,
};
use serde::{Deserialize, Serialize};
use std::process::ExitCode;

#[derive(Clone, Serialize, Deserialize)]
struct Clip {
    id: i64,
    name: String,
    seconds: i64,
    volume: i64,
}
#[derive(Clone, Serialize, Deserialize)]
struct Video {
    title: String,
    clips: Vec<Clip>,
    exports: u32,
}
impl Default for Video {
    fn default() -> Self {
        let clip = |(id, name, seconds, volume): (i64, &str, i64, i64)| Clip {
            id,
            name: name.into(),
            seconds,
            volume,
        };
        let clips = [
            (1, "Sunrise", 14, 60),
            (2, "The road", 26, 40),
            (3, "The beach", 38, 80),
            (4, "Goodbye", 10, 55),
        ];
        Self {
            title: "A trip to the coast".into(),
            clips: clips.map(clip).into(),
            exports: 0,
        }
    }
}
type App = Saved<Video>;

fn place(app: &App, id: i64) -> Result<usize, Fail> {
    let at = app.clips.iter().position(|c| c.id == id);
    at.ok_or_else(|| Fail::new("no_such_clip", format!("There is no clip {id}.")))
}

fn port() -> Result<Port<App>, Fail> {
    let clip = || Arg::integer("clip").required().help("Its `id`.");
    Port::new(
        "editor-example",
        env!("CARGO_PKG_VERSION"),
        "editor.ia-port",
    )
    .options(Options::new().yes_in_chat(true))
    .guide("A video made of clips, in order. Nothing is a real video.")
    .action(
        read(
            "timeline",
            "The clips of the video, in order. Some programs also show them as a panel.",
        )
        .run(|app: &App, _| {
            Ok(json!({"title": app.title, "clips": app.clips, "exports": app.exports}))
        }),
    )
    .action(
        change("set_clip", "Changes how long a clip is, or how loud.")
            .arg(clip())
            .arg(Arg::integer("seconds").min(4).max(60))
            .arg(Arg::integer("volume").min(0).max(100))
            .destructive(false)
            .run(|app: &mut App, call| {
                let at = place(app, call.integer("clip")?)?;
                if call.get("seconds").is_some() {
                    app.clips[at].seconds = call.integer("seconds")?;
                }
                if call.get("volume").is_some() {
                    app.clips[at].volume = call.integer("volume")?;
                }
                Ok(json!(app.clips[at]))
            }),
    )
    .action(
        change("move_clip", "Moves a clip to another place.")
            .arg(clip())
            .arg(
                Arg::integer("to")
                    .required()
                    .min(1)
                    .help("1 is the first place."),
            )
            .destructive(false)
            .run(|app: &mut App, call| {
                let at = place(app, call.integer("clip")?)?;
                let to = usize::try_from(call.integer("to")?).unwrap_or(usize::MAX);
                if to > app.clips.len() {
                    return Err(Fail::new("no_such_place", "There are not so many places."));
                }
                let clip = app.clips.remove(at);
                app.clips.insert(to - 1, clip);
                Ok(json!({"place": to}))
            }),
    )
    .action(
        ask("export", "Makes the final video.")
            .request(|app: &App, _| {
                let clips: Vec<&str> = app.clips.iter().map(|c| c.name.as_str()).collect();
                let seconds: i64 = app.clips.iter().map(|c| c.seconds).sum();
                Request::new(format!("Export the video, {seconds} seconds")).details(json!(clips))
            })
            .run(|app: &mut App, _| {
                app.exports += 1;
                Ok(json!({"exports": app.exports}))
            }),
    )
    .panel(
        Panel::new("timeline", include_str!("editor.html"))
            .can("set_clip")
            .can("move_clip")
            .can("export")
            .can("undo"),
    )
    .build()
}

fn main() -> Result<ExitCode, Fail> {
    let mut app = Saved::open("editor.json", Video::default())?;
    let port = port()?;
    if let Some(code) = port.run_from_args(&mut app) {
        return Ok(code);
    }
    port.desk()?.console().run(&mut app)?;
    Ok(ExitCode::SUCCESS)
}
