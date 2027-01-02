//! A panel made of parts: what the page gets, and the mistakes that are found before it is shown.

use asobu_ia_port::serde_json::{self, Value, json};
use asobu_ia_port::{
    Action, Arg, Fail, Panel, Part, Port, Request, Saved, ask, change, person_only, read,
};
use std::{fs, path::Path};

type App = Saved<Value>;

fn actions() -> Vec<Action<App>> {
    let number = || Arg::integer("number").required().min(1);
    vec![
        read("show", "")
            .arg(Arg::choice("period", &["week", "month"]))
            .run(|a: &App, _| Ok((**a).clone())),
        read("other", "").run(|_: &App, _| Ok(json!({}))),
        change("mark", "")
            .arg(number())
            .arg(Arg::flag("done").required())
            .run(|_: &mut App, _| Ok(json!({}))),
        change("set", "")
            .arg(number())
            .arg(Arg::integer("volume").min(0).max(10))
            .arg(Arg::number("speed").min(0))
            .arg(Arg::text("name").min(1).max(40))
            .arg(Arg::texts("tags"))
            .arg(Arg::text("token").secret())
            .run(|_: &mut App, _| Ok(json!({}))),
        change("move", "")
            .arg(number())
            .arg(Arg::choice("stage", &["a", "b"]).required())
            .run(|_: &mut App, _| Ok(json!({}))),
        change("log_in", "")
            .arg(Arg::text("token").required().secret())
            .run(|_: &mut App, _| Ok(json!({}))),
        ask("clear", "")
            .request(|_: &App, _| Request::new("Clear"))
            .run(|_: &mut App, _| Ok(json!({}))),
        person_only("pay", ""),
    ]
}
fn port(name: &str, data: Value, p: Panel) -> Result<(Port<App>, App), Fail> {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("parts_{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let app = Saved::open(dir.join("data.json"), data).unwrap();
    let mut b = Port::new("parts", "1", dir.join("port"));
    for a in actions() {
        b = b.action(a);
    }
    Ok((b.panel(p).build()?, app))
}
/// The page, and what the library put in it.
fn page(port: &Port<App>, app: &mut App) -> (String, Value) {
    let m = json!({"jsonrpc": "2.0", "id": 1, "method": "resources/read", "params": {
        "uri": "ui://parts/show.html",
        "_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": {},
            "io.modelcontextprotocol/clientInfo": {"name": "chat", "version": "1"}},
    }});
    let a = port.session(false).handle(app, &m.to_string()).unwrap();
    let a: Value = serde_json::from_str(&a).unwrap();
    let html = a["result"]["contents"][0]["text"].as_str().unwrap();
    let setup = html.split_once("const setup = ").unwrap().1;
    let setup = setup.split_once(";\n").unwrap().0;
    (html.into(), serde_json::from_str(setup).unwrap())
}

#[test]
fn the_page_gets_what_the_actions_say() {
    let p = Panel::parts(
        "show",
        [
            Part::heading("{title} </script>"),
            Part::choice("show", "period").option("month", "A month"),
            Part::list(
                "tasks",
                [
                    Part::check("mark", "done").label("{name}"),
                    Part::slider("set", "volume").value_from("sound.volume"),
                    Part::field("set", "name").value_from("name"),
                    Part::button("mark", "Done").with("done", true),
                ],
            ),
            Part::board("cards", "stage", [Part::text("{name}")]).moves("move"),
            Part::button("undo", "Undo"),
        ],
    )
    .words([("send", "Enviar"), ("chat_answered", "El chat dice:")]);
    let (port, mut app) = port("described", json!({}), p).unwrap();
    let (html, setup) = page(&port, &mut app);
    assert!(!html.contains("{title} </script>"));
    assert_eq!(
        setup["parts"],
        json!([
            {"part": "heading", "text": "{title} </script>"},
            {"part": "choice", "do": "show", "arg": "period", "label": "period", "from": "period", "needs": [],
                "options": [["month", "A month"]]},
            {"part": "list", "of": "tasks", "parts": [
                {"part": "check", "do": "mark", "arg": "done", "label": "{name}", "from": "done", "needs": ["number"]},
                {"part": "slider", "do": "set", "arg": "volume", "label": "volume", "from": "sound.volume",
                    "needs": ["number"], "min": 0.0, "max": 10.0, "step": 1},
                {"part": "field", "do": "set", "arg": "name", "label": "name", "from": "name", "needs": ["number"],
                    "min": 1.0, "max": 40.0},
                {"part": "button", "do": "mark", "label": "Done", "needs": ["number"], "with": {"done": true}},
            ]},
            {"part": "board", "of": "cards", "by": "stage", "do": "move", "arg": "stage", "needs": ["number"],
                "options": [["a", "a"], ["b", "b"]], "parts": [{"part": "text", "text": "{name}"}]},
            {"part": "button", "do": "undo", "label": "Undo", "needs": []},
        ])
    );
    assert_eq!(setup["words"]["send"], "Enviar");
    assert_eq!(setup["words"]["refresh"], "Refresh");
    assert_eq!(setup["words"]["chat_answered"], "El chat dice:");
    // Empty: the message that it already comes with.
    assert_eq!(setup["words"]["no_answer"], "");
    // Only what the parts name.
    let can = setup["can"].as_object().unwrap();
    let mut can: Vec<&str> = can.keys().map(String::as_str).collect();
    can.sort_unstable();
    assert_eq!(can, ["mark", "move", "set", "show", "undo"]);
}

