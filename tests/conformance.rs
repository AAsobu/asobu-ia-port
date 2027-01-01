//! The cases in `conformance/`, against this version. They say what to do; here is only how.

use asobu_ia_port::serde_json::{self, Map, Value, json};
use asobu_ia_port::{
    Answer, Arg, Call, Desk, Fail, Options, Panel, Part, Port, Request, RevisionCheck, Saved,
    Session, State, Status, ask, change, person_only, read,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
    thread::sleep,
    time::Duration,
};

const HAS: [&str; 8] = [
    "command_line",
    "mcp",
    "undo",
    "requests",
    "wait",
    "never",
    "chat",
    "old_mcp",
];

#[derive(Clone, Default, Serialize, Deserialize)]
struct Notes {
    notes: Vec<String>,
    token: String,
}
type App = Saved<Notes>;

/// Takes the keys that are known. What is left is a mistake.
struct Keys(Map<String, Value>);
impl Keys {
    fn new(v: &Value) -> Self {
        Self(
            v.as_object()
                .unwrap_or_else(|| panic!("not an object: {v}"))
                .clone(),
        )
    }
    fn take(&mut self, k: &str) -> Option<Value> {
        self.0.remove(k)
    }
    fn text(&mut self, k: &str) -> Option<String> {
        self.take(k).map(|v| {
            v.as_str()
                .unwrap_or_else(|| panic!("`{k}` is not a text"))
                .into()
        })
    }
    fn flag(&mut self, k: &str) -> bool {
        self.take(k)
            .is_some_and(|v| v.as_bool().unwrap_or_else(|| panic!("`{k}` is not a flag")))
    }
    fn number(&mut self, k: &str) -> Option<f64> {
        self.take(k).map(|v| {
            v.as_f64()
                .unwrap_or_else(|| panic!("`{k}` is not a number"))
        })
    }
    fn list(&mut self, k: &str) -> Vec<Value> {
        self.take(k).map_or(Vec::new(), |v| {
            v.as_array()
                .unwrap_or_else(|| panic!("`{k}` is not a list"))
                .clone()
        })
    }
    fn end(self) {
        assert!(self.0.is_empty(), "unknown: {:?}", self.0.keys());
    }
}

type Kept = HashMap<String, Value>;
/// Puts what was kept in its place.
fn fill(v: &Value, kept: &Kept) -> Value {
    match v {
        Value::String(s) => {
            let mut s = s.clone();
            for (k, x) in kept {
                let mark = format!("${{{k}}}");
                if s == mark {
                    return x.clone();
                }
                s = s.replace(&mark, x.as_str().unwrap_or(&x.to_string()));
            }
            assert!(!s.contains("${"), "nothing was kept for {s}");
            s.into()
        }
        Value::Array(l) => l.iter().map(|x| fill(x, kept)).collect(),
        Value::Object(m) => {
            Value::Object(m.iter().map(|(k, x)| (k.clone(), fill(x, kept))).collect())
        }
        v => v.clone(),
    }
}

