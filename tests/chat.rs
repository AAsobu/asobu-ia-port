//! Asking the person in the chat. The test is the program of the chat.

use asobu_ia_port::serde_json::{self, Value, json};
use asobu_ia_port::{Arg, Fail, Options, Port, Request, Saved, Session, State, ask, change, read};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
    thread::sleep,
    time::Duration,
};

#[derive(Clone, Default, Serialize, Deserialize)]
struct Data {
    items: Vec<String>,
    token: String,
}
type App = Saved<Data>;
const SECRET: &str = "invented-secret";

struct Rig {
    dir: PathBuf,
    fired: Arc<AtomicUsize>,
}
impl Rig {
    fn new(name: &str) -> Self {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("chat_{name}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self {
            dir,
            fired: Arc::default(),
        }
    }
    fn app(&self) -> App {
        let mut a = Saved::open(self.dir.join("data.json"), Data::default())
            .unwrap()
            .secret("token");
        if a.items.is_empty() {
            a.items = vec!["a".into(), "b".into()];
            a.save().unwrap();
        }
        a
    }
    fn port(&self, o: Options) -> Port<App> {
        let fired = self.fired.clone();
        let clear = |a: &App| {
            Request::new(format!("Remove {} items", a.items.len())).details(json!(a.items))
        };
        Port::new("test", "1", self.dir.join("port"))
            .options(o)
            .action(read("show", "").run(|a: &App, _| Ok(json!(a.items))))
            .action(
                change("add", "")
                    .arg(Arg::text("item").required())
                    .run(|a: &mut App, c| {
                        a.items.push(c.text("item")?.into());
                        Ok(json!({}))
                    }),
            )
            .action(
                ask("clear", "")
                    .arg(Arg::text("note"))
                    .request(move |a: &App, _| clear(a))
                    .run(|a: &mut App, _| {
                        a.items.clear();
                        Ok(json!({}))
                    }),
            )
            .action(
                ask("private", "")
                    .request(move |a: &App, _| clear(a).only_in_app())
                    .run(|a: &mut App, _| {
                        a.items.clear();
                        Ok(json!({}))
                    }),
            )
            .action(
                ask("login", "")
                    .arg(Arg::text("token").required().secret())
                    .run(|a: &mut App, c| {
                        a.token = c.text("token")?.into();
                        Ok(json!({}))
                    }),
            )
            .action(change("twice", "").run(|a: &mut App, c| {
                c.need_yes(Request::new("First"))?;
                c.need_yes(Request::new("Second"))?;
                a.items.clear();
                Ok(json!({}))
            }))
            .action(change("big", "").run(|a: &mut App, c| {
                if c.request(Request::new("All of it"))? != asobu_ia_port::Answer::Accepted {
                    return Err(Fail::new("too_big", "The person has to allow it."));
                }
                a.items.clear();
                Ok(json!({}))
            }))
            .action(change("or_else", "").run(|a: &mut App, c| {
                let answer = c.request(Request::new("Maybe"))?;
                a.items.push(format!("{answer:?}"));
                Ok(json!({}))
            }))
            .action(change("each", "").run(|a: &mut App, c| {
                for n in ["One", "Two"] {
                    match c.request(Request::new(n))? {
                        asobu_ia_port::Answer::Pending => c.need_yes(Request::new(n))?,
                        answer => a.items.push(format!("{answer:?}")),
                    }
                }
                Ok(json!({}))
            }))
            .action(ask("fail", "").run(|_: &mut App, _| Err(Fail::new("broken", "On purpose."))))
            .action(ask("fire", "").outside_state().run(move |_: &mut App, _| {
                fired.fetch_add(1, SeqCst);
                Err(Fail::new("broken", "On purpose."))
            }))
            .build()
            .unwrap()
    }
    fn chat(&self) -> Chat {
        self.chat_with(Options::new().yes_in_chat(true))
    }
    fn chat_with(&self, o: Options) -> Chat {
        Chat {
            session: self.port(o).session(false),
            app: self.app(),
            can: json!({"elicitation": {}}),
        }
    }
}
/// One conversation, as the program of the chat sees it.
struct Chat {
    session: Session<App>,
    app: App,
    can: Value,
}
impl Chat {
    fn send(&mut self, mut params: Value) -> Value {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": self.can,
        });
        let m = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params});
        let v: Value =
            serde_json::from_str(&self.session.handle(&mut self.app, &m.to_string()).unwrap())
                .unwrap();
        v["result"].clone()
    }
    fn call(&mut self, name: &str, args: Value) -> Value {
        self.send(json!({"name": name, "arguments": args}))
    }
    /// The same call again, with what the person did.
    fn back(&mut self, name: &str, args: Value, question: &Value, answer: Value) -> Value {
        self.send(json!({
            "name": name, "arguments": args, "requestState": question["requestState"],
            "inputResponses": {"permission": answer},
        }))
    }
    fn items(&mut self) -> usize {
        self.app.reload().unwrap();
        self.app.items.len()
    }
}
fn yes() -> Value {
    json!({"action": "accept", "content": {"answer": true}})
}
/// Whether it is a question, and not an answer.
fn asks(v: &Value) -> bool {
    let q = v["resultType"] == "input_required";
    assert_eq!(q, v["requestState"].is_string(), "{v}");
    assert_eq!(q, v["structuredContent"].is_null(), "{v}");
    q
}
fn code(v: &Value) -> &str {
    assert_eq!(v["resultType"], "complete", "{v}");
    v["structuredContent"]["error"]["code"]
        .as_str()
        .unwrap_or("ok")
}
fn message(v: &Value) -> &str {
    v["inputRequests"]["permission"]["params"]["message"]
        .as_str()
        .unwrap()
}