#[test]
fn mistakes_in_the_parts_are_found_at_the_start() {
    let p = |part| Panel::parts("show", [part]);
    for (i, (panel, says)) in [
        (p(Part::button("nothing", "x")), "no such action"),
        (p(Part::button("pay", "x")), "`pay`"),
        (p(Part::button("other", "x")), "has to change something"),
        (p(Part::button("changes", "x")), "has to change something"),
        (p(Part::button("log_in", "x")), "`token` is secret"),
        (p(Part::field("log_in", "token")), "`token` is secret"),
        (
            p(Part::button("clear", "x").with("token", "x")),
            "no argument `token`",
        ),
        (
            p(Part::button("set", "x").with("token", "x")),
            "`token` is secret",
        ),
        (p(Part::button("set", "x").with("volume", 11)), "at most 10"),
        (
            p(Part::button("mark", "x").with("revision", "x")),
            "no argument `revision`",
        ),
        (p(Part::check("mark", "finished")), "no argument `finished`"),
        (
            p(Part::check("mark", "number")),
            "not an argument for a `check`",
        ),
        (p(Part::slider("set", "speed")), "needs a `min` and a `max`"),
        (
            p(Part::field("set", "tags")),
            "not an argument for a `field`",
        ),
        (p(Part::choice("set", "name")), "no options to choose from"),
        (
            p(Part::choice("move", "stage").option("c", "C")),
            "no option \"c\"",
        ),
        (
            p(Part::board("cards", "stage", [])),
            "the names of its columns",
        ),
        (
            p(Part::board("cards", "stage", [])
                .option("c", "C")
                .moves("move")),
            "no option \"c\"",
        ),
        (
            p(Part::board("cards", "column", []).moves("move")),
            "no argument `column`",
        ),
        (p(Part::table("rows")), "needs a column"),
        (p(Part::text("{name")), "braces"),
        (p(Part::text("name}")), "braces"),
        (p(Part::text("{}")), "braces"),
        (p(Part::text("{a {b}}")), "braces"),
        (p(Part::list("", [])), "not a name"),
        (p(Part::text("x").low(1, "x")), "`low` is not for a `text`"),
        (
            p(Part::list("x", []).column("x", Part::text("x"))),
            "`column` is not for a `list`",
        ),
        // Also what is inside something.
        (
            p(Part::row([
                Part::table("x").column("x", Part::check("mark", "x"))
            ])),
            "no argument `x`",
        ),
        (p(Part::text("x")).words([("sned", "x")]), "no word `sned`"),
    ]
    .into_iter()
    .enumerate()
    {
        let e = port(&format!("mistake{i}"), json!({}), panel).err();
        let e = e.unwrap_or_else(|| panic!("{i}: {says}"));
        assert_eq!(e.code, "invalid_setup");
        assert!(e.message.contains(says), "{i}: {}", e.message);
        assert!(e.message.contains("panel of `show`"), "{}", e.message);
    }
}

#[test]
fn the_data_can_be_checked() {
    let panel = || {
        Panel::parts(
            "show",
            [
                Part::text("{owner.name}"),
                Part::bar("done").max_from("total"),
                Part::chart("days", "day", "sold"),
                Part::table("tasks")
                    .column("Done", Part::check("mark", "done"))
                    .column("Name", Part::text("{name}")),
                Part::field("set", "name").with("number", 1),
            ],
        )
    };
    let good = json!({"owner": {"name": "Ana"}, "done": 1, "total": 2, "days": [{"day": 1, "sold": 3.5}],
        "tasks": [{"number": 1, "done": true, "name": "a"}]});
    let with = |k: &str, v: Value| {
        let mut d = good.clone();
        d[k] = v;
        d
    };
    let mut without = good.clone();
    without.as_object_mut().unwrap().remove("days");
    for (i, (data, says)) in [
        (good.clone(), ""),
        // Empty is not a mistake.
        (with("owner", json!({"name": null})), ""),
        (with("done", json!(null)), ""),
        (with("tasks", json!([])), ""),
        (with("tasks", json!(null)), ""),
        (without, "no `days`"),
        (with("owner", json!(null)), "no `owner.name`"),
        (
            with("owner", json!({"name": ["Ana"]})),
            "`owner.name` is not something to write",
        ),
        (with("done", json!("1")), "`done` is not a number"),
        (with("days", json!({})), "`days` is not a list"),
        (with("days", json!([{"day": 1}])), "no `sold`"),
        (
            with("tasks", json!([{"done": true, "name": "a"}])),
            "no `number`",
        ),
        (
            with("tasks", json!([{"number": 1, "done": 1, "name": "a"}])),
            "`done` is not true or false",
        ),
        (with("tasks", json!(["a"])), "no `"),
    ]
    .into_iter()
    .enumerate()
    {
        let (port, app) = port(&format!("data{i}"), data, panel()).unwrap();
        match port.check_panels(&app) {
            Ok(()) => assert_eq!(says, "", "{i}"),
            Err(e) => {
                assert_eq!(e.code, "invalid_setup");
                assert!(
                    !says.is_empty() && e.message.contains(says),
                    "{i}: {}",
                    e.message
                );
            }
        }
        assert!(port.desk().unwrap().activity().unwrap().is_empty());
    }
}