/// Whether what came is what was expected. `Err` says where not.
fn matches(want: &Value, got: Option<&Value>, kept: &mut Kept) -> Result<(), String> {
    let no = |why: &str| Err(format!("{why}: expected {want}, got {got:?}"));
    if let Some((k, x)) = want
        .as_object()
        .and_then(|m| m.iter().find(|(k, _)| k.starts_with('$')))
    {
        assert_eq!(want.as_object().unwrap().len(), 1, "alone: {want}");
        if k == "$absent" {
            assert_eq!(*x, json!(true));
            return if got.is_none() {
                Ok(())
            } else {
                no("it is there")
            };
        }
        let Some(v) = got else {
            return no("it is not there");
        };
        let good = match (k.as_str(), x) {
            ("$any", Value::String(kind)) => match kind.as_str() {
                "text" => v.is_string(),
                "number" => v.is_number(),
                "bool" => v.is_boolean(),
                "list" => v.is_array(),
                "object" => v.is_object(),
                _ => panic!("unknown type: {want}"),
            },
            ("$save", Value::String(name)) => {
                let good = v.is_number() || v.as_str().is_some_and(|s| !s.is_empty());
                kept.insert(name.clone(), v.clone());
                good
            }
            ("$not", x) => matches(x, got, kept).is_err(),
            ("$has", Value::Array(l)) => {
                assert!(!l.is_empty());
                v.as_str()
                    .is_some_and(|s| l.iter().all(|x| s.contains(x.as_str().unwrap())))
            }
            ("$includes", Value::Array(l)) => {
                assert!(!l.is_empty());
                let Some(have) = v.as_array() else {
                    return no("not a list");
                };
                l.iter()
                    .all(|x| have.iter().any(|h| matches(x, Some(h), kept).is_ok()))
            }
            _ => panic!("unknown: {want}"),
        };
        return if good { Ok(()) } else { no("no match") };
    }
    match (want, got) {
        (Value::Object(m), Some(Value::Object(g))) => m
            .iter()
            .try_for_each(|(k, x)| matches(x, g.get(k), kept).map_err(|e| format!("{k}: {e}"))),
        (Value::Array(l), Some(Value::Array(g))) if l.len() == g.len() => l
            .iter()
            .zip(g)
            .try_for_each(|(x, v)| matches(x, Some(v), kept)),
        (Value::String(s), _) if s.contains("${") => {
            let x = fill(want, kept);
            if got == Some(&x) {
                Ok(())
            } else {
                no("another value")
            }
        }
        (Value::Object(_) | Value::Array(_), _) => no("another shape"),
        _ if got == Some(want) => Ok(()),
        _ => no("another value"),
    }
}

struct Rig {
    dir: PathBuf,
    /// What the case says about the app.
    setup: Value,
    outside: Arc<AtomicUsize>,
}
impl Rig {
    fn app(&self) -> App {
        let working = self.setup.get("working").is_some_and(|w| w == true);
        Saved::open(self.dir.join("notes.json"), Notes::default())
            .unwrap()
            .secret("token")
            .can_change(move |_| {
                if working {
                    Err(Fail::new("job_running", "Later."))
                } else {
                    Ok(())
                }
            })
            .status(|n| Status::standby().data(json!({"notes": n.notes.len()})))
    }
    /// Another process would make its own, so each call does.
    fn port(&self) -> Port<App> {
        let outside = self.outside.clone();
        let clear = |a: &App| {
            Request::new(format!("Remove {} notes", a.notes.len())).details(json!(a.notes))
        };
        let empty = |a: &mut App, _: &Call<'_>| {
            a.notes.clear();
            Ok(json!({}))
        };
        let keep_token = |a: &mut App, c: &Call<'_>| {
            a.token = c.text("token")?.into();
            Ok(json!({}))
        };
        let token = || Arg::text("token").required().secret();
        Port::new("notes", "1", self.dir.join("port"))
            .guide("Short notes.")
            .options(options(&self.setup))
            .action(read("list", "All the notes.").run(|a: &App, _| Ok(json!({"notes": a.notes}))))
            .action(
                change("add", "Adds a note.")
                    .arg(Arg::text("text").required().max(20))
                    .arg(Arg::integer("times").min(1).max(3))
                    .arg(Arg::flag("end"))
                    .arg(Arg::choice("place", &["first", "last"]))
                    .arg(Arg::texts("tags"))
                    .run(|a: &mut App, c| {
                        for _ in 0..c.get("times").and_then(Value::as_i64).unwrap_or(1) {
                            a.notes.push(c.text("text")?.into());
                        }
                        let names = ["text", "times", "end", "place", "tags"];
                        let args: Map<String, Value> = names
                            .iter()
                            .filter_map(|n| Some((n.to_string(), c.get(n)?.clone())))
                            .collect();
                        Ok(json!({"args": args}))
                    }),
            )
            .action(
                change("set_token", "Keeps it.")
                    .arg(token())
                    .run(keep_token),
            )
            .action(change("broken", "Fails.").run(|a: &mut App, _| {
                a.notes.push("half".into());
                Err(Fail::new("on_purpose", "On purpose."))
            }))
            .action(
                change("keep", "Leaves the first ones.")
                    .arg(Arg::integer("n").required())
                    .run(|a: &mut App, c| {
                        let n = c.integer("n")?.max(0) as usize;
                        let gone = a.notes.len().saturating_sub(n);
                        if gone > 1 {
                            c.need_yes(Request::new(format!("Remove {gone} notes")))?;
                        }
                        a.notes.truncate(n);
                        Ok(json!({}))
                    }),
            )
            .action(
                ask("clear", "Removes every note.")
                    .arg(Arg::text("note"))
                    .request(move |a: &App, _| match a.notes.is_empty() {
                        true => Err(Fail::new("nothing_there", "There are no notes.")),
                        false => Ok(clear(a)),
                    })
                    .run(empty),
            )
            .action(ask("log_in", "Keeps it.").arg(token()).run(keep_token))
            .action(
                ask("private", "Removes every note.")
                    .request(move |a: &App, _| clear(a).only_in_app())
                    .run(empty),
            )
            .action(
                ask("send", "Sends them.")
                    .arg(Arg::flag("fail"))
                    .outside_state()
                    .run(move |_: &mut App, c| {
                        outside.fetch_add(1, SeqCst);
                        if c.flag("fail") {
                            Err(Fail::new("on_purpose", "On purpose."))
                        } else {
                            Ok(json!({}))
                        }
                    }),
            )
            .action(person_only("print", "Prints them."))
            .build()
            .unwrap()
    }
}