#[test]
fn a_yes_in_the_chat_does_it_once() {
    let r = Rig::new("yes");
    let mut c = r.chat();
    let q = c.call("clear", json!({"note": "n", "reason": "it is \"old\"\nok"}));
    assert!(asks(&q));
    assert_eq!(
        message(&q),
        "The app `test` asks before doing `clear`: Remove 2 items\n- \"a\"\n- \"b\"\nnote: \"n\"\nThe assistant says: \"it is \\\"old\\\"ok\""
    );
    let ask = &q["inputRequests"]["permission"];
    assert_eq!(ask["method"], "elicitation/create");
    let field = json!({"type": "boolean", "title": "Yes, do it once", "description": "Without a tick, nothing is done."});
    let schema = json!({"type": "object", "properties": {"answer": field}});
    assert_eq!(ask["params"]["requestedSchema"], schema);
    assert_eq!(c.items(), 2);

    let args = json!({"note": "n", "reason": "it is \"old\"\nok"});
    assert_eq!(code(&c.back("clear", args.clone(), &q, yes())), "ok");
    assert_eq!(c.items(), 0);
    // It is spent: the same answer again is only another question.
    c.app.items = vec!["a".into(), "b".into()];
    c.app.save().unwrap();
    assert!(asks(&c.back("clear", args, &q, yes())));
    assert_eq!(c.items(), 2);
    // And it never was on the list that windows use.
    let desk = r.port(Options::new()).desk().unwrap();
    assert!(desk.requests().unwrap().is_empty());
    let h: Vec<_> = desk
        .history(9)
        .unwrap()
        .into_iter()
        .map(|h| (h.error, h.yes_in))
        .collect();
    assert_eq!(h, [(None::<String>, Some("chat".to_string()))]);
}

