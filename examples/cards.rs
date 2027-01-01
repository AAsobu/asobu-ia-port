//! A board with cards to move, as a panel in the chat. There is no HTML here: the panel is made of parts. The
//! cards are invented.
//!
//! Build it with `cargo build --example cards`, and put it in the chat's program as `examples/panel/main.rs` says.
//! Then ask for the board. It keeps `cards.json` and `cards.ia-port` in the folder where it is started.

use asobu_ia_port::{Arg, Fail, Panel, Part, Port, Saved, change, read, serde_json::json};
use serde::{Deserialize, Serialize};
use std::process::ExitCode;

#[derive(Clone, Serialize, Deserialize)]
struct Card {
    number: i64,
    title: String,
    owner: String,
    stage: String,
}
#[derive(Clone, Serialize, Deserialize)]
struct Board {
    title: String,
    cards: Vec<Card>,
}
type App = Saved<Board>;

fn invented() -> Board {
    let cards = [
        ("Texts of the web", "Ana", "done"),
        ("Photos", "Leo", "doing"),
        ("Prices", "Ana", "doing"),
        ("Mail to the customers", "Assistant", "todo"),
        ("Video", "Leo", "todo"),
        ("Common questions", "Assistant", "todo"),
    ];
    let card = |((title, owner, stage), number): ((&str, &str, &str), i64)| Card {
        number,
        title: title.into(),
        owner: owner.into(),
        stage: stage.into(),
    };
    Board {
        title: "Launch".into(),
        cards: cards.into_iter().zip(1..).map(card).collect(),
    }
}

fn port() -> Result<Port<App>, Fail> {
    Port::new("cards-example", env!("CARGO_PKG_VERSION"), "cards.ia-port")
        .guide("A board of work. A card keeps its number.")
        .action(read("board", "All the cards. Some programs also show them as a panel.").run(|b: &App, _| {
            let done = b.cards.iter().filter(|c| c.stage == "done").count();
            Ok(json!({"title": b.title, "cards": b.cards, "done": done, "total": b.cards.len()}))
        }))
        .action(
            change("move_card", "Puts a card in another column.")
                .arg(Arg::integer("number").required().min(1))
                .arg(Arg::choice("stage", &["todo", "doing", "done"]).required())
                .destructive(false)
                .run(|b: &mut App, call| {
                    let (number, stage) = (call.integer("number")?, call.text("stage")?.to_owned());
                    let card = b.cards.iter_mut().find(|c| c.number == number);
                    let card = card.ok_or_else(|| Fail::new("no_such_card", format!("There is no card {number}.")))?;
                    card.stage = stage;
                    Ok(json!({}))
                }),
        )
        .action(
            change("add_card", "Adds a card to do.")
                .arg(Arg::text("title").required().min(1).max(120))
                .destructive(false)
                .run(|b: &mut App, call| {
                    let number = b.cards.iter().map(|c| c.number).max().unwrap_or(0) + 1;
                    let title = call.text("title")?.to_owned();
                    b.cards.push(Card { number, title, owner: "Nobody yet".into(), stage: "todo".into() });
                    Ok(json!({"number": number}))
                }),
        )
        .panel(Panel::parts("board", [
            Part::heading("{title}"),
            Part::bar("done").max_from("total").label("{done} of {total} done"),
            Part::board("cards", "stage", [Part::text("{title}"), Part::text("{owner}").dim()])
                .option("todo", "To do")
                .option("doing", "In progress")
                .option("done", "Done")
                .moves("move_card"),
            Part::row([Part::field("add_card", "title").label("New card"), Part::button("undo", "Undo")]),
        ]))
        .build()
}

fn main() -> Result<ExitCode, Fail> {
    let mut app = Saved::open("cards.json", invented())?;
    let port = port()?;
    if let Some(code) = port.run_from_args(&mut app) {
        return Ok(code);
    }
    port.desk()?.console().run(&mut app)?;
    Ok(ExitCode::SUCCESS)
}