/// The settings, and the notes that it starts with.
fn read_setup(setup: &Value) -> (Options, Vec<String>) {
    let mut k = Keys::new(setup);
    let seconds = Duration::from_secs_f64;
    let mut o = Options::new()
        .read_only(k.flag("read_only"))
        .yes_in_chat(k.flag("yes_in_chat"));
    o = o.yes_after(seconds(k.number("time_to_read").unwrap_or(0.0)));
    if k.flag("revision_needed") {
        o = o.revision(RevisionCheck::Required);
    }
    if let Some(n) = k.number("max_requests") {
        o = o.max_requests(n as usize);
    }
    if let Some(n) = k.number("permission_lasts") {
        o = o.permission_lasts(seconds(n));
    }
    let notes = k
        .list("notes")
        .iter()
        .map(|n| n.as_str().unwrap().into())
        .collect();
    k.flag("working");
    k.end();
    (o, notes)
}
fn options(setup: &Value) -> Options {
    read_setup(setup).0
}

fn code<T>(r: Result<T, Fail>) -> Option<String> {
    r.err().map(|e| e.code.into_owned())
}
fn person(desk: &mut Option<Desk<App>>, rig: &Rig, what: &str, k: &mut Keys, kept: &mut Kept) {
    match what {
        "opens" => {
            assert!(desk.is_none());
            *desk = Some(rig.port().desk().unwrap());
            return;
        }
        "closes" => return drop(desk.take().expect("a window")),
        _ => {}
    }
    let desk = desk.as_ref().expect("a window");
    let waiting = |about: &str| {
        let l = desk.requests().unwrap();
        l.iter()
            .find(|r| r.action == about && r.answer == Answer::Pending)
            .expect("a request")
            .id
            .clone()
    };
    let r = match what {
        "looks" => {
            let l = desk.requests().unwrap();
            let l: Vec<Value> = l
                .iter()
                .map(|r| json!({"action": r.action, "text": r.text(), "reason": r.reason, "answer": r.answer}))
                .collect();
            let sees = k.take("sees").expect("sees");
            return matches(&sees, Some(&l.into()), kept).unwrap();
        }
        "yes" => {
            let id = waiting(&k.text("about").unwrap());
            if !k.flag("at_once") {
                while !desk.can_accept(&id) {
                    sleep(Duration::from_millis(20));
                    desk.requests().unwrap();
                }
            }
            desk.accept(&id)
        }
        "no" => desk.reject(&waiting(&k.text("about").unwrap())),
        "never" => desk.block(&k.text("about").unwrap(), None),
        "allows" => {
            let about = k.text("about").unwrap();
            let l = desk.blocked().unwrap();
            desk.unblock(&l.iter().find(|b| b.action == about).unwrap().id)
        }
        "adds" => {
            let text = k.text("text").unwrap();
            desk.change(&mut rig.app(), "add", |a| {
                a.notes.push(text);
                Ok(())
            })
        }
        "undoes" => desk.undo(&mut rig.app(), None).map(drop),
        _ => panic!("the person does not know how to: {what}"),
    };
    assert_eq!(code(r), k.text("gets"));
}