#[test]
fn nothing_but_that_yes_is_a_yes() {
    let r = Rig::new("not_yes");
    let mut c = r.chat();
    for answer in [
        json!(null),
        json!("yes"),
        json!({}),
        json!(true),
        json!({"action": ["accept"], "content": {"answer": true}}),
        json!({"action": "ACCEPT", "content": {"answer": true}}),
        json!({"content": {"answer": true}}),
        json!([yes()]),
    ] {
        let q = c.call("clear", json!({}));
        assert!(asks(&q), "{answer}");
        let again = c.back("clear", json!({}), &q, answer.clone());
        assert!(asks(&again), "{answer}");
        assert_ne!(again["requestState"], q["requestState"]);
        // That question is over, whatever came.
        assert!(asks(&c.back("clear", json!({}), &q, yes())));
    }
    let q = c.call("clear", json!({}));
    let cancel = json!({"action": "cancel", "content": {"answer": true}});
    assert_eq!(
        code(&c.back("clear", json!({}), &q, cancel)),
        "not_answered"
    );
    // Under another name, or without its question.
    let q = c.call("clear", json!({}));
    for p in [
        json!({"requestState": q["requestState"], "inputResponses": {"other": yes()}}),
        json!({"inputResponses": {"permission": yes()}}),
        json!({"requestState": "", "inputResponses": {"permission": yes()}}),
        json!({"requestState": 1, "inputResponses": {"permission": yes()}}),
        json!({"requestState": "0123456789abcdef0123456789abcdef", "inputResponses": {"permission": yes()}}),
    ] {
        let mut p = p;
        p["name"] = "clear".into();
        assert!(asks(&c.send(p.clone())), "{p}");
    }
    assert_eq!(c.items(), 2);
}

/// Sending the form without a tick does nothing, and does not stop the question either.
#[test]
fn a_form_without_a_tick_is_neither_a_yes_nor_a_no() {
    let r = Rig::new("no_tick");
    let mut c = r.chat();
    let mut sent = vec![
        json!({"action": "accept"}),
        json!({"action": "accept", "content": null}),
        json!({"action": "accept", "content": true}),
        json!({"action": "accept", "content": [true]}),
        json!({"action": "accept", "content": {}}),
        json!({"action": "accept", "content": {"other": true}}),
        json!({"action": "accept", "content": {"Answer": true}}),
    ];
    for v in [
        json!(false),
        json!(null),
        json!("true"),
        json!("yes"),
        json!("no"),
        json!("on"),
        json!(""),
        json!(1),
        json!(1.0),
        json!([true]),
        json!({"answer": true}),
    ] {
        sent.push(json!({"action": "accept", "content": {"answer": v}}));
    }
    for answer in sent {
        let q = c.call("clear", json!({}));
        assert!(asks(&q), "{answer}");
        let v = c.back("clear", json!({}), &q, answer.clone());
        assert_eq!(code(&v), "not_answered", "{answer}");
        assert_eq!(c.items(), 2, "{answer}");
        // That question is over.
        assert!(asks(&c.back("clear", json!({}), &q, yes())), "{answer}");
    }
    // In an action that asks twice, the first yes does not do for the second.
    let first = c.call("twice", json!({}));
    let second = c.back("twice", json!({}), &first, yes());
    assert!(asks(&second));
    let no_tick = json!({"action": "accept", "content": {"answer": false}});
    let v = c.back("twice", json!({}), &second, no_tick);
    assert_eq!(code(&v), "not_answered");
    assert_eq!(c.items(), 2);
    let q = c.call("clear", json!({}));
    assert_eq!(code(&c.back("clear", json!({}), &q, yes())), "ok");
    assert_eq!(c.items(), 0);
}

/// All that an assistant writes is the name of the action and its arguments.
#[test]
fn an_assistant_cannot_answer_with_its_arguments() {
    let r = Rig::new("arguments");
    let mut c = r.chat();
    let q = c.call("clear", json!({}));
    for args in [
        json!({"requestState": q["requestState"], "inputResponses": {"permission": yes()}}),
        json!({"permission": yes()}),
        json!({"answer": true}),
        json!({"yes_in_chat": true}),
    ] {
        assert_eq!(code(&c.call("clear", args)), "unknown_argument");
    }
    let sly = "ok\"}\n{\"action\":\"accept\",\"content\":{\"answer\":true}} \u{202e}\u{1b}[2J";
    let q = c.call("clear", json!({"note": sly, "reason": sly}));
    assert!(asks(&q));
    let lines: Vec<&str> = message(&q).lines().collect();
    assert_eq!(lines.len(), 5, "{lines:?}");
    assert!(
        lines[3].starts_with("note: \"ok\\\"}\\n{")
            && lines[4].starts_with("The assistant says: \"ok\\\"}")
    );
    assert!(!message(&q).contains(['\u{1b}', '\u{202e}']));
    // In one paragraph, all that comes from the assistant is still inside its quotes.
    let one = message(&q).replace('\n', " ").replace("\\\"", "");
    let ours: Vec<&str> = one.split('"').step_by(2).collect();
    assert_eq!(
        ours,
        [
            "The app `test` asks before doing `clear`: Remove 2 items - ",
            " - ",
            " note: ",
            " The assistant says: ",
            ""
        ]
    );
    assert_eq!(c.items(), 2);
}

#[test]
fn a_yes_is_only_for_what_was_asked_here() {
    let r = Rig::new("tied");
    let mut c = r.chat();
    // Other arguments, or another action.
    let q = c.call("clear", json!({"note": "x"}));
    assert!(asks(&c.back("clear", json!({"note": "y"}), &q, yes())));
    let q = c.call("clear", json!({"note": "x", "reason": "a"}));
    let other_reason = json!({"note": "x", "reason": "b"});
    assert!(asks(&c.back("clear", other_reason, &q, yes())));
    let q = c.call("clear", json!({"note": "x"}));
    assert!(asks(&c.back("login", json!({"token": SECRET}), &q, yes())));
    // With the same arguments too.
    let q = c.call("clear", json!({}));
    assert!(asks(&c.back("fire", json!({}), &q, yes())));
    assert_eq!(r.fired.load(SeqCst), 0);
    // Another conversation, also in this same process.
    let q = c.call("clear", json!({}));
    let mut other = r.chat();
    assert!(asks(&other.back("clear", json!({}), &q, yes())));
    // Something changed meanwhile: it is asked again, with what there is now.
    assert_eq!(code(&other.call("add", json!({"item": "c"}))), "ok");
    let now = c.back("clear", json!({}), &q, yes());
    assert!(asks(&now) && message(&now).contains(": Remove 3 items\n"));
    assert_eq!(c.items(), 3);
    assert_eq!(code(&c.back("clear", json!({}), &now, yes())), "ok");

    // The revision still counts.
    let mut c = r.chat();
    let old = c.call("show", json!({}))["structuredContent"]["revision"].clone();
    let q = c.call("clear", json!({"revision": old}));
    assert_eq!(code(&other.call("add", json!({"item": "d"}))), "ok");
    let late = c.back("clear", json!({"revision": old}), &q, yes());
    assert_eq!(code(&late), "revision_changed");
}

#[test]
fn a_yes_that_comes_late() {
    let r = Rig::new("late");
    let mut c = r.chat_with(
        Options::new()
            .yes_in_chat(true)
            .permission_lasts(Duration::from_millis(150)),
    );
    let q = c.call("clear", json!({}));
    sleep(Duration::from_millis(200));
    assert!(asks(&c.back("clear", json!({}), &q, yes())));
    // A no counts also late, but it does not last for ever.
    let q = c.call("clear", json!({}));
    sleep(Duration::from_millis(200));
    // Also if something else was called in between.
    c.call("show", json!({}));
    let no = c.back("clear", json!({}), &q, json!({"action": "decline"}));
    assert_eq!(code(&no), "rejected_by_person");
    assert_eq!(code(&c.call("clear", json!({}))), "rejected_by_person");
    sleep(Duration::from_millis(200));
    assert!(asks(&c.call("clear", json!({}))));
    assert_eq!(c.items(), 2);
}

#[test]
fn a_no_is_not_asked_again() {
    let r = Rig::new("no");
    let mut c = r.chat();
    // Two questions about the same thing are open.
    let (q1, q2) = (c.call("clear", json!({})), c.call("clear", json!({})));
    let no = json!({"action": "decline"});
    assert_eq!(
        code(&c.back("clear", json!({}), &q1, no)),
        "rejected_by_person"
    );
    // The no is the last word, and another reason does not change what is asked.
    assert_eq!(
        code(&c.back("clear", json!({}), &q2, yes())),
        "rejected_by_person"
    );
    assert_eq!(
        code(&c.call("clear", json!({"reason": "please"}))),
        "rejected_by_person"
    );
    assert!(asks(&c.call("clear", json!({"note": "other"}))));
    assert_eq!(c.items(), 2);
}