fn everything_in(dir: &Path) -> String {
    let mut all = String::new();
    for e in fs::read_dir(dir).unwrap() {
        let e = e.unwrap().path();
        if e.is_dir() {
            all += &everything_in(&e);
        } else {
            all += &String::from_utf8_lossy(&fs::read(e).unwrap_or_default());
        }
    }
    all
}

fn run(case: &mut Keys, dir: PathBuf) {
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let rig = Rig {
        setup: case.take("app").unwrap_or(json!({})),
        dir,
        outside: Arc::default(),
    };
    let mut app = rig.app();
    app.notes = read_setup(&rig.setup).1;
    app.save().unwrap();
    let mut desk = None;
    let mut kept = Kept::new();
    let mut talks: HashMap<String, (Session<App>, App)> = HashMap::new();
    let steps = case.list("steps");
    let checks = |s: &&Value| {
        ["gets", "sees", "outside", "written_nowhere"]
            .iter()
            .any(|k| s.get(k).is_some())
    };
    assert!(steps.iter().filter(checks).count() > 0, "it checks nothing");
    for (n, step) in steps.iter().enumerate() {
        println!("  step {}: {step}", n + 1);
        let mut k = Keys::new(step);
        if let Some(what) = k.text("person") {
            person(&mut desk, &rig, &what, &mut k, &mut kept);
        } else if let Some(s) = k.number("wait") {
            sleep(Duration::from_secs_f64(s));
        } else if let Some(n) = k.number("outside") {
            assert_eq!(rig.outside.load(SeqCst), n as usize);
        } else if let Some(t) = k.take("written_nowhere") {
            let t = fill(&t, &kept);
            let all = everything_in(&rig.dir.join("port"));
            assert!(
                !all.is_empty() && !all.contains(t.as_str().unwrap()),
                "{t} is written"
            );
        } else {
            let gets = k.take("gets").expect("gets");
            assert!(
                gets.is_null() || gets.as_object().is_some_and(|m| !m.is_empty()),
                "it expects nothing"
            );
            let got = if let Some(args) = k.take("ai") {
                let args = fill(&args, &kept);
                let args = args
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|a| a.as_str().unwrap().to_owned());
                let mut out = Vec::new();
                let good = rig.port().cli(&mut rig.app(), args, &mut out).unwrap();
                let out = String::from_utf8(out).unwrap();
                assert_eq!(out.find('\n'), Some(out.len() - 1), "one line");
                let v: Value = serde_json::from_str(&out).unwrap();
                assert_eq!(v["ok"], good);
                Some(v)
            } else {
                talk(&mut talks, &rig, &mut k, &kept)
            };
            match (&gets, &got) {
                (Value::Null, None) => {}
                (Value::Null, Some(v)) => panic!("an answer that was not expected: {v}"),
                _ => matches(&gets, got.as_ref(), &mut kept).unwrap(),
            }
        }
        k.end();
    }
}