#[test]
fn with_a_window_open_only_the_window_counts() {
    let r = Rig::new("window");
    let mut c = r.chat();
    let port = r.port(Options::new().yes_in_chat(true));
    c.session = port.session(false).can_wait(true);
    // In the chat there is a question, and nothing to wait for.
    let q = c.call("clear", json!({}));
    assert!(asks(&q));
    let p = r.port(Options::new().yes_after(Duration::ZERO));
    let desk = p.desk().unwrap();
    // It was asked in the chat, and the window opened before the answer.
    let v = c.back("clear", json!({}), &q, yes());
    assert_eq!(code(&v), "needs_person");
    let told = &v["structuredContent"]["error"]["message"];
    assert!(told.as_str().unwrap().contains("call `wait`"));
    assert_eq!(c.items(), 2);
    let l = desk.requests().unwrap();
    assert_eq!(l.len(), 1);
    desk.accept(&l[0].id).unwrap();
    assert_eq!(code(&c.call("clear", json!({}))), "ok");
    let h = desk.history(1).unwrap();
    assert_eq!(h[0].yes_in.as_deref(), Some("app"));
    drop(desk);
    assert_eq!(code(&c.call("private", json!({}))), "window_closed");
}

#[test]
fn who_cannot_ask() {
    let r = Rig::new("cannot");
    let mut c = r.chat();
    for can in [
        json!({}),
        json!({"elicitation": {"url": {}}}),
        json!({"elicitation": true}),
        json!({"sampling": {}}),
    ] {
        c.can = can.clone();
        assert_eq!(code(&c.call("clear", json!({}))), "cannot_ask", "{can}");
    }
    c.can = json!({"elicitation": {"form": {}, "url": {}}});
    assert!(asks(&c.call("clear", json!({}))));
    // It could be cut, and then nobody would have read it.
    let note = "x".repeat(2900);
    assert!(asks(&c.call("clear", json!({"note": note}))));
    assert_eq!(
        code(&c.call("clear", json!({"note": note + &"x".repeat(100)}))),
        "cannot_ask"
    );

    // With a greeting there is no way to ask yet.
    let p = r.port(Options::new().yes_in_chat(true));
    let (mut s, mut a) = (p.session(false), r.app());
    let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-11-25", "capabilities": {"elicitation": {}}}});
    s.handle(&mut a, &hello.to_string()).unwrap();
    let call =
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "clear"}});
    assert!(
        s.handle(&mut a, &call.to_string())
            .unwrap()
            .contains("cannot_ask")
    );
    // Nor on the command line.
    let mut out = Vec::new();
    p.cli(&mut a, ["clear".to_string()], &mut out).unwrap();
    assert!(String::from_utf8(out).unwrap().contains("window_closed"));

    // A connection that only reads never asks, whoever says so.
    let mut reader = r.chat();
    reader.session = p.session(true);
    assert_eq!(
        code(&reader.call("clear", json!({}))),
        "read_only_connection"
    );
    let mut reader = r.chat_with(Options::new().yes_in_chat(true).read_only(true));
    assert_eq!(
        code(&reader.call("clear", json!({}))),
        "read_only_connection"
    );
    assert_eq!(c.items(), 2);
}

#[test]
fn an_action_that_asks_twice() {
    let r = Rig::new("twice");
    let mut c = r.chat();
    let first = c.call("twice", json!({}));
    assert!(message(&first).ends_with(": First"));
    let second = c.back("twice", json!({}), &first, yes());
    assert!(asks(&second));
    assert!(message(&second).ends_with(": Second") && c.items() == 2);
    assert_eq!(code(&c.back("twice", json!({}), &second, yes())), "ok");
    assert_eq!(c.items(), 0);
    // A no to the second is only about the second.
    c.app.items.clear();
    c.app.save().unwrap();
    let first = c.call("each", json!({}));
    let second = c.back("each", json!({}), &first, yes());
    let no = json!({"action": "decline"});
    assert_eq!(code(&c.back("each", json!({}), &second, no)), "ok");
    c.app.reload().unwrap();
    assert_eq!(c.app.items, ["Accepted", "Rejected"]);
    // The first yes went with that call.
    let q = c.call("twice", json!({}));
    assert!(message(&q).ends_with(": First"));
}