fn talk(
    talks: &mut HashMap<String, (Session<App>, App)>,
    rig: &Rig,
    k: &mut Keys,
    kept: &Kept,
) -> Option<Value> {
    let read_only = k.flag("read_only");
    let (greeted, can_ask) = (k.flag("greeted"), k.flag("can_ask"));
    let (session, app) = talks
        .entry(k.text("in").unwrap_or_default())
        .or_insert_with(|| (rig.port().session(read_only), rig.app()));
    let mut say = |m: &str| {
        session
            .handle(app, m)
            .map(|s| serde_json::from_str::<Value>(&s).unwrap())
    };
    if let Some(line) = k.text("line") {
        return say(&line);
    }
    let tool = k.text("tool");
    let mut m = match &tool {
        None => fill(&k.take("mcp").expect("a step that is known"), kept),
        Some(name) => {
            let mut p = k.take("with").map_or(json!({}), |w| fill(&w, kept));
            p["name"] = name.as_str().into();
            p["arguments"] = k.take("arguments").map_or(json!({}), |a| fill(&a, kept));
            json!({"method": "tools/call", "params": p})
        }
    };
    if !greeted {
        m["params"]["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": if can_ask { json!({"elicitation": {}}) } else { json!({}) },
        });
    }
    (m["jsonrpc"], m["id"]) = ("2.0".into(), 5.into());
    let v = say(&m.to_string()).expect("an answer");
    assert_eq!((&v["jsonrpc"], &v["id"]), (&json!("2.0"), &json!(5)));
    Some(if tool.is_some() {
        v.get("result").unwrap_or_else(|| panic!("{v}")).clone()
    } else {
        v
    })
}

fn file(name: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("conformance")
        .join(format!("{name}.json"));
    let mut f = Keys::new(&serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap());
    f.text("about").expect("about");
    let needs = f.list("needs");
    let cases = f.list("cases");
    f.end();
    assert!(!cases.is_empty());
    for (n, case) in cases.iter().enumerate() {
        let mut case = Keys::new(case);
        println!("{name}: {}", case.text("name").expect("name"));
        for x in needs.iter().chain(&case.list("needs")) {
            // This version has all of them.
            assert!(HAS.contains(&x.as_str().unwrap()), "unknown part: {x}");
        }
        run(
            &mut case,
            Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("conformance_{name}_{n}")),
        );
        case.end();
    }
}

#[test]
fn answers() {
    file("answers");
}
#[test]
fn permissions() {
    file("permissions");
}
#[test]
fn mcp() {
    file("mcp");
}
#[test]
fn chat() {
    file("chat");
}
#[test]
fn optional() {
    file("optional");
}
/// The same number can be written in two ways.
fn alike(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| alike(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| alike(v, w)))
        }
        _ => a == b,
    }
}
#[test]
fn panel() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("conformance/panel.json");
    let file: Value = serde_json::from_str(&fs::read_to_string(here).unwrap()).unwrap();
    let parts = || {
        [
            Part::heading("{title}"),
            Part::text("{note.text}").dim(),
            Part::choice("show", "period")
                .label("Period")
                .option("week", "A week")
                .option("month", "A month"),
            Part::row([
                Part::figure("{sold}", "Sold"),
                Part::bar("done")
                    .max_from("total")
                    .label("{done} of {total}")
                    .low(2, "Few"),
            ]),
            Part::chart("days", "day", "sold").label("Each day").bars(),
            Part::section(
                "Tasks",
                [Part::list(
                    "tasks",
                    [
                        Part::check("mark", "done").label("{name}"),
                        Part::slider("edit", "effort").label("Effort"),
                        Part::field("edit", "name").value_from("name").label("Name"),
                        Part::button("mark", "Done").with("done", true),
                    ],
                )],
            ),
            Part::table("tasks").column("Name", Part::text("{name}")),
            Part::board("tasks", "stage", [Part::text("{name}")]).moves("move"),
            Part::field("add", "name").label("New"),
            Part::button("undo", "Undo"),
        ]
    };
    let number = || Arg::integer("number").required();
    let nothing = |_: &mut Saved<Value>, _: &Call| Ok(json!({}));
    for (i, case) in file["data"].as_array().unwrap().iter().enumerate() {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("conformance_panel_{i}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut app = Saved::open(dir.join("data.json"), case["data"].clone()).unwrap();
        let port = Port::new("app", "1", dir.join("port"))
            .action(
                read("show", "")
                    .arg(Arg::choice("period", &["week", "month"]))
                    .run(|a: &Saved<Value>, _| Ok((**a).clone())),
            )
            .action(
                change("mark", "")
                    .arg(number())
                    .arg(Arg::flag("done").required())
                    .run(nothing),
            )
            .action(
                change("edit", "")
                    .arg(number())
                    .arg(Arg::integer("effort").min(0).max(10))
                    .arg(Arg::text("name").min(1).max(40))
                    .run(nothing),
            )
            .action(
                change("move", "")
                    .arg(number())
                    .arg(Arg::choice("stage", &["todo", "done"]).required())
                    .run(nothing),
            )
            .action(
                change("add", "")
                    .arg(Arg::text("name").required())
                    .run(nothing),
            )
            .panel(Panel::parts("show", parts()))
            .build()
            .unwrap();
        match (port.check_panels(&app), case["missing"].as_str()) {
            (Ok(()), None) => {}
            (Err(e), Some(name)) => assert!(
                e.message.contains(&format!("`{name}`")),
                "{i}: {}",
                e.message
            ),
            (r, _) => panic!("{i}: {r:?}"),
        }
        let m = json!({"jsonrpc": "2.0", "id": 1, "method": "resources/read", "params": {"uri": "ui://app/show.html", "_meta": {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientCapabilities": {},
            "io.modelcontextprotocol/clientInfo": {"name": "chat", "version": "1"}}}});
        let a = port
            .session(false)
            .handle(&mut app, &m.to_string())
            .unwrap();
        let a: Value = serde_json::from_str(&a).unwrap();
        let html = a["result"]["contents"][0]["text"].as_str().unwrap();
        let setup = html
            .split_once("const setup = ")
            .unwrap()
            .1
            .split_once(";\n")
            .unwrap()
            .0;
        let setup: Value = serde_json::from_str(setup).unwrap();
        assert!(
            alike(&setup["parts"], &file["parts"]),
            "{:#}",
            setup["parts"]
        );
    }
}
#[test]
fn every_file_is_here() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("conformance");
    let mut l: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    l.retain(|n| n.ends_with(".json"));
    l.sort();
    assert_eq!(
        l,
        [
            "answers.json",
            "chat.json",
            "mcp.json",
            "optional.json",
            "panel.json",
            "permissions.json"
        ]
    );
}

/// What compares has to be able to say no.
#[test]
fn the_comparison() {
    let good = |want: Value, got: Value| matches(&want, Some(&got), &mut Kept::new()).is_ok();
    let got = json!({"a": 1, "b": "text", "c": [1, 2]});
    for want in [
        json!({}),
        json!({"a": 1}),
        json!({"b": {"$any": "text"}}),
        json!({"b": {"$has": ["ex", "t"]}}),
        json!({"c": {"$includes": [2]}}),
        json!({"d": {"$absent": true}}),
        json!({"a": {"$not": 2}}),
        json!({"a": {"$save": "x"}, "c": ["${x}", 2]}),
    ] {
        assert!(good(want.clone(), got.clone()), "{want}");
    }
    for want in [
        json!([]),
        json!({"a": 2}),
        json!({"a": "1"}),
        json!({"d": 1}),
        json!({"a": {"$any": "text"}}),
        json!({"d": {"$any": "text"}}),
        json!({"b": {"$has": ["ex", "z"]}}),
        json!({"c": [1]}),
        json!({"c": [2, 1]}),
        json!({"c": {"$includes": [3]}}),
        json!({"a": {"$absent": true}}),
        json!({"a": {"$not": 1}}),
        json!({"d": {"$not": 1}}),
        json!({"c": {"$save": "x"}}),
        json!({"a": {"$save": "x"}, "c": [1, "${x}"]}),
        json!({"a": null}),
    ] {
        assert!(!good(want.clone(), got.clone()), "{want}");
    }
}