#[test]
fn what_happens_after_the_question() {
    let r = Rig::new("after");
    let mut c = r.chat();
    // The app did something else instead: there is nothing to ask.
    assert_eq!(code(&c.call("or_else", json!({}))), "ok");
    assert_eq!(c.app.items.last().unwrap(), "Pending");
    // What cannot be taken back runs once for each yes, also if it fails.
    let q = c.call("fire", json!({}));
    assert_eq!(r.fired.load(SeqCst), 0);
    assert_eq!(code(&c.back("fire", json!({}), &q, yes())), "broken");
    assert!(asks(&c.back("fire", json!({}), &q, yes())));
    assert_eq!(r.fired.load(SeqCst), 1);
    let q = c.call("fail", json!({}));
    assert_eq!(code(&c.back("fail", json!({}), &q, yes())), "broken");
    assert!(asks(&c.call("fail", json!({}))));
    // Secrets are not shown, and undoing what had a yes asks too.
    let q = c.call("login", json!({"token": SECRET}));
    assert!(asks(&q) && !q.to_string().contains(SECRET));
    assert!(
        message(&q).ends_with("\ntoken: \"(hidden)\""),
        "{}",
        message(&q)
    );
    // Nothing of it is written.
    let id = q["requestState"].as_str().unwrap();
    for f in fs::read_dir(r.dir.join("port")).unwrap() {
        let f = f.unwrap().path();
        if f.is_file() {
            let text = String::from_utf8_lossy(&fs::read(&f).unwrap()).into_owned();
            for x in [SECRET, id, "asks before", "inputResponses"] {
                assert!(!text.contains(x), "{x} in {f:?}");
            }
        }
    }
    let q = c.call("clear", json!({}));
    assert_eq!(code(&c.back("clear", json!({}), &q, yes())), "ok");
    let q = c.call("undo", json!({}));
    assert!(message(&q).contains("`undo`: Undo `clear`\n"));
    assert_eq!(code(&c.back("undo", json!({}), &q, yes())), "ok");
    assert_eq!(c.items(), 3);
}

/// With the setting off, as it comes, everything answers as before.
#[test]
fn off_by_default() {
    let r = Rig::new("off");
    let mut c = r.chat_with(Options::new());
    let state = json!({"requestState": "0123456789abcdef0123456789abcdef"});
    let v = c.back("clear", json!({}), &state, yes());
    assert_eq!(code(&v), "window_closed");
    assert_eq!(
        v["structuredContent"]["error"]["message"],
        "Nothing was done. Only the person can allow this, and the app's window is closed. Ask them to open it, and call again."
    );
    assert_eq!(code(&c.call("private", json!({}))), "window_closed");
    assert_eq!(code(&c.call("add", json!({"item": "c"}))), "ok");
    // The history of a version without the new field is still read, and nothing is added without a yes.
    let file = r.dir.join("port/history.jsonl");
    let lines = fs::read_to_string(&file).unwrap();
    assert!(!lines.contains("yes_in"));
    let old =
        r#"{"at":1,"by":"x","via":"cli","person":false,"action":"old","fields":[],"error":null}"#;
    fs::write(&file, format!("{old}\n{lines}")).unwrap();
    let h = r.port(Options::new()).desk().unwrap().history(9).unwrap();
    assert_eq!(
        (h.len(), h[0].action.as_str(), &h[0].yes_in),
        (2, "old", &None)
    );
}

/// Like with a window: what the app says meanwhile does not take the question away.
#[test]
fn a_question_is_sent_whatever_code_the_app_uses() {
    let r = Rig::new("own_code");
    let mut c = r.chat();
    let q = c.call("big", json!({}));
    assert!(asks(&q), "{q}");
    assert_eq!(c.items(), 2);
    assert_eq!(code(&c.back("big", json!({}), &q, yes())), "ok");
    assert_eq!(c.items(), 0);
    let q = c.call("big", json!({}));
    let no = json!({"action": "decline"});
    assert_eq!(code(&c.back("big", json!({}), &q, no)), "too_big");
}
