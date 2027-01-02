//! Two ports on the same folder behave like two processes: each one opens its own files.

use asobu_ia_port::serde_json::{Map, Value, json};
use asobu_ia_port::{
    Access, Answer, Arg, Call, Caller, Fail, Follow, History, Mark, Options, Port, Request,
    RevisionCheck, Saved, State, Status, Store, ask, change, person_only, read,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
    thread,
    time::Duration,
};

#[derive(Clone, Default, Serialize, Deserialize)]
struct Data {
    items: Vec<String>,
    name: String,
    token: String,
    count: u64,
}
type App = Saved<Data>;

/// Without the pause before a yes, which has its own test.
fn options() -> Options {
    Options::new().yes_after(Duration::ZERO)
}
#[derive(Clone)]
struct Rig {
    dir: PathBuf,
    /// How many times something that cannot be taken back has run.
    fired: Arc<AtomicUsize>,
}
const SECRET: &str = "s3cr3t-value";

impl Rig {
    fn new(name: &str) -> Self {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self {
            dir,
            fired: Arc::default(),
        }
    }
    fn app(&self) -> App {
        Saved::open(self.dir.join("data.json"), Data::default())
            .unwrap()
            .secret("token")
    }
    fn port(&self) -> Port<App> {
        self.port_with(options())
    }
    fn port_with(&self, o: Options) -> Port<App> {
        self.finish(Port::new("test", "1", self.dir.join("port")).options(o))
    }
    fn port_in(&self, s: &Shelf) -> Port<App> {
        self.finish(
            Port::new("test", "1", self.dir.join("port"))
                .options(options())
                .store(s.clone()),
        )
    }
    fn finish(&self, port: asobu_ia_port::Builder<App>) -> Port<App> {
        let fired = self.fired.clone();
        port.action(
            read("show", "")
                .run(|a: &App, _| Ok(json!({"items": a.items, "name": a.name, "count": a.count}))),
        )
        .action(
            change("add", "")
                .arg(Arg::text("item").required().max(20))
                .run(|a: &mut App, c| {
                    a.items.push(c.text("item")?.into());
                    Ok(json!({}))
                }),
        )
        .action(
            change("rename", "")
                .arg(Arg::text("name").required())
                .run(|a: &mut App, c| {
                    a.name = c.text("name")?.into();
                    Ok(json!({}))
                }),
        )
        .action(change("bump", "").run(|a: &mut App, _| {
            a.count += 1;
            Ok(json!(a.count))
        }))
        .action(change("half", "").run(|a: &mut App, _| {
            a.name = "half".into();
            Err(Fail::new("broken", "On purpose."))
        }))
        .action(
            change("login", "")
                .arg(Arg::text("token").required().secret())
                .arg(Arg::text("name"))
                .run(|a: &mut App, c| {
                    a.token = c.text("token")?.into();
                    if let Ok(n) = c.text("name") {
                        a.name = n.into();
                    }
                    Ok(json!({}))
                }),
        )
        .action(
            ask("wipe", "")
                .arg(Arg::text("only"))
                .run(|a: &mut App, c| {
                    let only = c.text("only").unwrap_or_default();
                    a.items.retain(|i| !only.is_empty() && i != only);
                    Ok(json!({}))
                }),
        )
        .action(
            ask("secret_wipe", "")
                .arg(Arg::text("token").secret())
                .run(|a: &mut App, _| {
                    a.items.clear();
                    Ok(json!({}))
                }),
        )
        .action(ask("fire", "").arg(Arg::text("what")).outside_state().run(
            move |a: &mut App, _| {
                a.name = "not kept".into();
                fired.fetch_add(1, SeqCst);
                Ok(json!({}))
            },
        ))
        .action(
            change("maybe", "")
                .arg(Arg::integer("n").required())
                .run(|a: &mut App, c| {
                    let n = c.integer("n")?;
                    if n > 10
                        && c.request(Request::new("A big number").details(json!(n)))?
                            != Answer::Accepted
                    {
                        return Err(Fail::new("too_big", "The person has to allow it."));
                    }
                    a.count = n as u64;
                    Ok(json!({}))
                }),
        )
        .action(person_only("sell", ""))
        .build()
        .unwrap()
    }
    /// Everything the port wrote.
    fn written(&self) -> String {
        fn all(d: &Path, out: &mut String) {
            for e in fs::read_dir(d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    all(&p, out)
                } else {
                    out.push_str(&fs::read_to_string(p).unwrap_or_default())
                }
            }
        }
        let mut s = String::new();
        all(&self.dir.join("port"), &mut s);
        s
    }
}
fn args(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}
/// Someone who can wait.
fn wait(p: &Port<App>, a: &mut App, v: Value) -> Value {
    let who = Caller::new(None, "test").can_wait(true);
    p.call(a, &who, "wait", args(v)).unwrap().data
}
fn try_call(
    p: &Port<App>,
    a: &mut App,
    action: &str,
    v: Value,
) -> Result<(Value, Option<Value>), String> {
    p.call(a, &Caller::new(Some("tester"), "test"), action, args(v))
        .map(|d| (d.data, d.revision))
        .map_err(|e| e.code.into_owned())
}
fn ok(p: &Port<App>, a: &mut App, action: &str, v: Value) -> Value {
    try_call(p, a, action, v)
        .unwrap_or_else(|e| panic!("{action}: {e}"))
        .0
}
fn code(p: &Port<App>, a: &mut App, action: &str, v: Value) -> String {
    try_call(p, a, action, v).expect_err(action)
}

#[test]
fn arguments_are_checked_before_anything_runs() {
    let r = Rig::new("arguments");
    let (p, mut a) = (r.port(), r.app());
    assert_eq!(code(&p, &mut a, "add", json!({})), "missing_argument");
    assert_eq!(
        code(&p, &mut a, "add", json!({"item": null})),
        "missing_argument"
    );
    assert_eq!(
        code(&p, &mut a, "add", json!({"item": 3})),
        "invalid_argument"
    );
    assert_eq!(
        code(&p, &mut a, "add", json!({"item": "x".repeat(21)})),
        "invalid_argument"
    );
    assert_eq!(
        code(&p, &mut a, "add", json!({"item": "x", "itme": "y"})),
        "unknown_argument"
    );
    assert_eq!(
        code(&p, &mut a, "rename", json!({"name": "x".repeat(4097)})),
        "invalid_argument"
    );
    assert_eq!(code(&p, &mut a, "nope", json!({})), "unknown_action");
    assert_eq!(code(&p, &mut a, "sell", json!({})), "person_only");
    assert!(!r.dir.join("data.json").exists(), "nothing was saved");
    ok(&p, &mut a, "add", json!({"item": "x".repeat(20)}));
    assert_eq!(r.app().items.len(), 1);
}

#[test]
fn a_wrong_declaration_does_not_start() {
    let r = Rig::new("declaration");
    let build = |a: asobu_ia_port::Action<App>| {
        Port::new("t", "1", r.dir.join("p"))
            .action(a)
            .build()
            .err()
            .map(|e| e.code.into_owned())
    };
    let one = |name: &str, arg: Arg| build(read(name, "").arg(arg).run(|_: &App, _| Ok(json!({}))));
    assert_eq!(one("fine", Arg::text("x")), None);
    for (name, arg) in [
        ("not fine", Arg::text("x")),
        ("a", Arg::text("reason")),
        ("a", Arg::text("revision")),
        ("a", Arg::integer("x").min(2).max(1)),
        ("a", Arg::choice("x", &[])),
    ] {
        assert_eq!(one(name, arg).as_deref(), Some("invalid_setup"));
    }
}

#[test]
fn an_old_revision_is_refused() {
    let r = Rig::new("revision");
    let (p, mut a) = (r.port(), r.app());
    let (_, first) = try_call(&p, &mut a, "show", json!({})).unwrap();
    let first = first.unwrap();
    // The person changes something meanwhile, from another process.
    let other = r.port();
    other
        .desk()
        .unwrap()
        .change(&mut r.app(), "rename", |a| {
            a.name = "mine".into();
            Ok(())
        })
        .unwrap();
    assert_eq!(
        code(
            &p,
            &mut a,
            "rename",
            json!({"name": "yours", "revision": first})
        ),
        "revision_changed"
    );
    assert_eq!(r.app().name, "mine");
    let (v, now) = try_call(&p, &mut a, "show", json!({})).unwrap();
    assert_eq!(v["name"], "mine");
    let (_, after) = try_call(
        &p,
        &mut a,
        "rename",
        json!({"name": "yours", "revision": now.unwrap()}),
    )
    .unwrap();
    // The one it gets back is good for the next change.
    ok(&p, &mut a, "bump", json!({"revision": after.unwrap()}));

    let strict = r.port_with(options().revision(RevisionCheck::Required));
    assert_eq!(code(&strict, &mut a, "bump", json!({})), "revision_needed");
    let off = r.port_with(options().revision(RevisionCheck::Off));
    assert_eq!(
        code(&off, &mut a, "bump", json!({"revision": "x"})),
        "unknown_argument"
    );
    assert_eq!(try_call(&off, &mut a, "bump", json!({})).unwrap().1, None);
}

/// Whoever sends one wants it checked: an empty one must not let the change through.
#[test]
fn an_empty_revision_is_refused() {
    let r = Rig::new("empty_revision");
    let mut a = r.app();
    let p = r.port_with(options().words([("revision", "seen")]));
    let who = Caller::new(None, "test");
    for action in ["bump", "undo"] {
        let e = p.call(&mut a, &who, action, args(json!({"seen": null})));
        let e = e.unwrap_err();
        assert_eq!(e.code, "invalid_argument");
        assert!(e.message.contains("`seen`"), "{e}");
    }
    assert_eq!(r.app().count, 0);
    // Without it, as always.
    ok(&p, &mut a, "bump", json!({}));
    let p = r.port_with(options().revision(RevisionCheck::Required));
    assert_eq!(
        code(&p, &mut a, "bump", json!({"revision": null})),
        "revision_needed"
    );
    assert_eq!(r.app().count, 1);
}

#[test]
fn an_action_gets_all_its_arguments_at_once() {
    let r = Rig::new("all_arguments");
    let p = Port::<App>::new("t", "1", r.dir.join("port"))
        .options(options())
        .action(
            change("set", "")
                .arg(Arg::text("name").required())
                .arg(Arg::text("token").secret())
                .arg(Arg::flag("on"))
                .run(|_, c| Ok(Value::from(c.args().clone()))),
        )
        .build()
        .unwrap();
    let mut a = r.app();
    let rev = p
        .call(&mut a, &Caller::new(None, "test"), "status", Map::new())
        .unwrap()
        .revision;
    let sent = json!({"name": "x", "token": "t", "on": null, "revision": rev, "reason": "why"});
    let got = ok(&p, &mut a, "set", sent);
    assert_eq!(got, json!({"name": "x", "token": "t"}));
}

#[test]
fn changing_only_a_secret_changes_the_revision() {
    let r = Rig::new("secret_revision");
    let (p, mut a) = (r.port(), r.app());
    let rev = try_call(&p, &mut a, "login", json!({"token": "one"}))
        .unwrap()
        .1
        .unwrap();
    ok(&p, &mut a, "login", json!({"token": "two"}));
    assert_eq!(
        code(&p, &mut a, "bump", json!({"revision": rev})),
        "revision_changed"
    );
}

#[test]
fn many_at_once_lose_nothing() {
    let r = Rig::new("many");
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let (p, mut a) = (r.port(), r.app());
            thread::spawn(move || {
                for _ in 0..10 {
                    // `busy` is an honest answer: nothing was done.
                    while let Err(e) = try_call(&p, &mut a, "bump", json!({})) {
                        assert_eq!(e, "busy");
                    }
                }
            })
        })
        .collect();
    threads.into_iter().for_each(|t| t.join().unwrap());
    assert_eq!(r.app().count, 40);
}

#[test]
fn a_failure_goes_back() {
    let r = Rig::new("failure");
    let p = r.port();
    let mut a = r.app().check(|d| {
        if d.count > 1 {
            Err(Fail::new("too_many", ""))
        } else {
            Ok(())
        }
    });
    ok(&p, &mut a, "bump", json!({}));
    assert_eq!(code(&p, &mut a, "half", json!({})), "broken");
    assert_eq!(a.name, "");
    assert_eq!(code(&p, &mut a, "bump", json!({})), "too_many");
    assert_eq!((a.count, r.app().count), (1, 1));
    // What failed cannot be undone; what worked can.
    assert_eq!(
        ok(&p, &mut a, "changes", json!({}))["changes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_file_that_cannot_be_read_is_left_alone() {
    let r = Rig::new("bad_file");
    let (p, mut a) = (r.port(), r.app());
    fs::write(
        r.dir.join("data.json"),
        format!("{{\"items\": \"{SECRET}\""),
    )
    .unwrap();
    let e = p
        .call(&mut a, &Caller::new(None, "test"), "bump", Map::new())
        .unwrap_err();
    assert_eq!(e.code, "bad_file");
    assert!(!e.message.contains(SECRET));
    assert!(
        fs::read_to_string(r.dir.join("data.json"))
            .unwrap()
            .contains(SECRET)
    );
    ok(&p, &mut a, "help", json!({}));
}

#[test]
fn undo_never_steps_on_something_newer() {
    let r = Rig::new("undo");
    let (p, mut a) = (r.port(), r.app());
    let (person, mut b) = (r.port(), r.app());
    let desk = person.desk().unwrap();
    ok(&p, &mut a, "rename", json!({"name": "ai"}));
    desk.change(&mut b, "add", |a| {
        a.items.push("mine".into());
        Ok(())
    })
    .unwrap();
    // It skips what the person did, and keeps it.
    assert_eq!(ok(&p, &mut a, "undo", json!({}))["not_undone"], json!([]));
    let d = r.app();
    assert_eq!((d.name.as_str(), d.items.len()), ("", 1));
    assert_eq!(code(&p, &mut a, "undo", json!({})), "nothing_to_undo");

    ok(&p, &mut a, "rename", json!({"name": "ai"}));
    desk.change(&mut b, "rename", |a| {
        a.name = "mine".into();
        Ok(())
    })
    .unwrap();
    assert_eq!(code(&p, &mut a, "undo", json!({})), "changed_since");
    assert_eq!(r.app().name, "mine");
    // An assistant cannot undo the person even by name; the person can undo anything.
    let id = desk.undo_list().unwrap().last().unwrap().id.clone();
    assert_eq!(
        code(&p, &mut a, "undo", json!({"id": id})),
        "nothing_to_undo"
    );
    desk.undo(&mut b, None).unwrap();
    assert_eq!(r.app().name, "ai");
    desk.undo(&mut b, None).unwrap();
    assert_eq!(r.app().name, "");
}

#[test]
fn secrets_stay_out_of_what_the_port_writes() {
    let r = Rig::new("secrets");
    let (p, mut a) = (r.port_with(options().history(History::Values)), r.app());
    let desk = p.desk().unwrap();
    ok(&p, &mut a, "login", json!({"token": SECRET, "name": "ann"}));
    assert_eq!(
        code(&p, &mut a, "secret_wipe", json!({"token": SECRET})),
        "needs_person"
    );
    assert_eq!(desk.requests().unwrap()[0].args["token"], "(hidden)");
    assert!(r.written().contains("ann") && !r.written().contains(SECRET));
    // Undo keeps the secret as it is, and says so.
    assert_eq!(
        ok(&p, &mut a, "undo", json!({}))["not_undone"],
        json!(["token"])
    );
    assert_eq!(
        (r.app().name.as_str(), r.app().token.as_str()),
        ("", SECRET)
    );
    ok(&p, &mut a, "login", json!({"token": "another"}));
    assert_eq!(code(&p, &mut a, "undo", json!({})), "holds_secret");
    // Another secret is another request.
    let id = desk.requests().unwrap()[0].id.clone();
    desk.accept(&id).unwrap();
    assert_eq!(
        code(&p, &mut a, "secret_wipe", json!({"token": "other"})),
        "needs_person"
    );
    ok(&p, &mut a, "secret_wipe", json!({"token": SECRET}));
}

#[test]
fn nothing_runs_without_the_person() {
    let r = Rig::new("ask");
    let (p, mut a) = (r.port(), r.app());
    let fire = |a: &mut App, v: Value| try_call(&p, a, "fire", v).err();
    assert_eq!(fire(&mut a, json!({})).as_deref(), Some("window_closed"));
    let window = r.port();
    let desk = window.desk().unwrap();
    assert_eq!(
        fire(&mut a, json!({"what": "a", "reason": "because"})).as_deref(),
        Some("needs_person")
    );
    assert_eq!(
        fire(&mut a, json!({"what": "a", "reason": "again"})).as_deref(),
        Some("needs_person")
    );
    let l = desk.requests().unwrap();
    assert_eq!(
        (l.len(), l[0].reason.as_str(), l[0].by.as_str()),
        (1, "because", "tester"),
        "asking twice is one request"
    );
    assert_eq!(r.fired.load(SeqCst), 0);

    desk.accept(&l[0].id).unwrap();
    assert_eq!(
        fire(&mut a, json!({"what": "b"})).as_deref(),
        Some("needs_person"),
        "a yes to one thing is not a yes to another"
    );
    assert_eq!(r.fired.load(SeqCst), 0);
    assert_eq!(fire(&mut a, json!({"what": "a"})), None);
    assert_eq!(
        fire(&mut a, json!({"what": "a"})).as_deref(),
        Some("needs_person"),
        "once"
    );
    assert_eq!(r.fired.load(SeqCst), 1);
    assert_eq!(a.name, "", "what it did to the state is dropped");

    for q in desk.requests().unwrap() {
        desk.reject(&q.id).unwrap();
    }
    assert_eq!(
        fire(&mut a, json!({"what": "a"})).as_deref(),
        Some("rejected_by_person")
    );
    assert_eq!(desk.accept("no such id").unwrap_err().code, "stale_request");
}

#[test]
fn a_yes_dies_with_the_window_and_with_time() {
    let r = Rig::new("expiry");
    let (p, mut a) = (
        r.port_with(options().permission_lasts(Duration::from_secs(1))),
        r.app(),
    );
    let desk = p.desk().unwrap();
    assert_eq!(p.desk().err().unwrap().code, "window_open");
    code(&p, &mut a, "wipe", json!({}));
    desk.accept(&desk.requests().unwrap()[0].id).unwrap();
    drop(desk);
    assert_eq!(code(&p, &mut a, "wipe", json!({})), "window_closed");
    let desk = p.desk().unwrap();
    assert_eq!(
        code(&p, &mut a, "wipe", json!({})),
        "needs_person",
        "the old yes is gone"
    );
    desk.accept(&desk.requests().unwrap()[0].id).unwrap();
    thread::sleep(Duration::from_millis(2100));
    assert_eq!(code(&p, &mut a, "wipe", json!({})), "needs_person");
}

#[test]
fn a_yes_that_failed_can_be_used_but_a_change_under_it_asks_again() {
    let r = Rig::new("content");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    assert_eq!(code(&p, &mut a, "maybe", json!({"n": 50})), "too_big");
    desk.accept(&desk.requests().unwrap()[0].id).unwrap();
    assert_eq!(code(&p, &mut a, "maybe", json!({"n": 51})), "too_big");
    ok(&p, &mut a, "maybe", json!({"n": 50}));
    assert_eq!(r.app().count, 50);
    assert_eq!(
        code(&p, &mut a, "maybe", json!({"n": 50})),
        "too_big",
        "once"
    );
    ok(&p, &mut a, "maybe", json!({"n": 5}));
}

/// The window shows one request at a time, in the same place.
#[test]
fn a_double_click_does_not_accept_the_next_request() {
    let r = Rig::new("double");
    let pause = Duration::from_millis(300);
    let (p, mut a) = (r.port_with(Options::new().yes_after(pause)), r.app());
    let desk = p.desk().unwrap();
    for n in [60, 70] {
        assert_eq!(code(&p, &mut a, "maybe", json!({"n": n})), "too_big");
    }
    let next = || {
        let l = desk.requests().unwrap();
        l.into_iter().find(|r| r.answer == Answer::Pending)
    };
    let soon = |id: &str| {
        assert!(!desk.can_accept(id));
        assert_eq!(desk.accept(id).unwrap_err().code, "too_soon");
    };
    let first = next().unwrap();
    // It appeared under the pointer.
    soon(&first.id);
    std::thread::sleep(pause);
    assert!(desk.can_accept(&first.id));
    desk.accept(&first.id).unwrap();
    // The second click on the same button changes nothing.
    let given = fs::read(r.dir.join("port/requests.json")).unwrap();
    desk.accept(&first.id).unwrap();
    // Both were on the list all the time, but this one only gets its turn now.
    let second = next().unwrap();
    soon(&second.id);
    assert_eq!(fs::read(r.dir.join("port/requests.json")).unwrap(), given);
    assert_eq!(next().unwrap().id, second.id);
    assert_eq!(code(&p, &mut a, "maybe", json!({"n": 70})), "too_big");
    std::thread::sleep(pause);
    assert!(desk.can_accept(&second.id));

    // The first one is used by its assistant, so what is on the screen moves.
    ok(&p, &mut a, "maybe", json!({"n": 60}));
    next();
    soon(&second.id);
    std::thread::sleep(pause);
    // A new one comes.
    assert_eq!(code(&p, &mut a, "maybe", json!({"n": 80})), "too_big");
    next();
    soon(&second.id);
    // A no always counts. It can be changed to a yes, with the same pause.
    desk.reject(&second.id).unwrap();
    std::thread::sleep(pause);
    desk.accept(&second.id).unwrap();
    ok(&p, &mut a, "maybe", json!({"n": 70}));
    assert_eq!(desk.accept("no such id").unwrap_err().code, "stale_request");
}

/// Everything that moves what is on the screen starts the pause again.
#[test]
fn what_moves_the_requests_starts_the_pause_again() {
    let r = Rig::new("moves");
    let pause = Duration::from_millis(300);
    let (p, mut a) = (r.port_with(Options::new().yes_after(pause)), r.app());
    let desk = p.desk().unwrap();
    assert_eq!(code(&p, &mut a, "maybe", json!({"n": 60})), "too_big");
    assert_eq!(code(&p, &mut a, "wipe", json!({})), "needs_person");
    let l = desk.requests().unwrap();
    let ready = || {
        std::thread::sleep(pause);
        assert!(desk.can_accept(&l[1].id));
    };
    ready();
    // Another name in the first one, which takes one more line.
    let other = Caller::new(Some("somebody else"), "test");
    let again = p.call(&mut a, &other, "maybe", args(json!({"n": 60})));
    assert_eq!(again.unwrap_err().code, "too_big");
    assert_eq!(desk.requests().unwrap()[0].asked_by().len(), 2);
    assert!(!desk.can_accept(&l[1].id));
    ready();
    // The window may hide the first one from now on. Not even drawing is needed.
    desk.block("maybe", None).unwrap();
    assert_eq!(desk.accept(&l[1].id).unwrap_err().code, "too_soon");
    desk.requests().unwrap();
    ready();
    desk.accept(&l[1].id).unwrap();
}

/// What is pressed while the window waits for somebody else is done later, one after another.
#[test]
fn clicks_that_wait_do_not_accept_the_next_request() {
    let r = Rig::new("clicks_wait");
    let pause = Duration::from_millis(300);
    let (p, mut a) = (r.port_with(Options::new().yes_after(pause)), r.app());
    let desk = p.desk().unwrap();
    for n in [60, 70] {
        assert_eq!(code(&p, &mut a, "maybe", json!({"n": n})), "too_big");
    }
    let l = desk.requests().unwrap();
    std::thread::sleep(pause);
    let slow: Port<App> = Port::new("test", "1", r.dir.join("port"))
        .options(options())
        .action(change("slow", "").run(|a: &mut App, _| {
            a.name = "slow".into();
            std::thread::sleep(Duration::from_millis(900));
            Ok(json!({}))
        }))
        .build()
        .unwrap();
    let mut other = r.app();
    let busy = std::thread::spawn(move || ok(&slow, &mut other, "slow", json!({})));
    std::thread::sleep(Duration::from_millis(200));
    let start = std::time::Instant::now();
    desk.accept(&l[0].id).unwrap();
    assert!(start.elapsed() > pause, "it waited for the other one");
    desk.requests().unwrap();
    assert_eq!(desk.accept(&l[1].id).unwrap_err().code, "too_soon");
    busy.join().unwrap();
}

/// A yes that runs out leaves the list, and the rest moves.
#[test]
fn a_yes_that_runs_out_starts_the_pause_again() {
    let r = Rig::new("runs_out");
    let pause = Duration::from_millis(300);
    let o = Options::new()
        .yes_after(pause)
        .permission_lasts(Duration::from_secs(1));
    let (p, mut a) = (r.port_with(o), r.app());
    let desk = p.desk().unwrap();
    for n in [60, 70] {
        assert_eq!(code(&p, &mut a, "maybe", json!({"n": n})), "too_big");
    }
    let l = desk.requests().unwrap();
    std::thread::sleep(pause);
    desk.accept(&l[0].id).unwrap();
    std::thread::sleep(Duration::from_millis(2100));
    assert_eq!(desk.requests().unwrap().len(), 1);
    assert_eq!(desk.accept(&l[1].id).unwrap_err().code, "too_soon");
}

#[test]
fn what_cannot_be_done_is_refused_before_asking() {
    let r = Rig::new("impossible");
    let rule = |who: &Caller| match who.name() {
        Some("reader") => Access::ReadOnly,
        _ => Access::All,
    };
    let looked = Arc::new(AtomicUsize::new(0));
    let count = looked.clone();
    let p: Port<App> = Port::new("t", "1", r.dir.join("port"))
        .options(options().access(rule))
        .action(
            ask("drop", "")
                .arg(Arg::text("item").required())
                .request(move |a: &App, c| {
                    count.fetch_add(1, SeqCst);
                    let item = c.text("item")?;
                    if !a.items.iter().any(|i| i == item) {
                        return Err(Fail::new("no_such_item", "It is not there."));
                    }
                    Ok(Request::new(format!("Drop it. {}", c.reason())))
                })
                .run(|a: &mut App, c| {
                    let item = c.text("item")?;
                    a.items.retain(|i| i != item);
                    Ok(json!(c.reason()))
                }),
        )
        .build()
        .unwrap();
    let (desk, mut a) = (p.desk().unwrap(), r.app());
    let set = |a: &mut App, l: &[&str]| {
        desk.change(a, "set", |a| {
            a.items = l.iter().map(|i| i.to_string()).collect();
            Ok(())
        })
        .unwrap();
    };
    set(&mut a, &["x"]);
    assert_eq!(
        code(&p, &mut a, "drop", json!({"item": "y"})),
        "no_such_item"
    );
    assert!(desk.requests().unwrap().is_empty());

    // Whoever may not do it does not get to look either.
    let before = looked.load(SeqCst);
    for who in [
        Caller::new(Some("reader"), "test"),
        Caller::new(Some("ai"), "test").read_only(true),
    ] {
        assert!(
            p.call(&mut a, &who, "drop", args(json!({"item": "x"})))
                .is_err()
        );
    }
    assert_eq!(looked.load(SeqCst), before);

    // A yes is not used up by what became impossible, and it is looked at again.
    let why = json!({"item": "x", "reason": "old\u{202e}"});
    assert_eq!(code(&p, &mut a, "drop", why.clone()), "needs_person");
    let q = desk.requests().unwrap().remove(0);
    assert!(q.summary.starts_with("Drop it. old") && !q.summary.contains('\u{202e}'));
    desk.accept(&q.id).unwrap();
    set(&mut a, &[]);
    assert_eq!(code(&p, &mut a, "drop", why.clone()), "no_such_item");
    set(&mut a, &["x"]);
    ok(&p, &mut a, "drop", why.clone());
    assert_eq!(code(&p, &mut a, "drop", why), "no_such_item");
}

/// A small change made another request, so a no was only for that exact one.
#[test]
fn a_no_to_everything_like_that() {
    let r = Rig::new("blocked");
    let p: Port<App> = Port::new("t", "1", r.dir.join("port"))
        .options(options().max_requests(2))
        .action(
            ask("use", "")
                .arg(Arg::text("name").required())
                .arg(Arg::integer("n"))
                .request(|_: &App, c| {
                    let name = c.text("name")?.to_lowercase();
                    Ok(Request::new("Use it").topic(name))
                })
                .run(|a: &mut App, c| {
                    a.name = c.text("name")?.into();
                    Ok(json!({}))
                }),
        )
        .action(change("bump", "").run(|a: &mut App, _| {
            a.count += 1;
            Ok(json!({}))
        }))
        .build()
        .unwrap();
    let (mut a, file) = (r.app(), r.dir.join("port/requests.json"));
    let desk = p.desk().unwrap();
    let go =
        |a: &mut App, name: &str, n: u64| code_or_ok(&p, a, "use", json!({"name": name, "n": n}));
    let id = |n: usize| desk.requests().unwrap()[n].id.clone();

    // One by one, another number is another request.
    assert_eq!(go(&mut a, "night", 1), "needs_person");
    desk.reject(&id(0)).unwrap();
    assert_eq!(go(&mut a, "night", 1), "rejected_by_person");
    assert_eq!(go(&mut a, "night", 2), "needs_person");
    desk.accept(&id(1)).unwrap();

    // It takes back the yes, and stays for whatever comes.
    let q = desk.requests().unwrap().remove(1);
    assert_eq!(q.topic.as_deref(), Some("night"));
    desk.block(&q.action, q.topic.as_deref()).unwrap();
    desk.block(&q.action, q.topic.as_deref()).unwrap();
    for n in 1..6 {
        assert_eq!(go(&mut a, "Night", n), "rejected_by_person");
        assert_eq!(go(&mut a, "night", n), "rejected_by_person");
    }
    assert_eq!(desk.requests().unwrap().len(), 2, "it is not a request");
    assert_eq!(desk.accept(&q.id).unwrap_err().code, "blocked");
    let b = desk.blocked().unwrap();
    assert_eq!((b.len(), b[0].action.as_str()), (1, "use"));
    assert_eq!(desk.accept(&b[0].id).unwrap_err().code, "stale_request");
    // Whatever reads the file finds only a no.
    let l: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert!(
        l.as_array()
            .unwrap()
            .iter()
            .all(|r| r["answer"] == "rejected")
    );

    // The rest goes on, and it takes no place among those that wait.
    ok(&p, &mut a, "bump", json!({}));
    assert_eq!(go(&mut a, "day", 1), "needs_person");
    assert_eq!(go(&mut a, "dusk", 1), "needs_person");
    assert_eq!(go(&mut a, "dawn", 1), "too_many_requests");
    assert_eq!(go(&mut a, "night", 9), "rejected_by_person");

    // Taking it back only lets them ask. What was refused by itself stays refused.
    desk.unblock(&b[0].id).unwrap();
    assert_eq!(desk.unblock(&b[0].id).unwrap_err().code, "no_such_block");
    for r in desk.requests().unwrap() {
        if r.answer == Answer::Pending {
            desk.reject(&r.id).unwrap();
        }
    }
    assert_eq!(go(&mut a, "night", 1), "rejected_by_person");
    assert_eq!(go(&mut a, "night", 2), "needs_person");

    // The whole action, whatever the topic. An assistant has no way to see it as anything but a no.
    desk.block("use", None).unwrap();
    assert_eq!(go(&mut a, "new", 1), "rejected_by_person");
    for name in ["block", "unblock", "blocked"] {
        assert_eq!(code(&p, &mut a, name, json!({})), "unknown_action");
    }
    for name in ["nothing", "status"] {
        assert_eq!(desk.block(name, None).unwrap_err().code, "unknown_action");
    }
    // It ends with the window.
    drop(desk);
    let desk = p.desk().unwrap();
    assert!(desk.blocked().unwrap().is_empty());
    assert_eq!(go(&mut a, "new", 1), "needs_person");
}
fn code_or_ok(p: &Port<App>, a: &mut App, action: &str, v: Value) -> String {
    match try_call(p, a, action, v) {
        Ok(_) => "ok".into(),
        Err(e) => e,
    }
}

/// An undo asks with the action that it undoes as its topic, so the person can refuse only that.
#[test]
fn a_no_to_undoing_is_only_about_that() {
    let r = Rig::new("blocked_undo");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    ok(&p, &mut a, "add", json!({"item": "x"}));
    assert_eq!(code(&p, &mut a, "wipe", json!({})), "needs_person");
    yes(&desk);
    ok(&p, &mut a, "wipe", json!({}));
    desk.block("undo", Some("wipe")).unwrap();
    assert_eq!(code(&p, &mut a, "undo", json!({})), "rejected_by_person");
    assert!(desk.requests().unwrap().is_empty());
    // The person can always do it.
    desk.undo(&mut a, None).unwrap();
    assert_eq!(a.items, ["x"]);
}

#[test]
fn there_is_a_limit_of_requests() {
    let r = Rig::new("limit");
    let (p, mut a) = (r.port_with(options().max_requests(2)), r.app());
    let _desk = p.desk().unwrap();
    for (n, want) in [
        ("1", "needs_person"),
        ("2", "needs_person"),
        ("3", "too_many_requests"),
        ("1", "needs_person"),
    ] {
        assert_eq!(code(&p, &mut a, "fire", json!({"what": n})), want);
    }
}

#[test]
fn limits_by_name_and_read_only() {
    let r = Rig::new("access");
    let rule = |who: &Caller| match who.name() {
        Some("all") => Access::All,
        Some("reader") => Access::ReadOnly,
        Some("bumper") => Access::Only(vec!["bump".into()]),
        _ => Access::Nothing,
    };
    let (p, mut a) = (r.port_with(options().access(rule)), r.app());
    let mut go = |who: Caller, action: &str| {
        p.call(&mut a, &who, action, Map::new())
            .err()
            .map(|e| e.code.into_owned())
    };
    let who = |n| Caller::new(Some(n), "test");
    let no = Some("not_allowed".to_owned());
    assert_eq!(go(who("all"), "bump"), None);
    assert_eq!(
        (
            go(who("reader"), "show"),
            go(who("reader"), "bump"),
            go(who("reader"), "undo")
        ),
        (None, no.clone(), no.clone())
    );
    assert_eq!(
        (
            go(who("bumper"), "bump"),
            go(who("bumper"), "status"),
            go(who("bumper"), "show")
        ),
        (None, None, no.clone())
    );
    assert_eq!(
        (go(who("x"), "help"), go(Caller::new(None, "test"), "help")),
        (no.clone(), no)
    );
    assert_eq!(
        go(who("all").read_only(true), "bump").as_deref(),
        Some("read_only_connection")
    );
    assert_eq!(go(who("all").read_only(true), "show"), None);
}

#[test]
fn the_app_can_say_not_now() {
    let r = Rig::new("not_now");
    let p = r.port();
    let mut a = r
        .app()
        .can_change(|_| Err(Fail::new("job_running", "Later.")))
        .status(|d| Status::live().data(json!(d.count)));
    assert_eq!(code(&p, &mut a, "bump", json!({})), "job_running");
    let s = ok(&p, &mut a, "status", json!({}));
    assert_eq!(
        (
            &s["phase"],
            &s["can_now"]["change"],
            &s["cannot_change_because"]["code"]
        ),
        (&json!("live"), &json!(false), &json!("job_running"))
    );
    assert_eq!(s["window_open"], false);
    // It is about assistants, not about the person.
    p.desk()
        .unwrap()
        .change(&mut a, "bump", |a| {
            a.count = 7;
            Ok(())
        })
        .unwrap();
    assert_eq!(r.app().count, 7);
}

#[test]
fn the_window_sees_what_happened() {
    let r = Rig::new("window");
    let (p, mut a) = (r.port(), r.app());
    let (desk, mut mark) = (p.desk().unwrap(), Mark::default());
    assert!(desk.changed_since(&mut mark) && !desk.changed_since(&mut mark));
    ok(&p, &mut a, "rename", json!({"name": SECRET}));
    assert!(desk.changed_since(&mut mark));
    ok(&p, &mut a, "show", json!({}));
    ok(&p, &mut a, "show", json!({}));
    code(&p, &mut a, "bump", json!({"zzz": 1}));
    let l = desk.activity().unwrap();
    let l: Vec<_> = l
        .iter()
        .map(|x| (x.action.as_str(), x.times, x.error.as_deref()))
        .collect();
    assert_eq!(
        l,
        [
            ("rename", 1, None),
            ("show", 2, None),
            ("bump", 1, Some("unknown_argument"))
        ]
    );
    let h = desk.history(9).unwrap();
    assert_eq!(
        (h.len(), h[0].by.as_str(), h[0].person, h[0].fields.clone()),
        (1, "tester", false, vec!["name".to_owned()])
    );
    assert!(
        h[0].values.is_none()
            && !fs::read_to_string(r.dir.join("port/history.jsonl"))
                .unwrap()
                .contains(SECRET),
        "names, not values"
    );

    assert!(desk.connections().unwrap().is_empty());
    let mut s = p.session(true);
    s.handle(&mut a, &modern("server/discover", json!({})))
        .unwrap();
    let c = desk.connections().unwrap();
    assert_eq!(
        (c.len(), c[0].name.as_deref(), c[0].read_only),
        (1, Some("tester"), true)
    );
    drop(s);
    assert!(desk.connections().unwrap().is_empty());
    // What a program that was cut leaves behind does not count.
    fs::write(
        r.dir.join("port/connections/dead.json"),
        r#"{"name":"ghost","read_only":false,"since":1}"#,
    )
    .unwrap();
    assert!(desk.connections().unwrap().is_empty());
}

fn modern(method: &str, params: Value) -> String {
    let mut p = params;
    p["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": {"name": "tester", "version": "1"},
    });
    json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": p}).to_string()
}
fn parsed(s: Option<String>) -> Value {
    asobu_ia_port::serde_json::from_str(&s.expect("an answer")).unwrap()
}

#[test]
fn mcp_without_a_greeting() {
    let r = Rig::new("mcp_modern");
    let (p, mut a) = (r.port(), r.app());
    let mut s = p.session(false);
    let d = parsed(s.handle(&mut a, &modern("server/discover", json!({}))));
    let d = &d["result"];
    assert_eq!(
        (&d["supportedVersions"], &d["resultType"], &d["cacheScope"]),
        (
            &json!(["2026-07-28"]),
            &json!("complete"),
            &json!("private")
        )
    );
    assert_eq!(
        d["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "test"
    );
    let l = parsed(s.handle(&mut a, &modern("tools/list", json!({}))));
    let names: Vec<&str> = l["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"add") && names.contains(&"undo") && !names.contains(&"sell"));
    assert!(l["result"]["ttlMs"].is_u64());
    let c = parsed(s.handle(
        &mut a,
        &modern(
            "tools/call",
            json!({"name": "add", "arguments": {"item": "é"}}),
        ),
    ));
    let c = &c["result"];
    assert_eq!(
        (
            &c["isError"],
            &c["structuredContent"]["ok"],
            &c["resultType"]
        ),
        (&json!(false), &json!(true), &json!("complete"))
    );
    let text: Value =
        asobu_ia_port::serde_json::from_str(c["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(text, c["structuredContent"]);
    let e = parsed(s.handle(
        &mut a,
        &modern("tools/call", json!({"name": "add", "arguments": {}})),
    ));
    assert_eq!(
        (
            &e["result"]["isError"],
            &e["result"]["structuredContent"]["error"]["code"]
        ),
        (&json!(true), &json!("missing_argument"))
    );

    let bad = |s: &mut asobu_ia_port::Session<App>, a: &mut App, m: &str| {
        parsed(s.handle(a, m))["error"].clone()
    };
    assert_eq!(
        bad(
            &mut s,
            &mut a,
            &modern("tools/call", json!({"name": "zzz"}))
        )["code"],
        -32602
    );
    assert_eq!(
        bad(&mut s, &mut a, &modern("ping", json!({})))["code"],
        -32601
    );
    assert_eq!(
        bad(
            &mut s,
            &mut a,
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#
        )["code"],
        -32602
    );
    assert_eq!(bad(&mut s, &mut a, "{")["code"], -32700);
    assert_eq!(bad(&mut s, &mut a, "[]")["code"], -32600);
    let old = modern("tools/list", json!({})).replace("2026-07-28", "2099-01-01");
    let e = bad(&mut s, &mut a, &old);
    assert_eq!(
        (&e["code"], &e["data"]),
        (
            &json!(-32022),
            &json!({"supported": ["2026-07-28"], "requested": "2099-01-01"})
        )
    );
    let none = modern("tools/list", json!({})).replace("clientCapabilities", "other");
    assert_eq!(bad(&mut s, &mut a, &none)["code"], -32602);
    assert_eq!(
        s.handle(
            &mut a,
            r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}"#
        ),
        None
    );
}

#[test]
fn mcp_with_a_greeting() {
    let r = Rig::new("mcp_legacy");
    let (p, mut a) = (r.port(), r.app());
    let mut s = p.session(true);
    let hello = |v: &str| {
        json!({"jsonrpc": "2.0", "id": "a", "method": "initialize", "params": {"protocolVersion": v, "capabilities": {}, "clientInfo": {"name": "old", "version": "1"}}}).to_string()
    };
    for (asked, given) in [("2025-06-18", "2025-06-18"), ("1999-01-01", "2025-11-25")] {
        let v = parsed(s.handle(&mut a, &hello(asked)));
        assert_eq!(
            (&v["id"], &v["result"]["protocolVersion"]),
            (&json!("a"), &json!(given))
        );
    }
    assert_eq!(
        s.handle(
            &mut a,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
        ),
        None
    );
    let mut ask = |m: &str, params: Value| {
        parsed(s.handle(
            &mut a,
            &json!({"jsonrpc": "2.0", "id": 2, "method": m, "params": params}).to_string(),
        ))
    };
    assert_eq!(ask("ping", json!({}))["result"], json!({}));
    let l = ask("tools/list", json!({}));
    assert!(l["result"].get("resultType").is_none());
    assert!(
        l["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["annotations"]["readOnlyHint"] == true),
        "a short list when it can only read"
    );
    let v = ask("tools/call", json!({"name": "bump"}));
    assert_eq!(
        v["result"]["structuredContent"]["error"]["code"],
        "read_only_connection"
    );
    assert_eq!(p.desk().unwrap().activity().unwrap()[0].by, "old");
}

#[test]
fn mcp_over_a_stream() {
    let r = Rig::new("mcp_stream");
    let (p, mut a) = (r.port_with(options().max_message(600)), r.app());
    let input = format!(
        "{}\r\n\n{}\n{}",
        modern("tools/call", json!({"name": "bump"})),
        "x".repeat(5000),
        modern("tools/call", json!({"name": "bump"}))
    );
    let mut out = Vec::new();
    p.mcp(&mut a, false, input.as_bytes(), &mut out).unwrap();
    let out = String::from_utf8(out).unwrap();
    let l: Vec<Value> = out
        .lines()
        .map(|l| asobu_ia_port::serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(l.len(), 3);
    assert_eq!(
        (
            &l[1]["error"]["code"],
            &l[2]["result"]["structuredContent"]["data"]
        ),
        (&json!(-32600), &json!(2))
    );
}

#[test]
fn the_command_line() {
    let r = Rig::new("cli");
    let (p, mut a) = (r.port(), r.app());
    let mut run = |args: &[&str]| {
        let mut out = Vec::new();
        let worked = p
            .cli(&mut a, args.iter().map(|s| s.to_string()), &mut out)
            .unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(
            text.is_ascii() && text.lines().count() == 1 && !text.contains(SECRET),
            "{text}"
        );
        let v: Value = asobu_ia_port::serde_json::from_str(&text).unwrap();
        assert_eq!(v["ok"], worked);
        v
    };
    assert!(run(&[])["data"]["actions"].is_array());
    assert_eq!(run(&["--name", "me", "add", "item=naïve=1"])["ok"], true);
    assert_eq!(run(&["show"])["data"]["items"], json!(["naïve=1"]));
    assert_eq!(run(&["maybe", "n=4"])["ok"], true);
    assert_eq!(run(&["maybe", "--json", r#"{"n": 3}"#])["ok"], true);
    // The way of most programs works too.
    assert_eq!(run(&["add", "--item", "two words"])["ok"], true);
    assert_eq!(
        run(&["add", "--item=--x", "--reason", "just because"])["ok"],
        true
    );
    assert_eq!(run(&["maybe", "--n", "-5"])["ok"], true);
    // With `=` inside, and an argument called like an option.
    assert_eq!(run(&["rename", "name=item=x"])["ok"], true);
    assert_eq!(run(&["show"])["data"]["name"], "item=x");
    assert_eq!(run(&["rename", "name="])["ok"], true);
    assert_eq!(
        run(&["show"])["data"]["items"],
        json!(["naïve=1", "two words", "--x"])
    );
    assert_eq!(
        run(&["add", "--what", "x"])["error"]["code"],
        "unknown_argument"
    );
    assert_eq!(
        run(&["none", "--what", "x"])["error"]["code"],
        "unknown_action"
    );
    for bad in [
        &["maybe", "n=four"][..],
        &["maybe", "4"],
        &["maybe", "n=1", "n=2"],
        &["maybe", "--json", "[]"],
        &["--what"],
        &["maybe", "--n"],
        &["maybe", "--n", "1", "--n", "2"],
        &["maybe", "--n", "--reason", "x"],
        // `rename` has an argument called `name`, but this could also be who is calling.
        &["rename", "--name", "me"],
        &["rename", "--name=me"],
        &["bump", "--read-only=true"],
        &["login", "token=x", "--name=me"],
        &["maybe", "n=1", "--json={}"],
        // The empty value that a shell dropped.
        &["login", "--token", "name=x"],
        &["add", "--reason", "item=x"],
        &["bump", "--read-only"],
        &["maybe", "n=1", "--json", "{}"],
        &["login", SECRET],
    ] {
        assert_eq!(run(bad)["error"]["code"], "invalid_argument", "{bad:?}");
    }
    assert_eq!(
        run(&["--read-only", "bump"])["error"]["code"],
        "read_only_connection"
    );
    // What is left of an object in a shell that takes the quotes away.
    let v = run(&["maybe", "--json", "{n:3}"])["error"]["message"].to_string();
    assert!(v.contains("pipe the object into `--json -`"), "{v}");
    let v = run(&["show"])["data"].take();
    assert_eq!(
        (&v["name"], &v["count"]),
        (&json!(""), &json!(-5i64 as u64))
    );
    let help = run(&["help"])["data"]["command_line"].to_string();
    assert!(
        help.contains("--json -") && help.contains("ai ACTION"),
        "{help}"
    );
}

/// A state written by hand that is cut at the worst moments.
struct Fragile {
    disk: PathBuf,
    n: u64,
    fail: bool,
}
impl State for Fragile {
    type Before = u64;
    fn before(&self) -> u64 {
        self.n
    }
    fn rollback(&mut self, b: u64) {
        self.n = b;
    }
    fn reload(&mut self) -> Result<(), Fail> {
        self.n = fs::read_to_string(&self.disk)
            .ok()
            .and_then(|t| t.parse().ok())
            .unwrap_or(0);
        Ok(())
    }
    fn save(&mut self) -> Result<(), Fail> {
        if self.fail {
            return Err(Fail::new("disk_full", ""));
        }
        Ok(fs::write(&self.disk, self.n.to_string())?)
    }
    fn snapshot(&self) -> Option<Value> {
        Some(json!({"n": self.n}))
    }
    fn restore(&mut self, v: Value) -> Result<(), Fail> {
        self.n = v["n"].as_u64().unwrap();
        Ok(())
    }
    fn revision(&self) -> Option<asobu_ia_port::Revision> {
        Some(asobu_ia_port::Revision::Number(self.n))
    }
}

#[test]
fn cut_while_saving() {
    let r = Rig::new("cut");
    let p = Port::new("t", "1", r.dir.join("port"))
        .options(options())
        .action(change("up", "").run(|s: &mut Fragile, _: &Call<'_>| {
            s.n += 1;
            Ok(json!({}))
        }))
        .action(ask("jump", "").run(|s: &mut Fragile, _| {
            s.n += 100;
            Ok(json!({}))
        }))
        .build()
        .unwrap();
    let mut s = Fragile {
        disk: r.dir.join("n"),
        n: 0,
        fail: false,
    };
    let go = |s: &mut Fragile, a: &str, v: Value| {
        p.call(s, &Caller::new(None, "test"), a, args(v))
            .map(|d| d.data)
            .map_err(|e| e.code.into_owned())
    };
    go(&mut s, "up", json!({"revision": 0})).unwrap();
    // The command line sends numbers as text.
    go(&mut s, "up", json!({"revision": "1"})).unwrap();
    s.fail = true;
    assert_eq!(go(&mut s, "up", json!({})), Err("disk_full".into()));
    s.fail = false;

    // As if it had been cut between the note and the save: the note is still there.
    let undo = r.dir.join("port/undo.json");
    let mut l: Vec<Value> =
        asobu_ia_port::serde_json::from_str(&fs::read_to_string(&undo).unwrap()).unwrap();
    assert_eq!(l.len(), 2, "a failed save leaves no note");
    let mut ghost = l[1].clone();
    ghost["id"] = "ghost".into();
    ghost["fields"] = json!([{"path": ["n"], "before": 2, "after": 3}]);
    l.push(ghost);
    fs::write(&undo, json!(l).to_string()).unwrap();
    go(&mut s, "undo", json!({})).unwrap();
    assert_eq!(s.n, 1, "it undid what really happened");

    // A yes is spent before saving, so a cut never makes it good for two.
    let desk = p.desk().unwrap();
    assert_eq!(go(&mut s, "jump", json!({})), Err("needs_person".into()));
    desk.accept(&desk.requests().unwrap()[0].id).unwrap();
    s.fail = true;
    assert_eq!(go(&mut s, "jump", json!({})), Err("disk_full".into()));
    s.fail = false;
    assert_eq!(go(&mut s, "jump", json!({})), Err("needs_person".into()));
}

/// Puts a yes on the only request that is waiting.
fn yes(desk: &asobu_ia_port::Desk<App>) {
    let l = desk.requests().unwrap();
    let mut l = l.iter().filter(|r| r.answer == Answer::Pending);
    desk.accept(&l.next().expect("a request").id).unwrap();
    assert!(l.next().is_none());
}

#[test]
fn a_secret_argument_is_hidden_even_if_the_field_is_not_marked() {
    let r = Rig::new("secret_argument");
    let p = r.port_with(options().history(History::Values));
    let mut a = Saved::open(r.dir.join("data.json"), Data::default()).unwrap();
    ok(&p, &mut a, "login", json!({"token": SECRET, "name": "ann"}));
    assert_eq!(r.app().token, SECRET);
    assert!(r.written().contains("ann") && !r.written().contains(SECRET));
}

#[test]
fn undo_is_not_a_way_around_the_person() {
    let r = Rig::new("undo_ask");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    code(&p, &mut a, "maybe", json!({"n": 50}));
    yes(&desk);
    ok(&p, &mut a, "maybe", json!({"n": 50}));
    ok(&p, &mut a, "maybe", json!({"n": 5}));
    // Going back to 50 needs a new yes, and so does undoing what they accepted.
    assert_eq!(code(&p, &mut a, "undo", json!({})), "needs_person");
    assert_eq!(r.app().count, 5);
    yes(&desk);
    ok(&p, &mut a, "undo", json!({}));
    assert_eq!(r.app().count, 50);
    assert_eq!(code(&p, &mut a, "undo", json!({})), "needs_person");
    // What has nothing to do with it stays free, and the person needs no permission.
    ok(&p, &mut a, "rename", json!({"name": "x"}));
    ok(&p, &mut a, "undo", json!({}));
    desk.undo(&mut a, None).unwrap();
    assert_eq!(r.app().count, 0);
}

/// What the names in the state mean can change after the yes, and the rules may not let it go back.
#[test]
fn undo_shows_what_it_means_and_asks_only_for_what_can_be_done() {
    #[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
    struct Profiles {
        active: String,
        speed: std::collections::BTreeMap<String, u64>,
        token: String,
    }
    let r = Rig::new("undo_means");
    let file = r.dir.join("profiles.json");
    let first = Profiles {
        active: "slow".into(),
        speed: [("slow".into(), 1), ("fast".into(), 9)].into(),
        token: SECRET.into(),
    };
    let mut a = Saved::open(&file, first)
        .unwrap()
        .secret("token")
        .check(|s| match s.speed.get(&s.active) {
            Some(n) if *n < 50 => Ok(()),
            Some(66) => panic!("on purpose"),
            _ => Err(Fail::new("bad_speed", "Too fast.")),
        })
        .undo_details(|now, then| {
            assert_ne!(then.speed.get(&then.active), Some(&33), "on purpose");
            json!([now.speed.get(&now.active), then.speed.get(&then.active)])
        });
    let p: Port<Saved<Profiles>> = Port::new("t", "1", r.dir.join("port"))
        .options(options())
        .action(ask("use", "").arg(Arg::text("name").required()).run(
            |a: &mut Saved<Profiles>, c| {
                a.active = c.text("name")?.into();
                Ok(json!({}))
            },
        ))
        .build()
        .unwrap();
    let desk = p.desk().unwrap();
    let who = Caller::new(Some("ai"), "test");
    let go = |a: &mut Saved<Profiles>, n: &str, v: Value| {
        p.call(a, &who, n, args(v))
            .map(|_| ())
            .map_err(|e| e.code.into_owned())
    };
    let asked = Err("needs_person".to_string());
    let last = || desk.requests().unwrap().pop().unwrap();
    assert_eq!(go(&mut a, "use", json!({"name": "fast"})), asked);
    desk.accept(&last().id).unwrap();
    go(&mut a, "use", json!({"name": "fast"})).unwrap();
    let set = |a: &mut Saved<Profiles>, n: u64| {
        desk.change(a, "edit", |a| {
            a.speed.insert("slow".into(), n);
            Ok(())
        })
        .unwrap();
    };

    // The person cannot be asked for what will not be done.
    set(&mut a, 90);
    assert_eq!(go(&mut a, "undo", json!({})), Err("bad_speed".into()));
    assert!(desk.requests().unwrap().is_empty());
    assert_eq!(a.active, "fast");

    set(&mut a, 5);
    assert_eq!(go(&mut a, "undo", json!({})), asked);
    assert_eq!(a.active, "fast", "asking changes nothing");
    let q = last();
    assert_eq!(q.details["means"], json!([9, 5]));
    assert_eq!(
        q.details["fields"],
        json!([{"field": "active", "now": "fast", "back_to": "slow"}])
    );
    assert_eq!(
        q.text(),
        "Undo `use`\n- `active` goes back to \"slow\". It is now \"fast\"\n- The app adds: [9,5]"
    );
    desk.accept(&q.id).unwrap();

    // The same name means something else now, so that yes is not good for it.
    set(&mut a, 7);
    assert_eq!(go(&mut a, "undo", json!({})), asked);
    let q = last();
    assert_eq!(q.details["means"], json!([9, 7]));

    // Breaking down in the middle, in the rules or in what it means, leaves everything as it was.
    for n in [66, 33] {
        set(&mut a, n);
        let before = fs::read(&file).unwrap();
        let broke = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = go(&mut a, "undo", json!({}));
        }));
        assert!(broke.is_err() && a.active == "fast");
        assert_eq!(fs::read(&file).unwrap(), before);
        assert_eq!(desk.requests().unwrap().len(), 2);
    }

    set(&mut a, 7);
    desk.accept(&q.id).unwrap();
    go(&mut a, "undo", json!({})).unwrap();
    assert_eq!(a.active, "slow");
}

/// Each thing has its own line, and no text can pass for another one.
#[test]
fn what_the_person_reads_has_one_line_for_each_thing() {
    let r = Rig::new("lines");
    let shown = |details: Value| {
        let p: Port<App> = Port::new("t", "1", r.dir.join("port"))
            .action(
                ask("go", "")
                    .request(move |_: &App, _| Request::new("Go").details(details.clone()))
                    .run(|_, _| Ok(json!({}))),
            )
            .build()
            .unwrap();
        let desk = p.desk().unwrap();
        assert_eq!(code(&p, &mut r.app(), "go", json!({})), "needs_person");
        desk.requests().unwrap().remove(0).text()
    };
    assert_eq!(shown(json!(["a\n- b", "c"])), "Go\n- \"a\\n- b\"\n- \"c\"");
    let v = json!({"mods": ["x"], "a\u{202e}\nok": true});
    let text = shown(v);
    assert_eq!(text.lines().count(), 3);
    assert!(text.contains("\"mods\": [\"x\"]") && !text.contains('\u{202e}'));
}

#[test]
fn undo_respects_a_value_chosen_again() {
    let r = Rig::new("undo_same");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    ok(&p, &mut a, "maybe", json!({"n": 2}));
    for n in [3, 2] {
        desk.change(&mut a, "set", |a| {
            a.count = n;
            Ok(())
        })
        .unwrap();
    }
    assert_eq!(code(&p, &mut a, "undo", json!({})), "changed_since");
    assert_eq!(r.app().count, 2);
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(tag = "kind")]
enum Mode {
    #[default]
    Auto,
    Manual {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
}
#[derive(Clone, Default, Serialize, Deserialize)]
struct Odd {
    mode: Mode,
    volume: f32,
    running: bool,
}

#[test]
fn undo_never_drops_what_does_not_fit() {
    let r = Rig::new("undo_enum");
    let file = r.dir.join("odd.json");
    let open = || Saved::open(&file, Odd::default()).unwrap();
    let p = Port::new("t", "1", r.dir.join("port"))
        .action(change("manual", "").run(|a: &mut Saved<Odd>, _| {
            a.mode = Mode::Manual { note: None };
            Ok(json!({}))
        }))
        .action(change("volume", "").arg(Arg::number("v").required()).run(
            |a: &mut Saved<Odd>, c| {
                a.volume = c.number("v")? as f32;
                Ok(json!({}))
            },
        ))
        .action(change("start", "").run(|a: &mut Saved<Odd>, _| {
            a.running = true;
            Ok(json!({}))
        }))
        .build()
        .unwrap();
    let who = Caller::new(None, "test");
    let mut a = open();
    let go = |a: &mut Saved<Odd>, n: &str, v: Value| {
        p.call(a, &who, n, args(v))
            .map(|_| ())
            .map_err(|e| e.code.into_owned())
    };
    go(&mut a, "manual", json!({})).unwrap();
    p.desk()
        .unwrap()
        .change(&mut a, "note", |a| {
            a.mode = Mode::Manual {
                note: Some("important".into()),
            };
            Ok(())
        })
        .unwrap();
    assert_eq!(go(&mut a, "undo", json!({})), Err("cannot_undo".into()));
    assert!(fs::read_to_string(&file).unwrap().contains("important"));

    // It is finite until it is squeezed into the field. The good file stays.
    assert_eq!(
        go(&mut a, "volume", json!({"v": 1e300})),
        Err("cannot_save".into())
    );
    assert_eq!(open().volume, 0.0);

    // An action can start what then blocks the next ones.
    let mut a = open().can_change(|d| {
        if d.running {
            Err(Fail::new("job_running", ""))
        } else {
            Ok(())
        }
    });
    go(&mut a, "start", json!({})).unwrap();
    assert_eq!(go(&mut a, "start", json!({})), Err("job_running".into()));
}

#[test]
fn what_the_person_reads_hides_nothing() {
    let r = Rig::new("visible");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    let sly = "holiday\u{202e}gpj.exe\u{200b}\u{1b}[2J";
    code(
        &p,
        &mut a,
        "fire",
        json!({"what": sly, "reason": "a\u{202e}b\nc"}),
    );
    let q = desk.requests().unwrap().remove(0);
    assert_eq!(q.reason, "abc");
    let text = q.text();
    assert!(text.contains(r"holiday\u{202e}gpj.exe\u{200b}"), "{text}");
    assert!(!text.contains(['\u{202e}', '\u{200b}', '\u{1b}']));
    // It is only for reading: the yes is for the exact text.
    yes(&desk);
    assert_eq!(
        code(&p, &mut a, "fire", json!({"what": "holidaygpj.exe"})),
        "needs_person"
    );
    ok(&p, &mut a, "fire", json!({"what": sly}));
}

#[test]
fn a_yes_from_the_future_is_gone_for_good() {
    let r = Rig::new("clock");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    code(&p, &mut a, "fire", json!({}));
    yes(&desk);
    let file = r.dir.join("port/requests.json");
    let mut l: Value =
        asobu_ia_port::serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    l[0]["answered_at"] = json!(l[0]["answered_at"].as_u64().unwrap() + 3600);
    fs::write(&file, l.to_string()).unwrap();
    assert!(desk.requests().unwrap().is_empty());
    assert_eq!(fs::read_to_string(&file).unwrap(), "[]");
}

#[test]
fn a_damaged_list_does_not_block_anything() {
    let r = Rig::new("damaged");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    ok(&p, &mut a, "bump", json!({}));
    for f in ["undo.json", "requests.json", "activity.json"] {
        fs::write(r.dir.join("port").join(f), b"[\xff\xfe").unwrap();
    }
    ok(&p, &mut a, "bump", json!({}));
    assert_eq!(code(&p, &mut a, "fire", json!({})), "needs_person");
    ok(&p, &mut a, "undo", json!({}));
    assert!(desk.requests().unwrap().len() == 1);
}

#[test]
fn small_limits_do_not_lock_the_port_itself() {
    let r = Rig::new("small");
    let o = options().max_text(5).revision(RevisionCheck::Required);
    let (p, mut a) = (r.port_with(o), r.app());
    let rev = try_call(&p, &mut a, "show", json!({})).unwrap().1;
    let rev = try_call(&p, &mut a, "bump", json!({"revision": rev}))
        .unwrap()
        .1;
    let id = ok(&p, &mut a, "changes", json!({}))["changes"][0]["id"].clone();
    ok(&p, &mut a, "undo", json!({"id": id, "revision": rev}));
}

#[test]
fn mcp_with_several_messages_in_one() {
    let r = Rig::new("mcp_batch");
    let (p, mut a) = (r.port(), r.app());
    let mut s = p.session(false);
    let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26"}});
    assert_eq!(
        parsed(s.handle(&mut a, &hello.to_string()))["result"]["protocolVersion"],
        "2025-03-26"
    );
    let ping = |id: u32| json!({"jsonrpc": "2.0", "id": id, "method": "ping"});
    let note = json!({"jsonrpc": "2.0", "method": "notifications/x"});
    let v = parsed(s.handle(&mut a, &json!([ping(2), note, ping(3)]).to_string()));
    assert_eq!(
        (&v[0]["id"], &v[1]["id"], v.as_array().unwrap().len()),
        (&json!(2), &json!(3), 2)
    );
    assert_eq!(s.handle(&mut a, &json!([note]).to_string()), None);
}

#[test]
fn undo_remembers_the_person_even_if_its_list_does_not() {
    // Asking to undo what is already as it was must not erase that the person was behind it.
    let r = Rig::new("undo_vanish");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    code(&p, &mut a, "maybe", json!({"n": 50}));
    yes(&desk);
    ok(&p, &mut a, "maybe", json!({"n": 50}));
    ok(&p, &mut a, "maybe", json!({"n": 0}));
    let id = ok(&p, &mut a, "changes", json!({}))["changes"][0]["id"].clone();
    assert_eq!(
        code(&p, &mut a, "undo", json!({"id": id})),
        "nothing_to_undo"
    );
    assert_eq!(code(&p, &mut a, "undo", json!({})), "needs_person");
    assert_eq!((r.app().count, desk.undo_list().unwrap().len()), (0, 2));
    // A list that cannot be read asks for everything.
    ok(&p, &mut a, "rename", json!({"name": "x"}));
    fs::write(r.dir.join("port/permitted.json"), "[[").unwrap();
    assert_eq!(code(&p, &mut a, "undo", json!({})), "needs_person");

    // The entry falls off the end, before or after the free change.
    for before in [true, false] {
        let r = Rig::new(&format!("undo_short_{before}"));
        let (p, mut a) = (r.port_with(options().undo(1)), r.app());
        let desk = p.desk().unwrap();
        code(&p, &mut a, "maybe", json!({"n": 50}));
        yes(&desk);
        ok(&p, &mut a, "maybe", json!({"n": 50}));
        if before {
            ok(&p, &mut a, "rename", json!({"name": "x"}));
        }
        ok(&p, &mut a, "maybe", json!({"n": 5}));
        assert_eq!(code(&p, &mut a, "undo", json!({})), "needs_person");
        assert_eq!(r.app().count, 5);
    }
}

#[test]
fn a_damaged_letter_does_not_reach_the_state() {
    let r = Rig::new("damaged_letter");
    let (p, mut a) = (r.port(), r.app());
    ok(&p, &mut a, "rename", json!({"name": "caf\u{e9}"}));
    ok(&p, &mut a, "rename", json!({"name": "x"}));
    let f = r.dir.join("port/undo.json");
    let mut b = fs::read(&f).unwrap();
    let i = b.windows(2).position(|w| w == [0xc3, 0xa9]).unwrap();
    b.remove(i);
    fs::write(&f, b).unwrap();
    assert_eq!(code(&p, &mut a, "undo", json!({})), "nothing_to_undo");
    assert_eq!(r.app().name, "x");
}

/// Can go blind: then nobody can tell what changed.
#[derive(Default)]
struct Wide {
    limit: u64,
    map: std::collections::BTreeMap<String, u64>,
    blind: bool,
    disk: (u64, std::collections::BTreeMap<String, u64>),
}
impl State for Wide {
    type Before = (u64, std::collections::BTreeMap<String, u64>);
    fn before(&self) -> Self::Before {
        (self.limit, self.map.clone())
    }
    fn rollback(&mut self, b: Self::Before) {
        (self.limit, self.map) = b;
    }
    fn reload(&mut self) -> Result<(), Fail> {
        (self.limit, self.map) = self.disk.clone();
        Ok(())
    }
    fn save(&mut self) -> Result<(), Fail> {
        self.disk = self.before();
        Ok(())
    }
    fn snapshot(&self) -> Option<Value> {
        (!self.blind).then(|| json!({"limit": self.limit, "map": self.map}))
    }
    fn restore(&mut self, v: Value) -> Result<(), Fail> {
        self.limit = v["limit"].as_u64().unwrap();
        self.map = asobu_ia_port::serde_json::from_value(v["map"].clone()).unwrap();
        Ok(())
    }
}

#[test]
fn undo_asks_even_if_too_much_changed_to_remember_or_nobody_knows_what() {
    for earlier in 0..3 {
        for blind in [false, true] {
            let r = Rig::new(&format!("undo_wide_{earlier}_{blind}"));
            let p = Port::new("t", "1", r.dir.join("port"))
                .options(options())
                .action(
                    ask("one", "")
                        .arg(Arg::integer("n"))
                        .run(|s: &mut Wide, c| {
                            s.map.insert(format!("e{}", c.integer("n")?), 1);
                            Ok(json!({}))
                        }),
                )
                .action(ask("import", "").run(|s: &mut Wide, _| {
                    s.map.extend((0..1000).map(|n| (format!("k{n}"), n)));
                    s.limit = 100;
                    Ok(json!({}))
                }))
                .action(change("limit", "").run(|s: &mut Wide, _| {
                    s.limit = 5;
                    Ok(json!({}))
                }))
                .build()
                .unwrap();
            let desk = p.desk().unwrap();
            let mut s = Wide::default();
            let go = |s: &mut Wide, n: &str, v: Value| {
                p.call(s, &Caller::new(None, "test"), n, args(v))
                    .map(|_| ())
                    .map_err(|e| e.code.into_owned())
            };
            let allowed = |s: &mut Wide, n: &str, v: Value| {
                assert_eq!(go(s, n, v.clone()), Err("needs_person".into()));
                desk.accept(&desk.requests().unwrap().last().unwrap().id)
                    .unwrap();
                go(s, n, v).unwrap();
            };
            for n in 0..earlier {
                allowed(&mut s, "one", json!({"n": n}));
            }
            s.blind = blind;
            allowed(&mut s, "import", json!({}));
            s.blind = false;
            if blind {
                go(&mut s, "limit", json!({})).unwrap();
            }
            assert_eq!(go(&mut s, "undo", json!({})), Err("needs_person".into()));
            assert_eq!(
                (s.limit, s.map.len()),
                (if blind { 5 } else { 100 }, 1000 + earlier)
            );
        }
    }
}

#[test]
fn undo_respects_a_window_that_keeps_no_undo() {
    let r = Rig::new("undo_zero");
    let (p, mut a) = (r.port(), r.app());
    let window = r.port_with(options().undo(0));
    let desk = window.desk().unwrap();
    ok(&p, &mut a, "rename", json!({"name": "x"}));
    ok(&p, &mut a, "maybe", json!({"n": 2}));
    for n in [3, 2] {
        desk.change(&mut a, "set", |a| {
            a.count = n;
            Ok(())
        })
        .unwrap();
    }
    // What the person did not touch can still be undone.
    ok(&p, &mut a, "undo", json!({}));
    assert_eq!((r.app().count, r.app().name.as_str()), (2, ""));
    assert_eq!(code(&p, &mut a, "undo", json!({})), "nothing_to_undo");
}

#[test]
fn follow_tells_what_changes() {
    let r = Rig::new("follow");
    let tick = Arc::new(AtomicUsize::new(0));
    let quick = Follow::new()
        .check(Duration::from_millis(20))
        .data(Duration::from_millis(300))
        .alive(Duration::from_millis(500));
    let app = |t: &Arc<AtomicUsize>| {
        let t = t.clone();
        r.app().status(move |d| {
            Status::live()
                .data(json!({"items": d.items.len()}))
                .quiet(json!(t.load(SeqCst)))
        })
    };
    let (p, mut a) = (r.port_with(options().follow(quick.clone())), app(&tick));
    let desk = p.desk().unwrap();
    let mut out = Vec::new();
    thread::scope(|s| {
        s.spawn(|| {
            let pause = |ms| thread::sleep(Duration::from_millis(ms));
            let (p, mut b) = (r.port(), r.app());
            pause(700); // Silence: it says that it is there.
            assert_eq!(desk.connections().unwrap().len(), 1);
            ok(&p, &mut b, "add", json!({"item": "x"}));
            pause(200);
            tick.store(7, SeqCst); // Only the quiet part.
            pause(400);
            // In one step: an instant without a file would be one more change.
            let put = |from: &str| {
                while fs::rename(r.dir.join(from), r.dir.join("data.json")).is_err() {
                    pause(1);
                }
            };
            fs::copy(r.dir.join("data.json"), r.dir.join("good")).unwrap();
            fs::write(r.dir.join("bad"), "{").unwrap();
            put("bad");
            pause(200);
            put("good");
            pause(200);
        });
        let line = ["--name", "eve", "follow", "seconds=3"].map(String::from);
        assert!(p.cli(&mut a, line, &mut out).unwrap());
    });
    let l: Vec<Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| asobu_ia_port::serde_json::from_str(l).unwrap())
        .collect();
    let mut events: Vec<&str> = l.iter().map(|v| v["event"].as_str().unwrap()).collect();
    assert_eq!(events[1], "alive");
    events.retain(|e| *e != "alive");
    assert_eq!(
        events,
        ["start", "change", "data", "error", "change", "end"]
    );
    let at = |e: &str| l.iter().find(|v| v["event"] == e).unwrap();
    assert_eq!(at("change")["data"]["data"]["items"], 1);
    assert_eq!(at("data")["data"]["quiet"], 7);
    assert_eq!(at("error")["error"]["code"], "bad_file");
    assert!(desk.connections().unwrap().is_empty());
    let act = desk.activity().unwrap();
    assert!(act.iter().any(|x| x.action == "follow" && x.by == "eve"));
}

#[test]
fn follow_checks_before_it_starts() {
    let r = Rig::new("follow_no");
    let run = |o: Options, args: &[&str]| {
        let mut out = Vec::new();
        let done = r
            .port_with(o)
            .cli(&mut r.app(), args.iter().map(|a| a.to_string()), &mut out)
            .unwrap();
        let v: Value = asobu_ia_port::serde_json::from_slice(&out).unwrap();
        assert!(!done);
        v["error"]["code"].as_str().unwrap().to_owned()
    };
    for bad in ["seconds=0", "seconds=3601", "seconds=x", "other=1"] {
        assert_eq!(run(options(), &["follow", bad]), "invalid_argument");
    }
    let nobody = options().access(|_| Access::Nothing);
    assert_eq!(run(nobody, &["follow"]), "not_allowed");
    let off = || options().follow(Follow::off());
    assert_eq!(run(off(), &["follow"]), "unknown_action");
    assert_eq!(run(off(), &["wait"]), "unknown_action");
}

/// Every word of the port, as the source lists them.
fn port_words() -> Vec<String> {
    let source = include_str!("../src/words.rs");
    let (_, l) = source.split_once("const KNOWN: &[&str] = &[").unwrap();
    let (l, _) = l.split_once("];").unwrap();
    l.split('"').skip(1).step_by(2).map(String::from).collect()
}

#[test]
fn every_word_can_be_another() {
    let r = Rig::new("words");
    let all = port_words();
    let x = |w: &str| format!("x_{w}");
    let words = || options().words(all.iter().map(|w| (w.clone(), x(w))));
    let quick = Follow::new()
        .check(Duration::from_millis(20))
        .alive(Duration::from_millis(300));
    let p = r.port_with(words().follow(quick));
    let mut a = r.app().status(|d| {
        Status::unknown("why")
            .data(json!({"ok": d.items.len()}))
            .quiet(json!({"id": 1}))
    });
    let _desk = p.desk().unwrap();
    let mut run = |line: &[&str]| -> Vec<Value> {
        let mut out = Vec::new();
        p.cli(&mut a, line.iter().map(|s| s.to_string()), &mut out)
            .unwrap();
        let out = String::from_utf8(out).unwrap();
        out.lines()
            .map(|l| asobu_ia_port::serde_json::from_str(l).unwrap())
            .collect()
    };
    // No key is left in the old words, except inside what is the app's or a list of values.
    fn keys(v: &Value, old: &[String]) {
        match v {
            Value::Object(m) => {
                for (k, v) in m {
                    assert!(!old.contains(k), "{k} in {m:?}");
                    let theirs = ["data", "quiet", "guide", "arguments", "classes", "can_now"];
                    // `data` is what the included action says or, one step further in, the app's.
                    let inside = m.contains_key("x_phase") || k != "x_data";
                    if !(inside && theirs.iter().any(|t| *k == format!("x_{t}"))) {
                        keys(v, old);
                    }
                }
            }
            Value::Array(l) => l.iter().for_each(|v| keys(v, old)),
            _ => {}
        }
    }
    let mut seen = String::new();
    for line in [
        &["add", "item=a", "x_reason=because"][..],
        &["fire"],
        &["x_requests"],
        &["x_changes"],
        &["x_status"],
        &["x_wait", "x_seconds=1"],
        &["x_undo"],
        &["x_undo"],
        &["x_help"],
        &[],
        &["x_follow", "x_seconds=1"],
        &["x_follow", "seconds=1"],
        &["x_none"],
        &["add"],
    ] {
        for v in run(line) {
            keys(&v, &all);
            seen += &v.to_string();
        }
    }
    for code in [
        "needs_person",
        "nothing_to_undo",
        "invalid_argument",
        "unknown_action",
        "missing_argument",
    ] {
        assert!(seen.contains(&format!(r#""x_code":"x_{code}""#)), "{code}");
    }
    // What is the app's is as it was, and the texts say the new words.
    assert!(seen.contains(r#""x_data":{"ok":1}"#) && seen.contains(r#""x_quiet":{"id":1}"#));
    let quoted: Vec<&str> = seen.split('`').skip(1).step_by(2).collect();
    for q in ["x_wait", "ai x_follow", "x_error.x_code"] {
        assert!(quoted.contains(&q), "{q}");
    }
    assert!(
        !quoted.iter().any(|q| all.iter().any(|w| w == q)),
        "{quoted:?}"
    );
    // The old name is nobody's.
    assert_eq!(run(&["status"])[0]["x_error"]["x_code"], "x_unknown_action");
    // A revision goes and comes back.
    let v = run(&["show"]).remove(0);
    let sent = format!("x_revision={}", v["x_revision"].as_str().unwrap());
    assert_eq!(run(&["add", "item=b", &sent])[0]["x_ok"], true);
    assert_eq!(
        run(&["add", "item=c", &sent])[0]["x_error"]["x_code"],
        "x_revision_changed"
    );

    // MCP keeps its own keys, and in Rust the codes are the same as always.
    let mut s = p.session(false);
    let m = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
    let hello = s.handle(&mut a, m).unwrap();
    let tools = s
        .handle(&mut a, r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
        .unwrap();
    for w in ["x_status", "x_help", "x_needs_person"] {
        assert!(hello.contains(&format!("`{w}`")), "{hello}");
    }
    let quoted = |t: &str| {
        t.split('`')
            .skip(1)
            .step_by(2)
            .any(|q| all.iter().any(|w| w == q))
    };
    assert!(!quoted(&hello) && !quoted(&tools), "{tools}");
    for t in parsed(Some(tools))["result"]["tools"].as_array().unwrap() {
        let args = t["inputSchema"]["properties"].as_object().unwrap();
        // `name` is not the port's in an action of the app.
        let theirs = |k: &String| !t["name"].as_str().unwrap().starts_with("x_") && k == "name";
        let old = args.keys().find(|k| all.contains(k) && !theirs(k));
        assert_eq!(old, None, "{t}");
    }
    let mut ask = |params: Value| {
        let m = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": params});
        parsed(s.handle(&mut a, &m.to_string()))["result"].clone()
    };
    let v = ask(json!({"name": "x_status"}));
    assert_eq!(
        (&v["isError"], &v["structuredContent"]["x_ok"]),
        (&json!(false), &json!(true))
    );
    let v = ask(json!({"name": "add", "arguments": {}}));
    assert_eq!(
        v["structuredContent"]["x_error"]["x_code"],
        "x_missing_argument"
    );
    assert_eq!(code(&p, &mut a, "add", json!({})), "missing_argument");
}

#[test]
fn another_word_gives_no_other_permission() {
    let r = Rig::new("word_access");
    let port = |words: &[(&'static str, &'static str)], only: &'static [&'static str]| {
        let rule = move |who: &Caller| match who.name() {
            Some("reader") => Access::ReadOnly,
            _ => Access::Only(only.iter().map(|s| s.to_string()).collect()),
        };
        r.port_with(options().words(words.iter().copied()).access(rule))
    };
    let go = |p: &Port<App>, who: &Caller, action: &str| {
        let r = p.call(&mut r.app(), who, action, Map::new());
        r.err().map(|e| e.code.into_owned()).unwrap_or_default()
    };
    let (ann, reader) = (
        Caller::new(Some("ann"), "t"),
        Caller::new(Some("reader"), "t"),
    );
    let undo: &[_] = &[("undo", "revert")];
    for (only, expected) in [
        (&["undo"][..], "nothing_to_undo"),
        (&["revert"], "nothing_to_undo"),
        (&["changes"], "not_allowed"),
    ] {
        assert_eq!(go(&port(undo, only), &ann, "revert"), expected, "{only:?}");
    }
    let p = port(undo, &["undo"]);
    assert_eq!(go(&p, &reader, "revert"), "not_allowed");
    assert_eq!(
        go(&p, &ann.clone().read_only(true), "revert"),
        "read_only_connection"
    );
    // Two that swap: the list means what it always meant.
    let swap: &[_] = &[("undo", "changes"), ("changes", "undo")];
    let p = port(swap, &["changes"]);
    assert_eq!(go(&p, &ann, "changes"), "not_allowed");
    assert_eq!(go(&p, &ann, "undo"), "");

    // `follow` is not an action, but its name was something else's too.
    let swap: &[_] = &[("undo", "follow"), ("follow", "undo")];
    assert_eq!(go(&port(swap, &["follow"]), &ann, "follow"), "not_allowed");
    assert_eq!(
        go(&port(swap, &["undo"]), &ann, "follow"),
        "nothing_to_undo"
    );

    // What MCP tells about each one goes with the action, and so do its arguments.
    let words = [
        ("undo", "status"),
        ("status", "undo"),
        ("id", "which"),
        ("revision", "seen"),
    ];
    let hints = |p: &Port<App>, name: &str| {
        let mut s = p.session(false);
        let m = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}});
        s.handle(&mut r.app(), &m.to_string());
        let m = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
        let v = parsed(s.handle(&mut r.app(), &m.to_string()));
        let l = v["result"]["tools"].as_array().unwrap().clone();
        let mut t = l.into_iter().find(|t| t["name"] == name).unwrap();
        (
            t["annotations"].take(),
            t["inputSchema"]["properties"].take(),
        )
    };
    let (old, new) = (r.port(), r.port_with(options().words(words)));
    assert_eq!(hints(&old, "undo").0, hints(&new, "status").0);
    assert_eq!(hints(&old, "status").0, hints(&new, "undo").0);
    assert_ne!(hints(&new, "undo").0, hints(&new, "status").0);
    let has = |name: &str, arg: &str| hints(&new, name).1.get(arg).is_some();
    assert!(has("status", "which") && !has("status", "id"));
    assert!(has("bump", "seen") && !has("bump", "revision"));
}

/// Where a test keeps what the port gives it, and ways of being wrong.
#[derive(Clone, Default)]
struct Shelf(Arc<Mutex<Kept>>);
#[derive(Default)]
struct Kept {
    there: HashMap<String, Vec<u8>>,
    /// Every name it was ever asked for.
    asked: std::collections::BTreeSet<String>,
    /// Panics where it should fail.
    panics: bool,
    /// The names that fail when read, and when written. `*` is all of them.
    no_read: Vec<&'static str>,
    no_write: Vec<&'static str>,
}
impl Shelf {
    fn now(&self) -> std::sync::MutexGuard<'_, Kept> {
        self.0.lock().unwrap()
    }
}
fn listed(l: &[&str], name: &str) -> bool {
    l.contains(&"*") || l.contains(&name)
}
impl Store for Shelf {
    fn read(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        let mut k = self.now();
        k.asked.insert(name.into());
        if listed(&k.no_read, name) {
            let panics = k.panics;
            drop(k);
            assert!(!panics, "On purpose.");
            return Err(io::Error::other("No."));
        }
        Ok(k.there.get(name).cloned())
    }
    fn write(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        let mut k = self.now();
        k.asked.insert(name.into());
        if listed(&k.no_write, name) {
            let panics = k.panics;
            drop(k);
            assert!(!panics, "On purpose.");
            return Err(io::Error::other("No."));
        }
        k.there.insert(name.into(), bytes.into());
        Ok(())
    }
}

#[test]
fn the_app_keeps_the_lists() {
    let (r, s) = (Rig::new("store"), Shelf::default());
    let (p, q, mut a) = (r.port_in(&s), r.port_in(&s), r.app());
    let desk = q.desk().unwrap();
    ok(&p, &mut a, "rename", json!({"name": "somebody"}));
    code(&p, &mut a, "maybe", json!({"n": 50}));
    yes(&desk);
    ok(&p, &mut a, "maybe", json!({"n": 50}));
    assert_eq!(code(&p, &mut a, "undo", json!({})), "needs_person");
    // Two that were done and two that had to ask.
    let l = desk.history(9).unwrap();
    assert_eq!(
        (l.len(), l.iter().filter(|e| e.error.is_none()).count()),
        (4, 2)
    );
    assert!(!desk.activity().unwrap().is_empty());
    let mut names: Vec<String> = s.now().there.keys().cloned().collect();
    names.sort();
    assert_eq!(names, ["activity", "history", "requests", "undo"]);
    assert!(s.now().asked.iter().eq(&names));
    // None of it is in the folder, under any name.
    for f in [
        "requests.json",
        "undo.json",
        "activity.json",
        "history.jsonl",
    ] {
        assert!(!r.dir.join("port").join(f).exists(), "{f}");
    }
    fs::remove_file(r.dir.join("data.json")).unwrap();
    assert!(!r.written().contains("somebody"));
}

#[test]
fn history_in_a_store_has_an_end() {
    let (r, s) = (Rig::new("store_history"), Shelf::default());
    let p = Port::<App>::new("t", "1", r.dir.join("port"))
        .options(options().history(History::Values).undo(1).max_text(100_000))
        .store(s.clone())
        .action(
            change("rename", "")
                .arg(Arg::text("name"))
                .run(|a: &mut App, c| {
                    a.name = c.text("name")?.into();
                    Ok(json!({}))
                }),
        )
        .build()
        .unwrap();
    let mut a = r.app();
    for n in 0..12 {
        ok(&p, &mut a, "rename", json!({"name": format!("{n:050000}")}));
        assert!(s.now().there["history"].len() < 300 << 10);
    }
    let l = p.desk().unwrap().history(99).unwrap();
    assert!(!l.is_empty() && l.len() < 12);
}

/// Whatever the store does wrong, nothing is done without a yes nor twice with one.
#[test]
fn a_store_that_fails_never_gives_permission() {
    let lists = ["requests", "undo", "history", "activity", "*"];
    for (i, list) in lists.into_iter().enumerate() {
        for reading in [true, false] {
            let r = Rig::new(&format!("store_fails_{i}_{reading}"));
            let s = Shelf::default();
            s.now().panics = i % 2 == 0;
            let (p, mut a) = (r.port_in(&s), r.app());
            let desk = p.desk().unwrap();
            let fail = |on: bool| {
                let l = if on { vec![list] } else { vec![] };
                let mut k = s.now();
                *(if reading {
                    &mut k.no_read
                } else {
                    &mut k.no_write
                }) = l;
            };
            let fired = || r.fired.load(SeqCst);
            let go = |a: &mut App, action: &str, v: Value| {
                let r = p.call(a, &Caller::new(None, "test"), action, args(v));
                r.err().map(|e| e.code.into_owned()).unwrap_or_default()
            };
            // Without a yes, broken or not.
            fail(true);
            go(&mut a, "fire", json!({}));
            go(&mut a, "maybe", json!({"n": 50}));
            fail(false);
            go(&mut a, "fire", json!({}));
            go(&mut a, "maybe", json!({"n": 50}));
            assert_eq!((fired(), r.app().count), (0, 0), "{list} {reading}");
            // With one of each, and the store failing just when it is used.
            for q in desk.requests().unwrap() {
                desk.accept(&q.id).unwrap();
            }
            fail(true);
            for _ in 0..3 {
                go(&mut a, "fire", json!({}));
                go(&mut a, "maybe", json!({"n": 50}));
            }
            let during = (fired(), r.app().count);
            if ["requests", "*"].contains(&list) {
                assert_eq!(during, (0, 0), "{list} {reading}");
            }
            fail(false);
            for _ in 0..3 {
                go(&mut a, "fire", json!({}));
            }
            assert_eq!(fired(), 1, "{list} {reading}");
            // What is in memory is what is in the file, and it was done once.
            for _ in 0..3 {
                go(&mut a, "maybe", json!({"n": 50}));
            }
            if a.count == 0 {
                // The yes was spent and then the change could not be noted. It asks again.
                let l = desk.requests().unwrap();
                let q = l.iter().find(|q| q.action == "maybe").unwrap();
                desk.accept(&q.id).unwrap();
                go(&mut a, "maybe", json!({"n": 50}));
            }
            assert_eq!((r.app().count, a.count), (50, 50), "{list} {reading}");
            ok(&p, &mut a, "maybe", json!({"n": 1}));
            assert_eq!(go(&mut a, "maybe", json!({"n": 50})), "too_big");
            // Nor by undoing: the 50 needed somebody.
            fail(true);
            assert_ne!(go(&mut a, "undo", json!({})), "", "{list} {reading}");
            assert_eq!(r.app().count, 1);
        }
    }
}

#[test]
fn a_store_with_damaged_lists_never_gives_permission() {
    let other = {
        // Everything accepted, but in another folder.
        let (r, s) = (Rig::new("store_other"), Shelf::default());
        let (p, mut a) = (r.port_in(&s), r.app());
        let desk = p.desk().unwrap();
        ok(&p, &mut a, "rename", json!({"name": "x"}));
        code(&p, &mut a, "fire", json!({}));
        yes(&desk);
        s.now().there.clone()
    };
    let half = |b: &[u8]| b[..b.len() / 2].to_vec();
    type Harm<'a> = (&'a str, Box<dyn Fn(&str, &[u8]) -> Option<Vec<u8>> + 'a>);
    let harms: Vec<Harm> = vec![
        ("gone", Box::new(|_, _| None)),
        ("empty", Box::new(|_, _| Some(vec![]))),
        ("half", Box::new(|_, b| Some(half(b)))),
        ("noise", Box::new(|_, _| Some(vec![0xff; 99]))),
        ("bare", Box::new(|_, _| Some(b"[]".to_vec()))),
        ("other", Box::new(|n, _| other.get(n).cloned())),
    ];
    for (what, harm) in harms {
        let (r, s) = (Rig::new(&format!("store_{what}")), Shelf::default());
        let (p, mut a) = (r.port_in(&s), r.app());
        let desk = p.desk().unwrap();
        let hurt = |name: &str| {
            let mut k = s.now();
            let b = k.there.remove(name).unwrap();
            if let Some(b) = harm(name, &b) {
                k.there.insert(name.into(), b);
            }
        };
        assert_eq!(code(&p, &mut a, "fire", json!({})), "needs_person");
        yes(&desk);
        hurt("requests");
        assert_eq!(
            code(&p, &mut a, "fire", json!({})),
            "needs_person",
            "{what}"
        );
        assert_eq!(r.fired.load(SeqCst), 0, "{what}");
        // The same for what undo has to remember.
        code(&p, &mut a, "maybe", json!({"n": 50}));
        for q in desk.requests().unwrap() {
            desk.accept(&q.id).unwrap();
        }
        ok(&p, &mut a, "maybe", json!({"n": 50}));
        ok(&p, &mut a, "maybe", json!({"n": 1}));
        assert_eq!(
            code(&p, &mut a, "undo", json!({})),
            "needs_person",
            "{what}"
        );
        hurt("undo");
        assert_eq!(
            code(&p, &mut a, "undo", json!({})),
            "nothing_to_undo",
            "{what}"
        );
        assert_eq!(r.app().count, 1, "{what}");
        // One list in the place of another is not understood either.
        let undo = s.now().there["requests"].clone();
        s.now().there.insert("undo".into(), undo);
        assert_eq!(
            code(&p, &mut a, "undo", json!({})),
            "nothing_to_undo",
            "{what}"
        );
        ok(&p, &mut a, "bump", json!({}));
    }
}

#[test]
fn a_change_that_was_done_says_so_even_if_the_store_panics() {
    let (r, s) = (Rig::new("store_panics"), Shelf::default());
    let (p, mut a) = (r.port_in(&s), r.app());
    s.now().panics = true;
    s.now().no_write = vec!["history", "activity"];
    let who = Caller::new(None, "test");
    let d = p.call(&mut a, &who, "bump", Map::new()).unwrap();
    assert_eq!(d.warning.as_deref(), Some("history_not_written"));
    assert_eq!((a.count, r.app().count), (1, 1));
}

/// Starting to use a store, leaving it or losing it: undo asks for the same.
#[test]
fn undo_asks_wherever_the_lists_are() {
    for (n, (before, after)) in [(false, true), (true, false), (true, true)]
        .into_iter()
        .enumerate()
    {
        let r = Rig::new(&format!("store_moves_{n}"));
        let s = Shelf::default();
        let mut a = r.app();
        let port = |stored: bool| if stored { r.port_in(&s) } else { r.port() };
        let first = port(before);
        let desk = first.desk().unwrap();
        code(&first, &mut a, "maybe", json!({"n": 50}));
        yes(&desk);
        ok(&first, &mut a, "maybe", json!({"n": 50}));
        drop((desk, first));
        s.now().there.clear();
        let p = port(after);
        let _desk = p.desk().unwrap();
        ok(&p, &mut a, "maybe", json!({"n": 1}));
        assert_eq!(code(&p, &mut a, "undo", json!({})), "needs_person", "{n}");
        assert_eq!(r.app().count, 1);
        // What needed it is known, so the rest is still free.
        ok(&p, &mut a, "rename", json!({"name": "x"}));
        ok(&p, &mut a, "undo", json!({}));
        assert_eq!((r.app().count, r.app().name.as_str()), (1, ""));
    }
}

/// The notes are in the store and the list is in the folder: any of the two can be lost or come back.
#[test]
fn undo_asks_if_the_notes_and_the_list_do_not_match() {
    let r = Rig::new("store_notes");
    let s = Shelf::default();
    let mut a = r.app();
    let list = r.dir.join("port/permitted.json");
    let p = r.port_in(&s);
    let desk = p.desk().unwrap();
    ok(&p, &mut a, "add", json!({"item": "x"}));
    code(&p, &mut a, "maybe", json!({"n": 50}));
    yes(&desk);
    ok(&p, &mut a, "maybe", json!({"n": 50}));
    ok(&p, &mut a, "maybe", json!({"n": 1}));
    // The one that left a 1 where there was a 50.
    let id = desk.undo_list().unwrap().last().unwrap().id.clone();
    let undo = |a: &mut App| code(&p, a, "undo", json!({"id": id}));
    // Not there, or not understood.
    fs::remove_file(&list).unwrap();
    assert_eq!(undo(&mut a), "needs_person");
    fs::write(&list, b"[[\"cou").unwrap();
    assert_eq!(undo(&mut a), "needs_person");
    // Lost, and then something else gets a yes: the old notes still ask.
    fs::remove_file(&list).unwrap();
    code(&p, &mut a, "wipe", json!({}));
    let wipe = |q: &&asobu_ia_port::RequestInfo| q.action == "wipe";
    let l = desk.requests().unwrap();
    desk.accept(&l.iter().find(wipe).unwrap().id).unwrap();
    ok(&p, &mut a, "wipe", json!({}));
    assert!(r.app().items.is_empty() && list.exists());
    assert_eq!(undo(&mut a), "needs_person");
    // Both lost, a new list, and somebody brings the old notes back.
    let old = s.now().there["undo"].clone();
    fs::remove_file(&list).unwrap();
    s.now().there.remove("undo");
    ok(&p, &mut a, "rename", json!({"name": "x"}));
    assert_eq!(fs::read(&list).unwrap(), b"[]");
    s.now().there.insert("undo".into(), old);
    assert_eq!(undo(&mut a), "needs_person");
    assert_eq!(r.app().count, 1);
    drop(desk);
    // In a new folder the notes of the old one are nobody's: nothing is undone.
    fs::remove_dir_all(r.dir.join("port")).unwrap();
    let p = r.port_in(&s);
    let desk = p.desk().unwrap();
    assert_eq!(code(&p, &mut a, "undo", json!({})), "nothing_to_undo");
    ok(&p, &mut a, "maybe", json!({"n": 2}));
    assert_eq!(code(&p, &mut a, "undo", json!({})), "needs_person");
    assert_eq!(r.app().count, 2);
    drop(desk);
}

#[test]
fn a_key_behind_a_secret_is_not_in_the_list() {
    type People = std::collections::BTreeMap<String, std::collections::BTreeMap<String, u8>>;
    for (secret, hidden) in [("people", true), ("people.*", false), ("other", false)] {
        let r = Rig::new(&format!("secret_key_{}", secret.replace('*', "all")));
        let mut a = Saved::open(r.dir.join("data.json"), People::default())
            .unwrap()
            .secret(secret);
        let p = Port::new("t", "1", r.dir.join("port"))
            .options(options())
            .action(ask("invite", "").run(|a: &mut Saved<People>, _| {
                a.entry("people".into())
                    .or_default()
                    .insert("ann@example.com".into(), 1);
                Ok(json!({}))
            }))
            .build()
            .unwrap();
        // The map is there from before, so what changes is the key.
        a.insert("people".into(), Default::default());
        fs::write(r.dir.join("data.json"), r#"{"people":{}}"#).unwrap();
        let desk = p.desk().unwrap();
        let who = Caller::new(None, "test");
        p.call(&mut a, &who, "invite", Map::new()).unwrap_err();
        desk.accept(&desk.requests().unwrap()[0].id).unwrap();
        p.call(&mut a, &who, "invite", Map::new()).unwrap();
        let list = fs::read_to_string(r.dir.join("port/permitted.json")).unwrap();
        assert!(list.contains("people"), "{list}");
        assert_eq!(
            !list.contains("ann@example.com"),
            hidden,
            "{secret}: {list}"
        );
    }
}

/// A process from before the store does not use a yes that a new window has ended.
#[test]
fn a_window_with_a_store_ends_the_requests_of_before() {
    let (r, s) = (Rig::new("store_old_yes"), Shelf::default());
    let (old, mut a) = (r.port(), r.app());
    let desk = old.desk().unwrap();
    code(&old, &mut a, "fire", json!({}));
    yes(&desk);
    drop(desk);
    let _new = r.port_in(&s).desk().unwrap();
    assert_eq!(code(&old, &mut a, "fire", json!({})), "needs_person");
    assert_eq!(r.fired.load(SeqCst), 0);
}

/// Also with files: losing the list of what needed a yes does not make undo free.
#[test]
fn undo_asks_if_what_was_permitted_is_lost() {
    let r = Rig::new("permitted_lost");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    // Without ever needing the person, the list is there and undo is free.
    ok(&p, &mut a, "rename", json!({"name": "x"}));
    ok(&p, &mut a, "undo", json!({}));
    code(&p, &mut a, "maybe", json!({"n": 50}));
    yes(&desk);
    ok(&p, &mut a, "maybe", json!({"n": 50}));
    ok(&p, &mut a, "maybe", json!({"n": 1}));
    fs::remove_file(r.dir.join("port/permitted.json")).unwrap();
    assert_eq!(code(&p, &mut a, "undo", json!({})), "needs_person");
    assert_eq!(r.app().count, 1);
    // And it is not forgotten when there is nothing left to undo.
    desk.accept(&desk.requests().unwrap().last().unwrap().id)
        .unwrap();
    ok(&p, &mut a, "undo", json!({}));
    while desk.undo(&mut a, None).is_ok() {}
    ok(&p, &mut a, "rename", json!({"name": "y"}));
    assert_eq!(code(&p, &mut a, "undo", json!({})), "needs_person");
}

/// The `quiet` of a `status` of the app is the app's, and `follow` and the person's undo have their word.
#[test]
fn other_words_with_a_status_of_the_app() {
    let r = Rig::new("word_own_status");
    let words = [("quiet", "soft"), ("follow", "watch"), ("undo", "revert")];
    let quick = Follow::new().check(Duration::from_millis(20));
    let p = Port::<App>::new("t", "1", r.dir.join("port"))
        .options(options().words(words).follow(quick))
        .action(read("status", "").run(|a: &App, _| {
            let tick = asobu_ia_port::serde_json::to_value(std::time::SystemTime::now()).unwrap();
            Ok(json!({"quiet": tick, "soft": a.count}))
        }))
        .action(change("bump", "").run(|a: &mut App, _| {
            a.count += 1;
            Ok(json!({}))
        }))
        .build()
        .unwrap();
    let mut a = r.app();
    let v = wait(&p, &mut a, json!({"seconds": 1}));
    assert_eq!(v["changed"], false);
    ok(&p, &mut a, "bump", json!({}));
    let v = wait(&p, &mut a, json!({"seconds": 1, "since": v["mark"]}));
    assert_eq!(
        (&v["changed"], &v["status"]["soft"]),
        (&json!(true), &json!(1))
    );
    let line = ["watch", "seconds=1"].map(String::from);
    p.cli(&mut a, line, &mut Vec::new()).unwrap();
    let desk = p.desk().unwrap();
    assert_eq!(desk.activity().unwrap().last().unwrap().action, "watch");
    desk.undo(&mut a, None).unwrap();
    assert_eq!(desk.history(1).unwrap()[0].action, "revert");
}

#[test]
fn a_word_that_is_free_is_for_the_app() {
    let r = Rig::new("free_word");
    let build = |list: &[(&str, &str)]| {
        Port::<App>::new("t", "1", r.dir.join("port"))
            .options(options().words(list.iter().copied()))
            .action(read("undo", "").run(|_, _| Ok(json!("mine"))))
            .action(change("add", "").run(|s: &mut App, _| {
                s.count += 1;
                Ok(json!({"ok": 1, "code": "busy"}))
            }))
            .action(change("no", "").run(|_, _| Err(Fail::new("busy", "`undo`"))))
            .build()
    };
    let p = build(&[
        ("undo", "revert"),
        ("busy", "later"),
        ("ok", "data"),
        ("data", "ok"),
    ])
    .unwrap();
    let mut a = r.app();
    assert_eq!(ok(&p, &mut a, "undo", json!({})), "mine");
    ok(&p, &mut a, "add", json!({}));
    ok(&p, &mut a, "revert", json!({}));
    assert_eq!(r.app().count, 0);
    let mut line = |action: &str| {
        let mut out = Vec::new();
        p.cli(&mut a, [action.to_string()], &mut out).unwrap();
        asobu_ia_port::serde_json::from_slice::<Value>(&out).unwrap()
    };
    let v = line("add");
    // Two words that swap, and the data untouched.
    assert_eq!(
        (&v["data"], &v["ok"]),
        (&json!(true), &json!({"ok": 1, "code": "busy"}))
    );
    let v = line("no");
    assert_eq!(v["error"], json!({"code": "later", "message": "`undo`"}));
    for bad in [
        // `add` is an action of the app.
        &[("undo", "add")][..],
        &[("follow", "add")],
        &[("unod", "x")],
        &[("undo", "x"), ("undo", "y")],
        &[("undo", "x"), ("wait", "x")],
        &[("undo", "wait")],
        &[("undo", "two words")],
        &[("undo", "--x")],
        &[("undo", "")],
    ] {
        assert_eq!(build(bad).err().unwrap().code, "invalid_setup", "{bad:?}");
    }
    // The name of the revision is free too, if the port does not check it.
    let own = |o: Options| {
        Port::<App>::new("t", "1", r.dir.join("port"))
            .options(o)
            .action(
                change("set", "")
                    .arg(Arg::integer("revision"))
                    .run(|_, c| Ok(json!(c.integer("revision")?))),
            )
            .build()
    };
    let taken = own(options()).err().unwrap();
    assert_eq!(taken.code, "invalid_setup");
    let p = own(options().revision(RevisionCheck::Off)).unwrap();
    assert_eq!(ok(&p, &mut a, "set", json!({"revision": 7})), 7);
    // An empty one is refused there too: the app would take it as not sent.
    assert_eq!(
        code(&p, &mut a, "set", json!({"revision": null})),
        "invalid_argument"
    );
    // The same with an argument of the app. The old word is free for it.
    let with = |new: &'static str, arg: &str| {
        Port::<App>::new("t", "1", r.dir.join("port"))
            .options(options().words([("revision", new)]))
            .action(
                change("add", "")
                    .arg(Arg::text(arg))
                    .run(|_, _| Ok(json!({}))),
            )
            .build()
            .err()
            .map(|e| e.code.into_owned())
    };
    assert_eq!(with("seen", "seen").as_deref(), Some("invalid_setup"));
    assert_eq!(with("seen", "revision"), None);
}

#[test]
fn wait_for_the_person() {
    let r = Rig::new("wait");
    let o = options().follow(Follow::new().check(Duration::from_millis(20)));
    let (p, mut a) = (r.port_with(o), r.app());
    let desk = p.desk().unwrap();
    // Nothing happens.
    let v = wait(&p, &mut a, json!({"seconds": 1}));
    assert_eq!(v["changed"], false);
    // It waited, so there is nothing to explain.
    assert!(v.get("message").is_none(), "{v}");
    // What happened since then comes back at once.
    assert_eq!(code(&p, &mut a, "fire", json!({})), "needs_person");
    let v = wait(&p, &mut a, json!({"seconds": 50, "since": v["mark"]}));
    assert_eq!(
        (&v["changed"], &v["status"]["waiting_for_person"]),
        (&json!(true), &json!(1))
    );
    // And an answer ends the wait.
    thread::scope(|s| {
        s.spawn(|| {
            thread::sleep(Duration::from_millis(200));
            yes(&desk);
        });
        let v = wait(&p, &mut a, json!({"seconds": 50, "since": v["mark"]}));
        assert_eq!(
            (&v["changed"], &v["status"]["waiting_for_person"]),
            (&json!(true), &json!(0))
        );
    });
    assert_eq!(
        code(&p, &mut a, "wait", json!({"seconds": 51})),
        "invalid_argument"
    );
}

/// An app with requests of its own: the port only sees them in `status`. The person may answer before the
/// assistant gets to call `wait`.
#[test]
fn wait_tells_an_answer_to_a_request_of_the_app_given_before() {
    let r = Rig::new("wait_own_requests");
    // What waits, and what was answered.
    let asked: Arc<Mutex<Vec<&'static str>>> = Arc::default();
    let (in_status, in_set) = (asked.clone(), asked.clone());
    let p = Port::<App>::new("t", "1", r.dir.join("port"))
        .options(options().follow(Follow::new().check(Duration::from_millis(20))))
        .action(
            read("status", "")
                .run(move |_: &App, _| Ok(json!({"requests": *in_status.lock().unwrap()}))),
        )
        .action(change("set", "").run(move |_: &mut App, _| {
            in_set.lock().unwrap().push("waiting");
            Err(Fail::new("needs_person", "In the window."))
        }))
        .action(change("bump", "").run(|a: &mut App, _| {
            a.count += 1;
            Ok(json!({}))
        }))
        .action(ask("fire", "").run(|_: &mut App, _| Ok(json!({}))))
        .build()
        .unwrap();
    let mut a = r.app();
    let answer = |say| *asked.lock().unwrap().last_mut().unwrap() = say;
    let new = || {
        let mut s = p.session(false).can_wait(true);
        s.handle(
            &mut r.app(),
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        );
        s
    };
    let go = |s: &mut asobu_ia_port::Session<App>, a: &mut App, name: &str, v: Value| {
        let v = json!({"name": name, "arguments": v});
        let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": v});
        parsed(s.handle(a, &line.to_string()))["result"]["structuredContent"].take()
    };
    let waits = |s: &mut asobu_ia_port::Session<App>, a: &mut App| {
        let start = std::time::Instant::now();
        let v = go(s, a, "wait", json!({"seconds": 1}));
        let whole = start.elapsed() >= Duration::from_secs(1);
        // Either there is something to tell, or it waits all the time.
        assert_eq!(v["data"]["changed"], json!(!whole), "{v}");
        !whole
    };
    let (mut one, mut two) = (new(), new());
    for say in ["accepted", "rejected"] {
        go(&mut one, &mut a, "set", json!({}));
        answer(say);
        // One that asks for too long did not wait.
        let v = go(&mut one, &mut a, "wait", json!({"seconds": 99}));
        assert_eq!(v["error"]["code"], "invalid_argument");
        assert!(waits(&mut one, &mut a), "{say}");
        // Told once. The second waits as always.
        assert!(!waits(&mut one, &mut a));
    }
    // Nobody answers: its own request is no news.
    go(&mut one, &mut a, "set", json!({}));
    assert!(!waits(&mut one, &mut a));
    // The other conversation had nothing refused.
    go(&mut one, &mut a, "set", json!({}));
    answer("accepted");
    assert!(!waits(&mut two, &mut a));
    assert!(waits(&mut one, &mut a));
    // What it already read in `status`, or did itself, is no news either.
    go(&mut one, &mut a, "set", json!({}));
    answer("accepted");
    go(&mut one, &mut a, "status", json!({}));
    assert!(!waits(&mut one, &mut a));
    go(&mut one, &mut a, "set", json!({}));
    go(&mut one, &mut a, "bump", json!({}));
    assert!(!waits(&mut one, &mut a));
    // An answer from before is told whatever it does in between, and so is one that comes after that.
    let between = [
        ("bump", json!({})),
        ("bump", json!({"x": 1})),
        ("set", json!({})),
        ("fire", json!({})),
    ];
    for (action, v) in between {
        go(&mut one, &mut a, "set", json!({}));
        answer("accepted");
        go(&mut one, &mut a, action, v.clone());
        assert!(waits(&mut one, &mut a), "{action} {v}");
        go(&mut one, &mut a, "set", json!({}));
        go(&mut one, &mut a, action, v.clone());
        assert!(!waits(&mut one, &mut a), "{action} {v}");
        go(&mut one, &mut a, "set", json!({}));
        go(&mut one, &mut a, action, v.clone());
        answer("rejected");
        assert!(waits(&mut one, &mut a), "{action} {v}");
    }
    // An answer that comes after reading `status` is news.
    go(&mut one, &mut a, "set", json!({}));
    go(&mut one, &mut a, "status", json!({}));
    answer("rejected");
    assert!(waits(&mut one, &mut a));
    // `since` comes first, whatever was refused.
    let mark = go(&mut one, &mut a, "wait", json!({"seconds": 1}))["data"]["mark"].take();
    go(&mut one, &mut a, "set", json!({}));
    answer("waiting");
    let v = go(
        &mut one,
        &mut a,
        "wait",
        json!({"seconds": 50, "since": mark}),
    );
    assert_eq!(v["data"]["changed"], true);
    // The port's own requests go on as before: only a yes is told at once.
    let desk = p.desk().unwrap();
    go(&mut one, &mut a, "fire", json!({}));
    let q = desk.requests().unwrap().remove(0);
    desk.reject(&q.id).unwrap();
    assert!(!waits(&mut one, &mut a));
}

/// If it is only told to call again, an assistant ends its turn, and nobody sees the yes.
#[test]
fn who_needs_the_person_is_told_to_wait() {
    let r = Rig::new("told_to_wait");
    let mut a = r.app();
    let renamed = || {
        options().words([
            ("wait", "hold"),
            ("seconds", "secs"),
            ("since", "from"),
            ("answered", "said"),
        ])
    };
    let p = r.port_with(renamed());
    let desk = p.desk().unwrap();
    let call = |p: &Port<App>, a: &mut App, waits: bool, name: &str, v: Value| {
        let mut s = p.session(false).can_wait(waits);
        let v = json!({"name": name, "arguments": v});
        parsed(s.handle(a, &modern("tools/call", v)))["result"]["structuredContent"].take()
    };
    let text = |v: Value| {
        assert_eq!(v["error"]["code"], "needs_person", "{v}");
        v["error"]["message"].as_str().unwrap().to_owned()
    };
    let by_line = |a: &mut App| {
        let mut out = Vec::new();
        assert!(!p.cli(a, ["fire".to_string()], &mut out).unwrap());
        text(asobu_ia_port::serde_json::from_slice(&out).unwrap())
    };
    let told =
        "\", twice at most. Only if `said` has their yes, call this again with the same arguments.";
    let mcp = text(call(&p, &mut a, true, "fire", json!({})));
    for said in [mcp.clone(), by_line(&mut a)] {
        assert!(
            said.contains("call `hold` with `secs` 50 and `from` \"") && said.contains(told),
            "{said}"
        );
    }
    // From there, its own request does not end the wait.
    let mark = mcp.split('"').nth(1).unwrap();
    let v = call(&p, &mut a, true, "hold", json!({"secs": 1, "from": mark}));
    assert_eq!(
        (&v["data"]["changed"], &v["data"]["mark"]),
        (&json!(false), &json!(mark))
    );
    // The words of before, if it would answer at once or is not there.
    let before = text(call(&p, &mut a, false, "fire", json!({})));
    assert!(before.contains("once they have accepted") && !before.contains("hold"));
    let off = r.port_with(renamed().follow(Follow::off()));
    assert_eq!(text(call(&off, &mut a, true, "fire", json!({}))), before);
    // By itself, `Port::call` does not say that it can wait.
    let e = p.call(&mut a, &Caller::new(None, "x"), "fire", Map::new());
    assert_eq!(e.unwrap_err().message, before);
    // Nor with a `wait` of the app, which can be for something else. And what the app says is left as it is.
    let theirs = r.finish(
        Port::new("test", "1", r.dir.join("port"))
            .options(options())
            .action(read("wait", "").run(|_: &App, _| Ok(json!({}))))
            .action(
                change("own", "")
                    .run(|_: &mut App, _| Err(Fail::new("needs_person", "In other words."))),
            ),
    );
    assert_eq!(text(call(&theirs, &mut a, true, "fire", json!({}))), before);
    assert_eq!(
        text(call(&theirs, &mut a, true, "own", json!({}))),
        "In other words."
    );
    // As it is told. The yes came before the wait, which does not let the time go by.
    for q in desk.requests().unwrap() {
        desk.accept(&q.id).unwrap();
    }
    let start = std::time::Instant::now();
    let v = call(&p, &mut a, true, "hold", json!({"secs": 50}));
    assert!(start.elapsed() < Duration::from_secs(20));
    assert_eq!(v["data"]["said"][0]["answer"], "accepted", "{v}");
    // An old yes does not end the wait for another request.
    text(call(&p, &mut a, true, "wipe", json!({})));
    let start = std::time::Instant::now();
    let v = call(&p, &mut a, true, "hold", json!({"secs": 1}));
    assert!(start.elapsed() >= Duration::from_secs(1), "{v}");
    assert_eq!(call(&p, &mut a, true, "fire", json!({}))["ok"], true);
}

/// What was asked in a window ends with it, and another one can open before anybody looks.
#[test]
fn who_waits_learns_that_the_request_is_gone() {
    let r = Rig::new("wait_gone");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    assert_eq!(code(&p, &mut a, "fire", json!({})), "needs_person");
    let mark = wait(&p, &mut a, json!({"seconds": 1}))["mark"].take();
    drop(desk);
    let _desk = p.desk().unwrap();
    let v = wait(&p, &mut a, json!({"seconds": 1, "since": mark}));
    assert_eq!((&v["changed"], v.get("message")), (&json!(true), None));
}

#[test]
fn wait_brings_the_answers_of_who_is_waiting() {
    let r = Rig::new("wait_answers");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    let go = |a: &mut App, who: &str, action: &str, v: Value| {
        let who = Caller::new(Some(who), "test").can_wait(true);
        p.call(a, &who, action, args(v)).map(|d| d.data)
    };
    go(&mut a, "ann", "fire", json!({})).unwrap_err();
    go(&mut a, "bob", "wipe", json!({})).unwrap_err();
    let v = go(&mut a, "ann", "wait", json!({"seconds": 1})).unwrap();
    assert_eq!(v["answered"], json!([]));
    // Where the person answers, only for who has something waiting.
    assert!(v["message"].as_str().unwrap().contains("not in this chat"));
    let eve = go(&mut a, "eve", "wait", json!({"seconds": 1})).unwrap();
    assert!(eve.get("message").is_none());
    for q in desk.requests().unwrap() {
        if q.action == "fire" {
            desk.accept(&q.id).unwrap();
        } else {
            desk.reject(&q.id).unwrap();
        }
    }
    let since = json!({"seconds": 9, "since": v["mark"]});
    let mine = go(&mut a, "ann", "wait", since.clone()).unwrap()["answered"].take();
    let after = go(&mut a, "ann", "wait", since.clone()).unwrap();
    assert!(after.get("message").is_none());
    let l = mine.as_array().unwrap();
    assert_eq!(
        (l.len(), &l[0]["action"], &l[0]["answer"]),
        (1, &json!("fire"), &json!("accepted"))
    );
    // The same name by another way is somebody else, and so is nobody.
    for who in [Caller::new(Some("ann"), "other"), Caller::new(None, "test")] {
        let v = p.call(&mut a, &who, "wait", Map::new()).unwrap().data;
        assert_eq!(v["answered"], json!([]));
    }
    let other = go(&mut a, "bob", "wait", since).unwrap()["answered"].take();
    assert_eq!(
        (&other[0]["action"], &other[0]["answer"]),
        (&json!("wipe"), &json!("rejected"))
    );
    // Two that ask for the same are told the same. A list from an older version does not say how each one called.
    let bump = |a: &mut App, who| go(a, who, "maybe", json!({"n": 70})).unwrap_err();
    bump(&mut a, "ann");
    bump(&mut a, "bob");
    bump(&mut a, "bob");
    let q = desk.requests().unwrap().pop().unwrap();
    desk.accept(&q.id).unwrap();
    let last = |a: &mut App, who| {
        let v = go(a, who, "wait", json!({"seconds": 1, "since": "x"})).unwrap();
        v["answered"]
            .as_array()
            .unwrap()
            .last()
            .cloned()
            .unwrap_or_default()["id"]
            .clone()
    };
    assert_eq!(
        (last(&mut a, "ann"), last(&mut a, "bob")),
        (json!(q.id), json!(q.id))
    );
    assert_eq!(last(&mut a, "eve"), json!(null));
    let f = r.dir.join("port/requests.json");
    let old = fs::read_to_string(&f)
        .unwrap()
        .replace(r#""via":"test","#, "");
    fs::write(&f, old).unwrap();
    assert_eq!(
        (last(&mut a, "ann"), last(&mut a, "eve")),
        (json!(q.id), json!(null))
    );
    // Once used, there is nothing to tell.
    go(&mut a, "ann", "fire", json!({})).unwrap();
    go(&mut a, "bob", "maybe", json!({"n": 70})).unwrap();
    let v = go(&mut a, "ann", "wait", json!({"seconds": 1})).unwrap();
    assert_eq!(v["answered"], json!([]));
}

#[test]
fn asking_for_the_same_gives_one_yes_for_one_call() {
    let r = Rig::new("same");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    let go = |a: &mut App, who: usize| {
        let who = Caller::new(Some(&format!("n{who}")), "test");
        let r = p.call(a, &who, "fire", Map::new());
        r.err().map(|e| e.code.into_owned()).unwrap_or_default()
    };
    assert_eq!(go(&mut a, 0), "needs_person");
    let first = desk.requests().unwrap().remove(0);
    for n in 0..30 {
        assert_eq!(go(&mut a, n), "needs_person");
    }
    let l = desk.requests().unwrap();
    // The first and 16 more. It is still one request, as old as it was, and nobody has answered it.
    assert_eq!((l.len(), l[0].asked_by().len()), (1, 17));
    assert_eq!(
        (&l[0].id, l[0].asked_at, l[0].answer, l[0].by.as_str()),
        (&first.id, first.asked_at, Answer::Pending, "n0")
    );
    desk.accept(&first.id).unwrap();
    assert_eq!(go(&mut a, 29), "");
    assert_eq!(go(&mut a, 0), "needs_person");
    assert_eq!(r.fired.load(SeqCst), 1);
}

#[test]
fn an_answer_in_the_middle_of_a_look_is_not_lost() {
    let r = Rig::new("middle");
    let desk = Arc::new(r.port().desk().unwrap());
    let (d, now) = (desk.clone(), Arc::new(AtomicUsize::new(0)));
    let n = now.clone();
    let p: Port<App> = Port::new("t", "1", r.dir.join("port"))
        .options(options())
        .action(read("status", "").run(move |_, _| {
            let l = d.requests()?;
            let waiting = l.iter().filter(|r| r.answer == Answer::Pending).count();
            // The person answers just after it was counted.
            if n.swap(0, SeqCst) == 1 {
                d.accept(&l[0].id)?;
            }
            Ok(json!(waiting))
        }))
        .action(ask("fire", "").run(|_, _| Ok(json!({}))))
        .build()
        .unwrap();
    let mut a = r.app();
    assert_eq!(code(&p, &mut a, "fire", json!({})), "needs_person");
    let v = wait(&p, &mut a, json!({"seconds": 1}));
    assert_eq!(v["status"], 1);
    now.store(1, SeqCst);
    let v = wait(&p, &mut a, json!({"seconds": 1, "since": v["mark"]}));
    assert_eq!((&v["changed"], &v["status"]), (&json!(true), &json!(0)));
}

#[test]
fn a_status_of_the_app_that_changes_things_is_not_run_by_waiting() {
    let r = Rig::new("own_status");
    let n = Arc::new(AtomicUsize::new(0));
    let m = n.clone();
    let quick = Follow::new().check(Duration::from_millis(20));
    let p: Port<App> = Port::new("t", "1", r.dir.join("port"))
        .options(options().follow(quick))
        .action(
            change("status", "Sets my status")
                .outside_state()
                .run(move |_, _| {
                    m.fetch_add(1, SeqCst);
                    Ok(json!({}))
                }),
        )
        .action(read("follow", "").run(|_, _| Ok(json!("mine"))))
        .build()
        .unwrap();
    let mut a = r.app();
    assert_eq!(wait(&p, &mut a, json!({"seconds": 1}))["changed"], false);
    assert_eq!(n.load(SeqCst), 0);
    // `follow` is the app's own here, and `help` does not say otherwise.
    assert_eq!(ok(&p, &mut a, "follow", json!({})), "mine");
    assert!(ok(&p, &mut a, "help", json!({})).get("follow").is_none());
}

#[test]
fn follow_says_when_it_can_be_changed_and_starts_even_if_it_cannot_be_read() {
    let r = Rig::new("follow_can");
    let busy = Arc::new(AtomicUsize::new(1));
    let b = busy.clone();
    let quick = Follow::new().check(Duration::from_millis(20));
    let p = r.port_with(options().follow(quick));
    let mut a = r.app().can_change(move |_| match b.load(SeqCst) {
        0 => Ok(()),
        _ => Err(Fail::new("job_running", "")),
    });
    fs::write(r.dir.join("data.json"), "{").unwrap();
    let mut out = Vec::new();
    thread::scope(|s| {
        s.spawn(|| {
            thread::sleep(Duration::from_millis(300));
            fs::remove_file(r.dir.join("data.json")).unwrap();
            thread::sleep(Duration::from_millis(300));
            busy.store(0, SeqCst);
        });
        let line = ["follow", "seconds=1"].map(String::from);
        assert!(p.cli(&mut a, line, &mut out).unwrap());
    });
    let l: Vec<Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| asobu_ia_port::serde_json::from_str(l).unwrap())
        .collect();
    let events: Vec<&str> = l.iter().map(|v| v["event"].as_str().unwrap()).collect();
    assert_eq!(events, ["error", "change", "change", "end"]);
    assert_eq!(l[1]["data"]["cannot_change_because"]["code"], "job_running");
    assert_eq!(l[2]["data"]["can_now"]["change"], true);
}

#[test]
fn a_session_inside_a_window_does_not_stop_it() {
    let r = Rig::new("session_wait");
    let (p, mut a) = (r.port(), r.app());
    let hello = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
    let ask = r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"wait","arguments":{"seconds":5}}}"#;
    let mut s = p.session(false);
    s.handle(&mut a, hello);
    let start = std::time::Instant::now();
    let v = parsed(s.handle(&mut a, ask));
    let data = &v["result"]["structuredContent"]["data"];
    assert_eq!(data["changed"], false);
    assert!(start.elapsed() < Duration::from_secs(1));
    // It says that it did not wait, or the assistant takes it for a failure.
    let told = "did not wait. That is not a failure";
    assert!(data["message"].as_str().unwrap().contains(told), "{data}");
    // With a request waiting, it says both things.
    let desk = p.desk().unwrap();
    let who = Caller::new(None, "mcp");
    let look = |a: &mut App, v: Value| p.call(a, &who, "wait", args(v)).unwrap().data;
    let fire = p.call(&mut a, &who, "fire", Map::new());
    assert_eq!(fire.unwrap_err().code, "needs_person");
    let v = look(&mut a, json!({"seconds": 5}));
    let message = v["message"].as_str().unwrap();
    assert!(
        message.contains("has not answered yet") && message.contains(told),
        "{v}"
    );
    // When there is something to tell, it would have come back at once anyway.
    yes(&desk);
    for with in [json!({"seconds": 5}), json!({"since": v["mark"]})] {
        let v = look(&mut a, with);
        assert_eq!(v["answered"][0]["answer"], "accepted", "{v}");
        assert!(v.get("message").is_none(), "{v}");
    }
}

/// Only what is required.
#[derive(Default)]
struct Bare(u64);
impl State for Bare {
    type Before = u64;
    fn before(&self) -> u64 {
        self.0
    }
    fn rollback(&mut self, b: u64) {
        self.0 = b;
    }
    fn reload(&mut self) -> Result<(), Fail> {
        Ok(())
    }
    fn save(&mut self) -> Result<(), Fail> {
        Ok(())
    }
}

#[test]
fn a_change_is_told_even_without_snapshots() {
    let r = Rig::new("bare");
    let p = Port::new("t", "1", r.dir.join("port"))
        .action(change("up", "").run(|s: &mut Bare, _| {
            s.0 += 1;
            Ok(json!({}))
        }))
        .build()
        .unwrap();
    let mut s = Bare::default();
    let who = Caller::new(None, "test");
    let mark = p.call(&mut s, &who, "wait", Map::new()).unwrap().data["mark"].clone();
    p.call(&mut s, &who, "up", Map::new()).unwrap();
    let v = p.call(&mut s, &who, "wait", args(json!({"since": mark})));
    assert_eq!(v.unwrap().data["changed"], true);
}

#[test]
fn following_when_the_app_has_its_own() {
    let r = Rig::new("follow_own");
    let only = options().access(|_| Access::Only(vec!["show".into()]));
    let p: Port<App> = Port::new("t", "1", r.dir.join("port"))
        .options(only)
        .action(read("status", "").run(|_, _| Ok(json!("mine"))))
        .action(read("wait", "").run(|_, _| Ok(json!("mine"))))
        .action(read("show", "").run(|_, _| Ok(json!(1))))
        .build()
        .unwrap();
    let (mut a, mut out) = (r.app(), Vec::new());
    // The app's own `status` is not for this one, so there is nothing to follow.
    let line = ["follow", "seconds=1"].map(String::from);
    assert!(!p.cli(&mut a, line, &mut out).unwrap());
    let out = String::from_utf8(out).unwrap();
    assert!(
        out.lines().count() == 1 && out.contains("not_allowed"),
        "{out}"
    );
    let help = ok(&p, &mut a, "help", json!({}));
    let text = help["follow"].as_str().unwrap();
    assert!(text.contains("ai follow") && !text.contains("wait"));
}

#[test]
fn the_process_of_an_assistant_does_wait() {
    let r = Rig::new("really_waits");
    let (p, mut a) = (r.port(), r.app());
    let start = std::time::Instant::now();
    let line = ["wait", "seconds=1"].map(String::from);
    assert!(p.cli(&mut a, line, &mut Vec::new()).unwrap());
    assert!(start.elapsed() >= Duration::from_secs(1));
    let start = std::time::Instant::now();
    let lines = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"wait","arguments":{"seconds":1}}}"#,
        "\n"
    );
    let mut out = Vec::new();
    p.mcp(&mut a, false, lines.as_bytes(), &mut out).unwrap();
    assert!(String::from_utf8(out).unwrap().contains("changed"));
    assert!(start.elapsed() >= Duration::from_secs(1));
}

/// This test starts itself again: the first argument of that process is its name.
#[test]
fn other_words_to_start() {
    const AI: &str = "other_words_to_start";
    let r = Rig::new(if std::env::var_os("START_WORDS").is_some() {
        "start_child"
    } else {
        "start"
    });
    let robot = || options().start_words(AI, "robot-mcp");
    if std::env::var_os("START_WORDS").is_some() {
        assert!(
            r.port().run_from_args(&mut r.app()).is_none(),
            "it is for the app"
        );
        assert!(r.port_with(robot()).run_from_args(&mut r.app()).is_some());
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([AI, "--exact", "--nocapture"])
        .env("START_WORDS", "1")
        .output()
        .unwrap();
    let out = String::from_utf8(out.stdout).unwrap();
    let line = out
        .lines()
        .find_map(|l| l.find("{\"").map(|i| &l[i..]))
        .expect(&out);
    // It is ours, so it is read as ours: `--exact` is not an option of the port.
    let v: Value = serde_json::from_str(line).unwrap();
    assert_eq!(v["error"]["code"], "invalid_argument");
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains(&format!("Use: {AI} [--name"))
    );
    assert!(out.contains("1 passed"), "{out}");

    // Everything that tells how to start says it, and nothing else changes.
    let mut help = ok(&r.port_with(robot()), &mut r.app(), "help", json!({}));
    let text = help.to_string();
    assert!(
        text.contains(&format!("`{AI} follow`")) && !text.contains(" ai "),
        "{text}"
    );
    let usual = ok(&r.port(), &mut r.app(), "help", json!({}));
    assert!(
        usual["command_line"][0]
            .as_str()
            .unwrap()
            .starts_with("With spaces: ai ACTION")
    );
    for k in ["follow", "command_line"] {
        help[k] = usual[k].clone();
    }
    assert_eq!(help, usual);

    // An assistant that tries the program without them, with the window open, is told too.
    let _desk = r.port().desk().unwrap();
    for (p, ai, mcp) in [
        (r.port(), "ai", "mcp"),
        (r.port_with(robot()), AI, "robot-mcp"),
    ] {
        let e = p.desk().err().unwrap();
        assert_eq!(e.code, "window_open");
        assert_eq!(
            e.message,
            format!(
                "Another window of this app is already open. An assistant does not open one: it starts this program with `{ai}` or `{mcp}`."
            )
        );
    }

    for (ai, mcp) in [("x", "x"), ("", "m"), ("a b", "m"), ("ai", "-m")] {
        let p: Result<Port<App>, _> = Port::new("t", "1", r.dir.join("bad"))
            .options(options().start_words(ai, mcp))
            .build();
        assert_eq!(p.err().unwrap().code, "invalid_setup");
    }
}

/// Gives what to type, from what is on the screen.
type Line = Box<dyn FnMut(&str) -> String + Send>;
/// Types the lines one by one, each after the console has shown what came before.
struct Typing {
    lines: std::vec::IntoIter<Line>,
    screen: Screen,
}
#[derive(Clone, Default)]
struct Screen(Arc<Mutex<Vec<u8>>>);
impl Screen {
    fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}
impl io::Write for Screen {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl io::Read for Typing {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        unreachable!("it is read by lines")
    }
}
impl io::BufRead for Typing {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        unreachable!("it is read by lines")
    }
    fn consume(&mut self, _: usize) {}
    fn read_line(&mut self, line: &mut String) -> io::Result<usize> {
        if let Some(f) = self.lines.next().as_mut() {
            *line = f(&self.screen.text()) + "\r\n";
        }
        Ok(line.len())
    }
}
fn typed(s: &'static str) -> Line {
    Box::new(move |_| s.into())
}
fn typing(lines: Vec<Line>) -> (Typing, Screen) {
    let screen = Screen::default();
    let lines = lines.into_iter();
    (
        Typing {
            lines,
            screen: screen.clone(),
        },
        screen,
    )
}

#[test]
fn a_console_ready_to_use() {
    let r = Rig::new("console");
    let (p, mut a, desk) = (r.port(), r.app(), r.port().desk().unwrap());
    let wipe = move || code_or_ok(&p, &mut r.app(), "wipe", json!({}));
    let (w1, w2, w3, w4) = (wipe.clone(), wipe.clone(), wipe.clone(), wipe);
    let (input, screen) = typing(vec![
        typed("put milk"),
        typed("put \u{1b}[2Jbread"),
        Box::new(move |_| {
            assert_eq!(w1(), "needs_person");
            String::new()
        }),
        // A number that is not there is not the only one that waits.
        typed("yes 2"),
        typed("yes 0"),
        typed("yes -1"),
        typed("yes 99999999999999999999999999"),
        typed("yes 1 2"),
        typed("y"),
        typed("no 1"),
        Box::new(move |_| {
            assert_eq!(w2(), "rejected_by_person");
            "yes 1".into()
        }),
        Box::new(move |_| {
            assert_eq!(w3(), "ok");
            // It was used, and its number is of nobody else.
            "yes 1".into()
        }),
        typed("undo"),
        Box::new(move |s| {
            assert!(s.ends_with("* milk\n* \\u{1b}[2Jbread\n> "), "{s}");
            assert_eq!(w4(), "needs_person");
            String::new()
        }),
        typed("yes 1"),
        typed("never 2"),
        typed("yes 2"),
        typed("yes 3"),
        typed("allow 3"),
        typed("undo 7"),
        typed("quit"),
        typed("put never"),
    ]);
    desk.console()
        .show(|a: &App| a.items.iter().map(|i| format!("* {i}")).collect())
        .command("put", "ITEM", |desk, a, item| {
            desk.change(a, "put", |a| {
                a.items.push(item.into());
                Ok(())
            })
        })
        .run_with(&mut a, input, screen.clone())
        .unwrap();
    assert_eq!(a.items, ["milk", "\u{1b}[2Jbread"]);
    assert!(desk.blocked().unwrap().is_empty());
    let s = screen.text();
    assert!(s.starts_with("put ITEM | yes NUMBER | no NUMBER"), "{s}");
    assert!(!s.contains('\u{1b}'));
    assert_eq!(s.matches("Say which one").count(), 5, "{s}");
    assert_eq!(s.matches("no such command").count(), 1);
    assert_eq!(s.matches("not there any more").count(), 3);
    // It is shown after each Enter. If it came while the console waited for a line, also at that moment.
    let told = |t: &&str| t.contains("An assistant asks") && t.contains("[2] WAITING FOR YOU");
    let told = s.split("\n> ").filter(told).count();
    assert!(told <= 1, "{s}");
    assert_eq!(s.matches("[2] WAITING FOR YOU").count(), 2 + told, "{s}");
    assert!(s.contains("[3] never asked again: wipe"));
    assert!(s.contains("You said that you do not want to be asked"));
    assert!(s.contains("nothing goes after it"));
}

#[test]
fn a_console_keeps_the_pause_and_never_accepts_at_the_end() {
    let r = Rig::new("console_pause");
    let p = r.port_with(Options::new());
    let (mut a, desk) = (r.app(), p.desk().unwrap());
    let q = p.clone();
    let mut other = r.app();
    let (input, screen) = typing(vec![
        // It comes while the person types, and what is typed blindly does not count.
        Box::new(move |_| {
            assert_eq!(code(&q, &mut other, "wipe", json!({})), "needs_person");
            thread::sleep(Duration::from_millis(400));
            "yes 1".into()
        }),
        typed("yes"),
        typed("no"),
    ]);
    desk.console()
        .run_with(&mut a, input, screen.clone())
        .unwrap();
    let s = screen.text();
    assert_eq!(s.matches("An assistant asks for something").count(), 1);
    // Neither with the number nor without it, and a no without it does not count either.
    assert!(s.contains("only a moment ago"), "{s}");
    assert_eq!(s.matches("so that was not used").count(), 2, "{s}");
    assert_eq!(desk.requests().unwrap()[0].answer, Answer::Pending);

    // With the pause, it counts.
    let (input, screen) = typing(vec![Box::new(|_| {
        thread::sleep(Duration::from_millis(900));
        "yes".into()
    })]);
    desk.console().run_with(&mut a, input, screen).unwrap();
    assert_eq!(desk.requests().unwrap()[0].answer, Answer::Accepted);
}

/// The second yes of somebody in a hurry is not for the request that comes after the one they accepted.
#[test]
fn a_second_yes_does_not_accept_what_has_just_come() {
    let r = Rig::new("console_hurry");
    let p = r.port_with(Options::new());
    let (mut a, desk) = (r.app(), p.desk().unwrap());
    assert_eq!(code(&p, &mut a, "wipe", json!({})), "needs_person");
    let mut other = r.app();
    let (input, screen) = typing(vec![
        Box::new(|_| {
            thread::sleep(Duration::from_millis(900));
            "yes".into()
        }),
        Box::new(move |s| {
            assert!(s.contains("[1] accepted"), "{s}");
            let v = json!({"only": "x"});
            assert_eq!(code(&p, &mut other, "wipe", v), "needs_person");
            thread::sleep(Duration::from_millis(400));
            "yes".into()
        }),
    ]);
    desk.console()
        .run_with(&mut a, input, screen.clone())
        .unwrap();
    let s = screen.text();
    assert!(s.contains("[2] WAITING FOR YOU"), "{s}");
    assert_eq!(s.matches("so that was not used").count(), 1, "{s}");
    let l: Vec<_> = desk.requests().unwrap().iter().map(|r| r.answer).collect();
    assert_eq!(l, [Answer::Accepted, Answer::Pending]);
}

#[test]
fn words_of_an_assistant_cannot_pass_for_the_console() {
    let r = Rig::new("console_quotes");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    let fake = format!("x\"\n[2] WAITING{}\u{1b}[2Jyes 2", " ".repeat(90));
    let args = json!({"reason": fake}).as_object().unwrap().clone();
    let who = Caller::new(Some("a\"\n> b"), "cli");
    assert!(p.call(&mut a, &who, "wipe", args).is_err());
    let (input, screen) = typing(vec![typed("yes 2")]);
    desk.console()
        .run_with(&mut a, input, screen.clone())
        .unwrap();
    let s = screen.text();
    assert_eq!(s.matches("\nYour answer: yes | no\n> ").count(), 2, "{s}");
    let at = s.find("[1] WAITING FOR YOU: wipe\n    ").unwrap();
    let lines: Vec<&str> = s[at..].lines().skip(1).collect();
    let by = lines.iter().position(|l| l.contains("asked by")).unwrap();
    assert_eq!(lines[by], r#"    asked by "a\"> b""#);
    assert!(lines[by + 1].starts_with(r#"    it says: "x\"[2] WAITING  "#));
    assert!(lines[by + 2].starts_with("    | ") && lines[by + 2].ends_with(r#"[2Jyes 2""#));
    assert!(lines[by + 4].starts_with("> ") && s.contains("Say which one"));
    assert_eq!(desk.requests().unwrap()[0].answer, Answer::Pending);
}

/// It would be the terminal that starts another line, and then a text could start it as it likes.
#[test]
fn a_long_text_cannot_start_a_line() {
    let r = Rig::new("console_long");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    let fakes = ["x", "\u{e9}", "\u{6f22}"]
        .map(|c| (c.repeat(37) + &" ".repeat(43)).repeat(3) + "[1] WAITING");
    for only in &fakes {
        assert_eq!(
            code(&p, &mut a, "wipe", json!({"only": only})),
            "needs_person"
        );
    }
    let (input, screen) = typing(vec![]);
    desk.console()
        .show(|_| fakes.to_vec())
        .run_with(&mut a, input, screen.clone())
        .unwrap();
    let s = screen.text();
    let mut whole = 0;
    for line in s.lines().skip(1) {
        let wide: usize = line.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
        assert!(wide <= 76, "{line}");
        whole += usize::from(line.starts_with("[1] WAITING"));
    }
    assert_eq!(whole, 1, "{s}");
    // Nothing is missing.
    let joined = s.replace("\n    | ", "").replace("\n| ", "");
    for f in &fakes {
        assert_eq!(joined.matches(f.as_str()).count(), 2);
    }
}

/// An answer without a number is only for the one request that the person had in front.
#[test]
fn an_answer_without_a_number_is_for_what_was_on_the_screen() {
    let r = Rig::new("console_bare");
    let (p, mut a, desk) = (r.port(), r.app(), r.port().desk().unwrap());
    let list = r.dir.join("port/requests.json");
    // While the person has something half typed.
    let asks = move |only: &str| {
        let v = json!({"only": only});
        assert_eq!(code(&p, &mut r.app(), "wipe", v), "needs_person");
        thread::sleep(Duration::from_millis(400));
    };
    let (a1, a2, a3) = (asks.clone(), asks.clone(), asks);
    let (input, screen) = typing(vec![
        // Nothing waits.
        typed("yes"),
        // It shows itself, whole, and that is enough to answer.
        Box::new(move |_| {
            a1("one");
            "yes".into()
        }),
        Box::new(move |s| {
            assert!(s.contains("\n[1] WAITING FOR YOU: wipe\n"), "{s}");
            assert!(s.contains("\n    only: \"one\"\n"), "{s}");
            assert!(s.contains("[1] accepted: wipe"), "{s}");
            a2("two");
            String::new()
        }),
        // The one in front goes, and the answer is for nobody.
        Box::new(move |_| {
            let text = fs::read_to_string(&list).unwrap();
            assert!(text.contains("\"pending\""), "{text}");
            fs::write(&list, text.replace("\"pending\"", "\"rejected\"")).unwrap();
            "yes".into()
        }),
        Box::new(move |s| {
            assert_eq!(s.matches("so that was not used").count(), 1, "{s}");
            a3("three");
            String::new()
        }),
        typed("never"),
        typed("allow"),
        typed("no"),
        Box::new(move |s| {
            assert!(s.contains("[3] refused: wipe"), "{s}");
            String::new()
        }),
    ]);
    desk.console()
        .run_with(&mut a, input, screen.clone())
        .unwrap();
    let s = screen.text();
    assert_eq!(s.matches("Say which one").count(), 3, "{s}");
}

/// Another one takes the place of the one in front while the person types, or comes beside it.
#[test]
fn an_answer_without_a_number_does_not_pass_to_another_request() {
    for (name, gone) in [("console_other", true), ("console_beside", false)] {
        let r = Rig::new(name);
        let (p, mut a, desk) = (r.port(), r.app(), r.port().desk().unwrap());
        assert_eq!(code(&p, &mut a, "wipe", json!({})), "needs_person");
        let (list, mut other) = (r.dir.join("port/requests.json"), r.app());
        let ask = move |a: &mut App, only: &str| {
            let v = json!({"only": only});
            assert_eq!(code(&p, a, "wipe", v), "needs_person");
        };
        let mut later = r.app();
        let ask_later = ask.clone();
        let (input, screen) = typing(vec![
            Box::new(move |_| {
                if gone {
                    let text = fs::read_to_string(&list).unwrap();
                    fs::write(&list, text.replace("\"pending\"", "\"rejected\"")).unwrap();
                }
                ask(&mut other, "x");
                thread::sleep(Duration::from_millis(400));
                "yes".into()
            }),
            // After that, the next ones do not show themselves for a while, and they count all the same.
            Box::new(move |s| {
                assert_eq!(s.matches("asks for something").count(), 1, "{s}");
                ask_later(&mut later, "y");
                thread::sleep(Duration::from_millis(400));
                if gone { "no" } else { "yes" }.into()
            }),
            Box::new(|s| {
                assert_eq!(s.matches("asks for something").count(), 1, "{s}");
                "yes".into()
            }),
            typed("yes 2"),
        ]);
        desk.console()
            .run_with(&mut a, input, screen.clone())
            .unwrap();
        let s = screen.text();
        assert_eq!(s.matches("so that was not used").count(), 2, "{s}");
        assert_eq!(s.matches("Say which one").count(), 1, "{s}");
        assert!(
            s.contains("\nYour answer: yes NUMBER | no NUMBER\n> "),
            "{s}"
        );
        let l: Vec<_> = desk.requests().unwrap().iter().map(|r| r.answer).collect();
        let first = if gone {
            Answer::Rejected
        } else {
            Answer::Pending
        };
        assert_eq!(l, [first, Answer::Accepted, Answer::Pending], "{s}");
    }
}

/// What was answered before is not said again, but it is still there for who asks.
#[test]
fn a_console_shows_only_what_matters_now() {
    let r = Rig::new("console_brief");
    let (p, mut a, desk) = (r.port(), r.app(), r.port().desk().unwrap());
    let ask = |only: &'static str| {
        let (p, mut other) = (p.clone(), r.app());
        move || {
            let v = json!({"only": only});
            assert_eq!(code(&p, &mut other, "wipe", v), "needs_person");
        }
    };
    ask("a")();
    ask("b")();
    let mut c = ask("c");
    let (input, screen) = typing(vec![
        typed("yes 1"),
        // Another comes with one answered and one waiting.
        Box::new(move |_| {
            c();
            thread::sleep(Duration::from_millis(400));
            "no 2".into()
        }),
        typed("no"),
        // Nothing waits, so there is nothing to choose.
        typed("yes"),
        typed(""),
    ]);
    desk.console()
        .show(|_| vec!["MY STATE".into()])
        .run_with(&mut a, input, screen.clone())
        .unwrap();
    let s = screen.text();
    let parts: Vec<&str> = s.split("\n> ").collect();
    let what = |part: &str| {
        let mark = |t: &str| {
            if part.contains(t) {
                t.to_owned()
            } else {
                String::new()
            }
        };
        ["MY STATE", "[1] ", "[2] ", "[3] ", "Not done yet"]
            .map(mark)
            .concat()
    };
    let l: Vec<String> = parts.iter().map(|p| what(p)).collect();
    assert_eq!(
        l,
        [
            "MY STATE[1] [2] ",
            "[1] [2] Not done yet",
            "[2] [3] ",
            "[2] [3] ",
            "[3] ",
            "[1] [2] [3] Not done yet",
            "MY STATE[1] [2] [3] Not done yet",
            "",
        ],
        "{s}"
    );
    assert!(parts[1].contains("[1] accepted") && parts[1].contains("[2] WAITING"));
    assert!(parts[3].contains("[2] refused") && parts[4].contains("[3] refused"));
}

/// A command of the app works with what there is now, also if the state was not shown again.
#[test]
fn a_command_after_a_short_view_sees_what_changed() {
    let r = Rig::new("console_fresh");
    let (p, mut a, mut other) = (r.port(), r.app(), r.app());
    let desk = p.desk().unwrap();
    let seen = Mutex::new(Vec::new());
    let ask = p.clone();
    let (input, screen) = typing(vec![
        Box::new(move |_| {
            ok(&ask, &mut other, "rename", json!({"name": "new"}));
            assert_eq!(code(&ask, &mut other, "wipe", json!({})), "needs_person");
            thread::sleep(Duration::from_millis(400));
            "peek".into()
        }),
        typed("quit"),
    ]);
    desk.console()
        .show(|_| vec!["MY STATE".into()])
        .command("peek", "", |_, a, _| {
            seen.lock().unwrap().push(a.name.clone());
            Ok(())
        })
        .run_with(&mut a, input, screen.clone())
        .unwrap();
    let s = screen.text();
    // The view before the command was the short one.
    let short = s.split("\n> ").nth(1).unwrap();
    assert!(short.contains("[1] ") && !short.contains("MY STATE"), "{s}");
    assert_eq!(*seen.lock().unwrap(), ["new"]);
}

#[test]
fn a_console_says_who_is_connected_only_when_it_changes() {
    let r = Rig::new("console_who");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    let mut s = p.session(false);
    s.handle(&mut a, &modern("server/discover", json!({})))
        .unwrap();
    let mut s = Some(s);
    let (input, screen) = typing(vec![
        typed(""),
        typed(""),
        Box::new(move |t| {
            assert_eq!(t.matches("Connected: \"tester\"\n").count(), 1, "{t}");
            drop(s.take());
            String::new()
        }),
        typed(""),
    ]);
    desk.console()
        .run_with(&mut a, input, screen.clone())
        .unwrap();
    let t = screen.text();
    assert_eq!(t.matches("Connected: ").count(), 2, "{t}");
    assert_eq!(t.matches("Connected: nobody\n").count(), 1, "{t}");
}

/// What was half typed is still in the terminal, so an answer with its number is for that one.
#[test]
fn a_request_that_comes_keeps_what_was_half_typed() {
    let r = Rig::new("console_notice");
    let (p, mut a, desk) = (r.port(), r.app(), r.port().desk().unwrap());
    assert_eq!(code(&p, &mut a, "wipe", json!({})), "needs_person");
    let mut other = r.app();
    let (input, screen) = typing(vec![
        Box::new(move |_| {
            let v = json!({"only": "x"});
            assert_eq!(code(&p, &mut other, "wipe", v), "needs_person");
            thread::sleep(Duration::from_millis(400));
            "yes 1".into()
        }),
        typed("no 2"),
        typed("no 1"),
    ]);
    desk.console()
        .run_with(&mut a, input, screen.clone())
        .unwrap();
    assert!(screen.text().contains("[1] accepted") && screen.text().contains("[2] refused"));
    // A line that was cut is not used: it could be the start of `yes 12`.
    let input = io::BufReader::new(&b"yes 1"[..]);
    desk.console().run_with(&mut a, input, io::sink()).unwrap();
    assert_eq!(desk.requests().unwrap()[0].answer, Answer::Rejected);
}

#[test]
fn a_console_ends_if_it_cannot_read() {
    struct Broken(io::ErrorKind);
    impl io::Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(self.0.into())
        }
    }
    let r = Rig::new("console_broken");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    assert_eq!(code(&p, &mut a, "wipe", json!({})), "needs_person");
    for kind in [io::ErrorKind::Other, io::ErrorKind::InvalidData] {
        let input = io::BufReader::new(Broken(kind));
        let e = desk.console().run_with(&mut a, input, io::sink());
        assert_eq!(e.unwrap_err().code, "io_error");
    }
    assert_eq!(desk.requests().unwrap()[0].answer, Answer::Pending);
}

#[test]
fn a_console_with_other_words() {
    let r = Rig::new("console_words");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    assert_eq!(code(&p, &mut a, "wipe", json!({})), "needs_person");
    let (input, screen) = typing(vec![
        typed("yes 1"),
        typed("never"),
        typed("ok"),
        typed("end"),
    ]);
    desk.console()
        .words([("yes", "ok"), ("quit", "end"), ("pending", "YOUR TURN")])
        .words([("which_one", "Which?"), ("unknown_command", "What?")])
        .words([("not_asked", "quiet:")])
        .run_with(&mut a, input, screen.clone())
        .unwrap();
    let s = screen.text();
    assert!(s.starts_with("ok NUMBER | no NUMBER"), "{s}");
    assert!(s.contains("[1] YOUR TURN") && s.contains("Which?\n") && s.contains("What?\n"));
    assert_eq!(desk.requests().unwrap()[0].answer, Answer::Accepted);

    let mut bad = |c: asobu_ia_port::Console<'_, App>| {
        let (input, screen) = typing(vec![typed("yes 1")]);
        let e = c.run_with(&mut a, input, screen.clone()).unwrap_err();
        assert_eq!((&*e.code, &*screen.text()), ("invalid_setup", ""));
    };
    bad(desk.console().words([("yess", "ok")]));
    bad(desk.console().words([("yes", "no")]));
    bad(desk.console().words([("yes", "")]));
    bad(desk.console().command("yes", "", |_, _, _| Ok(())));
    let own = |name| desk.console().command(name, "", |_, _, _| Ok(()));
    bad(own("ok").words([("yes", "ok")]));
    bad(desk.console().command("two words", "", |_, _, _| Ok(())));
}

/// This test starts itself again, without a terminal.
#[test]
fn a_console_needs_a_person() {
    if std::env::var_os("NO_PERSON").is_some() {
        let r = Rig::new("console_child");
        let (p, mut a) = (r.port(), r.app());
        assert_eq!(code(&p, &mut a, "wipe", json!({})), "window_closed");
        let desk = p.desk().unwrap();
        assert_eq!(code(&p, &mut a, "wipe", json!({})), "needs_person");
        let e = desk.console().run(&mut a).unwrap_err();
        assert!(e.message.contains("`ai`"), "{e}");
        assert_eq!(e.code, "no_person");
        assert_eq!(desk.requests().unwrap()[0].answer, Answer::Pending);
        // What was sent is still there: nobody read it.
        assert_eq!(io::read_to_string(io::stdin()).unwrap(), "yes 1\n");
        return;
    }
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["a_console_needs_a_person", "--exact", "--nocapture"])
        .env("NO_PERSON", "1")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    io::Write::write_all(&mut child.stdin.take().unwrap(), b"yes 1\n").unwrap();
    let out = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    assert!(out.contains("1 passed"), "{out}");
}

/// `status` is for whoever asks: it cannot say yes to what will be refused.
#[test]
fn status_counts_what_the_app_lets_each_one_do() {
    let r = Rig::new("status_access");
    let p = r.port_with(options().access(|who| match who.name() {
        Some("reader") => Access::ReadOnly,
        Some("looks") => Access::Only(vec!["show".into()]),
        Some("adds") => Access::Only(vec!["add".into()]),
        _ => Access::All,
    }));
    let mut a = r.app();
    let mut can = |name| {
        let who = Caller::new(Some(name), "cli");
        let v = p.call(&mut a, &who, "status", Map::new()).unwrap().data;
        (
            v["can_now"]["change"].clone(),
            v["cannot_change_because"]["code"].clone(),
        )
    };
    let no = (json!(false), json!("not_allowed"));
    assert_eq!((can("reader"), can("looks")), (no.clone(), no));
    let yes = (json!(true), Value::Null);
    assert_eq!((can("adds"), can("any")), (yes.clone(), yes));
}

#[test]
fn undo_can_say_why() {
    let r = Rig::new("undo_reason");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    assert_eq!(code_or_ok(&p, &mut a, "add", json!({"item": "x"})), "ok");
    assert_eq!(code_or_ok(&p, &mut a, "wipe", json!({})), "needs_person");
    desk.accept(&desk.requests().unwrap()[0].id).unwrap();
    assert_eq!(code_or_ok(&p, &mut a, "wipe", json!({})), "ok");
    let why = json!({"reason": "it was a mistake"});
    assert_eq!(code_or_ok(&p, &mut a, "undo", why), "needs_person");
    let q = desk.requests().unwrap().remove(0);
    assert_eq!((&*q.action, &*q.reason), ("undo", "it was a mistake"));
    assert!(!q.text().contains("mistake"), "they are its own words");
    // Another reason is the same request, also after a no.
    desk.reject(&q.id).unwrap();
    let other = json!({"reason": "please ".repeat(100)});
    assert_eq!(code_or_ok(&p, &mut a, "undo", other), "rejected_by_person");
    assert_eq!(desk.requests().unwrap().len(), 1);
    desk.accept(&q.id).unwrap();
    assert_eq!(code_or_ok(&p, &mut a, "undo", json!({"reason": "x"})), "ok");
}

#[test]
fn help_asks_for_a_revision_only_if_it_is_used() {
    let r = Rig::new("help_revision");
    let rules = |o: Options| {
        let p = r.port_with(o);
        let done = p.call(&mut r.app(), &Caller::new(None, "cli"), "help", Map::new());
        done.unwrap().data["rules"].to_string()
    };
    assert!(rules(options()).contains("`revision`"));
    assert!(!rules(options().revision(RevisionCheck::Off)).contains("`revision`"));
}

/// What another version wrote is not a permission, and it is not lost either.
#[test]
fn a_folder_of_another_version_is_left_alone() {
    let r = Rig::new("other_version");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    assert_eq!(code_or_ok(&p, &mut a, "add", json!({"item": "x"})), "ok");
    assert_eq!(code_or_ok(&p, &mut a, "wipe", json!({})), "needs_person");
    desk.accept(&desk.requests().unwrap()[0].id).unwrap();
    let key = r.dir.join("port/key");
    let ours = fs::read_to_string(&key).unwrap();
    let id = ours.strip_prefix("1 ").expect("the version goes first");
    // All of it but the empty files of the locks.
    let all = |r: &Rig| {
        let l = fs::read_dir(r.dir.join("port"))
            .unwrap()
            .map(|e| e.unwrap());
        let l =
            l.filter(|e| e.path().is_file() && e.path().extension().is_none_or(|x| x != "lock"));
        let mut l: Vec<_> = l
            .map(|e| (e.file_name(), fs::read(e.path()).unwrap()))
            .collect();
        l.sort();
        l
    };
    let open = || Port::<App>::new("t", "1", r.dir.join("port")).build();
    let others = ["2", "10", "0", "-1"].map(|v| format!("{v} {id}"));
    for other in others.into_iter().chain([id.into(), "2 {}".into()]) {
        fs::write(&key, &other).unwrap();
        let before = all(&r);
        let e = open().err().expect("another version");
        assert_eq!(e.code, "other_version", "{other}");
        assert!(e.message.contains("port"), "it says which folder: {e}");
        // Nor does a program that was already open go on, with a yes that is there.
        assert_eq!(code_or_ok(&p, &mut a, "wipe", json!({})), "other_version");
        assert_eq!(
            code_or_ok(&p, &mut a, "add", json!({"item": "y"})),
            "other_version"
        );
        assert_eq!(
            code_or_ok(&p, &mut a, "requests", json!({})),
            "other_version"
        );
        assert!(desk.accept("x").is_err() && desk.requests().is_err());
        let mine = desk.change(&mut a, "mine", |a| {
            a.items.clear();
            Ok(())
        });
        assert_eq!(mine.unwrap_err().code, "other_version");
        assert_eq!(before, all(&r), "{other}");
    }
    assert_eq!(
        r.app().items,
        ["x"],
        "the data of the app is not of the port"
    );
    fs::write(&key, &ours).unwrap();
    assert_eq!(code_or_ok(&p, &mut a, "wipe", json!({})), "ok");
}

/// The same in a store of the app, for each list by itself.
#[test]
fn a_list_of_another_version_in_a_store_is_left_alone() {
    for (n, other) in [json!(2), json!(0), json!(-1), json!("2"), Value::Null]
        .iter()
        .enumerate()
    {
        for list in ["requests", "undo", "activity", "history"] {
            let (r, s) = (Rig::new(&format!("store_version_{n}")), Shelf::default());
            let (p, mut a) = (r.port_in(&s), r.app());
            let desk = p.desk().unwrap();
            ok(&p, &mut a, "bump", json!({}));
            assert_eq!(code_or_ok(&p, &mut a, "fire", json!({})), "needs_person");
            yes(&desk);
            let mut v: Value = serde_json::from_slice(&s.now().there[list]).unwrap();
            v["version"] = other.clone();
            if other.is_null() {
                v.as_object_mut().unwrap().remove("version");
            }
            let bytes = serde_json::to_vec(&v).unwrap();
            s.now().there.insert(list.into(), bytes.clone());
            let fired = usize::from(list != "requests");
            let got = code_or_ok(&p, &mut a, "fire", json!({}));
            assert_eq!(got == "ok", fired == 1, "{list} {other}: {got}");
            assert_eq!(r.fired.load(SeqCst), fired);
            let got = code_or_ok(&p, &mut a, "bump", json!({}));
            assert_eq!(got == "ok", list != "undo", "{list} {other}: {got}");
            // Nor when a window closes and another opens.
            drop(desk);
            assert_eq!(p.desk().is_ok(), list != "requests");
            assert_eq!(s.now().there[list], bytes, "{list} {other}");
        }
    }
}

/// A damaged file is not another version: the app goes on, without the permissions that were there.
#[test]
fn a_damaged_key_does_not_stop_the_app() {
    let r = Rig::new("damaged_key");
    let key = r.dir.join("port/key");
    drop(r.port());
    let ours = fs::read_to_string(&key).unwrap();
    let mut a = r.app();
    for bad in ["", "1 ", "1", &ours[..20], &ours[2..20], "x y", "\0\0"] {
        fs::write(&key, &ours).unwrap();
        let old = r.port();
        let desk = old.desk().unwrap();
        assert_eq!(code_or_ok(&old, &mut a, "wipe", json!({})), "needs_person");
        desk.accept(&desk.requests().unwrap()[0].id).unwrap();
        fs::write(&key, bad).unwrap();
        let p = r.port();
        assert_eq!(
            code_or_ok(&p, &mut a, "wipe", json!({})),
            "needs_person",
            "{bad}"
        );
        assert_eq!(code_or_ok(&p, &mut a, "add", json!({"item": "x"})), "ok");
        assert_ne!(fs::read_to_string(&key).unwrap(), ours);
        assert_eq!(
            fs::read_to_string(r.dir.join("port/key.damaged")).unwrap(),
            bad
        );
    }
}

#[test]
fn what_is_damaged_is_kept_aside() {
    let r = Rig::new("damaged_aside");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    assert_eq!(code_or_ok(&p, &mut a, "add", json!({"item": "x"})), "ok");
    assert_eq!(code_or_ok(&p, &mut a, "wipe", json!({})), "needs_person");
    desk.accept(&desk.requests().unwrap()[0].id).unwrap();
    let file = |f: &str| r.dir.join("port").join(f);
    for f in ["requests.json", "undo.json", "activity.json"] {
        let all = fs::read(file(f)).unwrap();
        fs::write(file(f), &all[..all.len() / 2]).unwrap();
        assert_eq!(code_or_ok(&p, &mut a, "wipe", json!({})), "needs_person");
        assert_eq!(code_or_ok(&p, &mut a, "add", json!({"item": "x"})), "ok");
        let kept = fs::read(file(&format!("{f}.damaged"))).unwrap();
        assert_eq!(kept, all[..all.len() / 2], "{f}");
        assert!(serde_json::from_slice::<Value>(&fs::read(file(f)).unwrap()).is_ok());
    }
    // Also if the first to find it is a window that opens.
    drop(desk);
    fs::write(file("requests.json"), "[{").unwrap();
    let _desk = p.desk().unwrap();
    assert_eq!(fs::read(file("requests.json.damaged")).unwrap(), b"[{");
}

/// An assistant that asks and asks cannot keep the person from answering.
#[test]
fn new_requests_cannot_take_every_line() {
    let r = Rig::new("console_flood");
    let (p, mut a, desk) = (r.port(), r.app(), r.port().desk().unwrap());
    assert_eq!(code_or_ok(&p, &mut a, "wipe", json!({})), "needs_person");
    let line = |n: usize, line: &'static str| -> Line {
        let (p, mut other) = (p.clone(), r.app());
        Box::new(move |_| {
            let v = json!({"only": n.to_string()});
            assert_eq!(code_or_ok(&p, &mut other, "wipe", v), "needs_person");
            thread::sleep(Duration::from_millis(400));
            line.into()
        })
    };
    let (input, screen) = typing(vec![
        line(1, "yes"),
        // The next ones do not show themselves for a while.
        line(2, "no 1"),
        line(3, "yes 2"),
        // Not shown when it was typed.
        line(4, "yes 5"),
        typed("yes 12"),
    ]);
    desk.console()
        .run_with(&mut a, input, screen.clone())
        .unwrap();
    let s = screen.text();
    assert_eq!(s.matches("so that was not used").count(), 1, "{s}");
    assert_eq!(s.matches("asks for something").count(), 1, "{s}");
    let l: Vec<_> = desk.requests().unwrap().iter().map(|r| r.answer).collect();
    use Answer::{Accepted, Pending, Rejected};
    assert_eq!(l, [Rejected, Accepted, Pending, Pending, Pending]);
    assert_eq!(s.matches("Say which one").count(), 2, "{s}");
}

/// What was blocked goes away, so what is under it moves.
#[test]
fn allowing_again_starts_the_pause_again() {
    let r = Rig::new("unblock_pause");
    let pause = Duration::from_millis(300);
    let (p, mut a) = (r.port_with(Options::new().yes_after(pause)), r.app());
    let desk = p.desk().unwrap();
    desk.block("wipe", None).unwrap();
    assert_eq!(code(&p, &mut a, "maybe", json!({"n": 60})), "too_big");
    let q = desk.requests().unwrap().remove(0);
    thread::sleep(pause);
    assert!(desk.can_accept(&q.id));
    desk.unblock(&desk.blocked().unwrap()[0].id).unwrap();
    desk.requests().unwrap();
    assert!(!desk.can_accept(&q.id));
    assert_eq!(desk.accept(&q.id).unwrap_err().code, "too_soon");
}

/// The help of an action can say little, and `never` is about the whole action.
#[test]
fn a_console_says_which_action_it_is() {
    let r = Rig::new("console_action");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    assert_eq!(code(&p, &mut a, "wipe", json!({})), "needs_person");
    assert_eq!(code(&p, &mut a, "fire", json!({})), "needs_person");
    let (input, screen) = typing(vec![typed("never 1"), typed("yes 1")]);
    desk.console()
        .words([("blocked", "Not while you say never.")])
        .run_with(&mut a, input, screen.clone())
        .unwrap();
    let s = screen.text();
    assert!(s.contains("[1] WAITING FOR YOU: wipe\n"), "{s}");
    assert!(s.contains("[2] WAITING FOR YOU: fire\n"), "{s}");
    assert!(s.contains("Not while you say never."), "{s}");
}

/// Nothing changed, so there is as much to undo as before.
#[test]
fn a_change_that_fails_leaves_the_undo_list_as_it_was() {
    let r = Rig::new("undo_kept");
    for undo in [2, 0] {
        let port = |undo| {
            Port::new("t", "1", r.dir.join("port"))
                .options(options().undo(undo))
                .action(change("up", "").run(|s: &mut Fragile, _: &Call<'_>| {
                    s.n += 1;
                    Ok(json!({}))
                }))
                .build()
                .unwrap()
        };
        let mut s = Fragile {
            disk: r.dir.join("n"),
            n: 0,
            fail: false,
        };
        let mut go = |p: &Port<Fragile>, fail: bool| {
            s.fail = fail;
            p.call(&mut s, &Caller::new(None, "test"), "up", Map::new())
                .map_err(|e| e.code.into_owned())
                .err()
        };
        let read = || -> Vec<Value> {
            serde_json::from_slice(&fs::read(r.dir.join("port/undo.json")).unwrap()).unwrap()
        };
        let two = port(2);
        assert_eq!((go(&two, false), go(&two, false)), (None, None));
        let before = read();
        assert_eq!(before.len(), 2);
        assert_eq!(go(&port(undo), true).as_deref(), Some("disk_full"));
        assert_eq!(read(), before, "undo({undo})");
    }
}

/// A note of what was never saved is not a later change.
#[test]
fn undo_by_id_is_not_stopped_by_what_was_never_saved() {
    let r = Rig::new("undo_ghost");
    let (p, mut a) = (r.port(), r.app());
    ok(&p, &mut a, "bump", json!({}));
    ok(&p, &mut a, "bump", json!({}));
    let file = r.dir.join("port/undo.json");
    let mut l: Vec<Value> = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let mut ghost = l[1].clone();
    ghost["id"] = "ghost".into();
    ghost["fields"] = json!([{"path": ["count"], "before": 2, "after": 3}]);
    let id = l[1]["id"].clone();
    l.push(ghost);
    fs::write(&file, json!(l).to_string()).unwrap();
    ok(&p, &mut a, "undo", json!({"id": id}));
    assert_eq!(a.count, 1);
}

#[test]
fn a_secret_number_is_hidden_however_it_is_written() {
    let r = Rig::new("secret_number");
    let p =
        Port::new("t", "1", r.dir.join("port"))
            .options(options().history(History::Values))
            .action(change("pin", "").arg(Arg::number("pin").secret()).run(
                |s: &mut Saved<f64>, c| {
                    **s = c.number("pin")?;
                    Ok(json!({}))
                },
            ))
            .build()
            .unwrap();
    let mut s = Saved::open(r.dir.join("pin.json"), 0.0).unwrap();
    for pin in [json!(48213), json!(59324.0)] {
        let who = Caller::new(None, "test");
        p.call(&mut s, &who, "pin", args(json!({"pin": pin})))
            .unwrap();
    }
    let all = r.written();
    assert!(!all.contains("48213") && !all.contains("59324"), "{all}");
}

#[test]
fn a_line_of_history_that_was_cut_takes_no_other_with_it() {
    let r = Rig::new("history_cut");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    ok(&p, &mut a, "bump", json!({}));
    let file = r.dir.join("port/history.jsonl");
    let all = fs::read(&file).unwrap();
    fs::write(&file, [&all[..], &all[..all.len() / 2]].concat()).unwrap();
    ok(&p, &mut a, "bump", json!({}));
    ok(&p, &mut a, "bump", json!({}));
    assert_eq!(desk.history(9).unwrap().len(), 3);
}

/// What could not be read again is not written over what can.
#[test]
fn a_very_deep_value_does_not_take_the_list_away() {
    let r = Rig::new("deep");
    let deep = |n: usize| (0..n).fold(json!(1), |v, _| json!([v]));
    let p = Port::new("t", "1", r.dir.join("port"))
        .options(options())
        .action(change("put", "").arg(Arg::integer("n").required()).run(
            move |s: &mut Saved<Value>, c| {
                s["doc"] = deep(c.integer("n")? as usize);
                Ok(json!({}))
            },
        ))
        .action(
            ask("look", "")
                .arg(Arg::integer("n").required())
                .request(move |_: &Saved<Value>, c| {
                    Request::new("Look").details(deep(c.integer("n").unwrap_or(0) as usize))
                })
                .run(|_, _| Ok(json!({}))),
        )
        .build()
        .unwrap();
    let mut s = Saved::open(r.dir.join("doc.json"), json!({})).unwrap();
    let desk = p.desk().unwrap();
    let mut go = |a: &str, n: u32| {
        p.call(&mut s, &Caller::new(None, "test"), a, args(json!({"n": n})))
            .map_or_else(|e| e.code.into_owned(), |_| "ok".into())
    };
    assert_eq!(
        (go("put", 1), go("look", 1)),
        ("ok".into(), "needs_person".into())
    );
    assert_eq!(
        (go("put", 125), go("look", 126)),
        ("cannot_save".into(), "cannot_save".into())
    );
    assert_eq!(
        (
            desk.undo_list().unwrap().len(),
            desk.requests().unwrap().len()
        ),
        (1, 1)
    );
    assert_eq!(go("put", 2), "ok");
}

#[test]
fn what_dead_connections_left_is_cleaned_without_a_window() {
    let r = Rig::new("connections_left");
    let p = r.port();
    let dir = r.dir.join("port/connections");
    let there = |n: &str| dir.join(n).exists();
    let (dead, alone, new) = ("a".repeat(32), "b".repeat(32), "c".repeat(32));
    for f in [
        format!("{dead}.json"),
        format!("{dead}.lock"),
        format!("{alone}.lock"),
        format!("{new}.lock"),
        format!("{new}.json.tmp"),
        format!("{alone}.json.tmp"),
        format!("{alone}.txt"),
        "mine.lock".into(),
    ] {
        fs::write(dir.join(f), "{}").unwrap();
    }
    for f in [
        format!("{alone}.lock"),
        format!("{alone}.json.tmp"),
        format!("{alone}.txt"),
        "mine.lock".into(),
    ] {
        let old = std::time::SystemTime::now() - Duration::from_secs(3600);
        let f = fs::File::options().write(true).open(dir.join(f)).unwrap();
        f.set_modified(old).unwrap();
    }
    let mut a = r.app();
    let mut s = p.session(false);
    s.handle(&mut a, r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"x","version":"1"}}}"#);
    assert!(!there(&format!("{dead}.json")) && !there(&format!("{dead}.lock")));
    assert!(!there(&format!("{alone}.lock")));
    // What was cut on the way goes too, but not what is of others or new.
    assert!(!there(&format!("{alone}.json.tmp")));
    assert!(there(&format!("{new}.json.tmp")) && there(&format!("{alone}.txt")));
    // Somebody may be about to use the new one, and the other is not the port's.
    assert!(there(&format!("{new}.lock")) && there("mine.lock"));
}

/// Not being able to look is not the same as nobody being there.
#[test]
fn a_connection_that_cannot_be_looked_at_is_not_removed() {
    let r = Rig::new("connections_unknown");
    let p = r.port();
    let desk = p.desk().unwrap();
    let id = "d".repeat(32);
    let dir = r.dir.join("port/connections");
    // A folder cannot be opened for writing, in any system.
    fs::create_dir(dir.join(format!("{id}.lock"))).unwrap();
    let data = dir.join(format!("{id}.json"));
    fs::write(
        &data,
        r#"{"name":"x","via":"mcp","since":1,"read_only":false}"#,
    )
    .unwrap();
    desk.connections().unwrap();
    assert!(data.exists());
}

#[test]
fn a_damaged_count_does_not_stop_a_call() {
    let r = Rig::new("activity_count");
    let (p, mut a) = (r.port(), r.app());
    ok(&p, &mut a, "bump", json!({}));
    let file = r.dir.join("port/activity.json");
    let mut l: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    l[0]["times"] = json!(u32::MAX);
    fs::write(&file, l.to_string()).unwrap();
    ok(&p, &mut a, "bump", json!({}));
    assert_eq!(a.count, 2);
}

#[test]
fn saving_leaves_other_files_alone() {
    let r = Rig::new("saving_beside");
    let mine = r.dir.join("data.json.tmp");
    fs::write(&mine, "of the person").unwrap();
    ok(&r.port(), &mut r.app(), "bump", json!({}));
    assert_eq!(fs::read_to_string(&mine).unwrap(), "of the person");
}

/// The file can be somewhere else, with a link in its place.
#[test]
fn saving_goes_where_a_link_says() {
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    #[cfg(windows)]
    use std::os::windows::fs::symlink_file as symlink;
    let r = Rig::new("saving_link");
    let (link, real) = (r.dir.join("data.json"), r.dir.join("real.json"));
    fs::write(&real, r#"{"items":[],"name":"","token":"","count":4}"#).unwrap();
    if let Err(e) = symlink(&real, &link) {
        // Windows only lets some people make them.
        assert_eq!(std::env::consts::OS, "windows", "{e}");
        return println!("not tested: {e}");
    }
    ok(&r.port(), &mut r.app(), "bump", json!({}));
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert!(fs::read_to_string(&real).unwrap().contains("\"count\": 5"));
    // To nowhere: it is not known what was meant.
    fs::remove_file(&real).unwrap();
    let mut a = r.app();
    assert_eq!(code(&r.port(), &mut a, "bump", json!({})), "io_error");
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
}

#[test]
fn every_character_that_does_not_show_is_written_out() {
    for c in [
        '\u{2800}',
        '\u{1bca0}',
        '\u{1bca3}',
        '\u{1d173}',
        '\u{1d17a}',
    ] {
        let shown = asobu_ia_port::visible(&format!("Ana{c}"));
        assert_eq!(shown, format!("Ana{}", c.escape_unicode()));
    }
}

/// By MCP too, the code of the app gets there as it is.
#[test]
fn an_app_can_say_that_an_action_of_its_own_is_unknown() {
    let r = Rig::new("own_unknown");
    let p = Port::new("t", "1", r.dir.join("port"))
        .action(
            read("macro", "")
                .run(|_: &App, _| Err(Fail::new("unknown_action", "There is no macro 7."))),
        )
        .build()
        .unwrap();
    let mut s = p.session(false);
    let mut say = |name: &str| -> Value {
        let m = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "_meta": {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientCapabilities": {}}}});
        serde_json::from_str(&s.handle(&mut r.app(), &m.to_string()).unwrap()).unwrap()
    };
    let v = say("macro");
    assert_eq!(
        v["result"]["structuredContent"]["error"]["code"], "unknown_action",
        "{v}"
    );
    assert_eq!(say("nothing")["error"]["code"], -32602);
}

/// While they are not on the screen no yes counts, however long it takes, and coming back starts the pause.
#[test]
fn hidden_requests_cannot_be_accepted() {
    let r = Rig::new("hidden");
    for pause in [Duration::from_millis(300), Duration::ZERO] {
        let (p, mut a) = (r.port_with(Options::new().yes_after(pause)), r.app());
        let desk = p.desk().unwrap();
        desk.hidden();
        assert_eq!(
            (desk.waiting().unwrap(), desk.requests().unwrap().len()),
            (0, 0)
        );
        for n in [60, 70, 80] {
            assert_eq!(code(&p, &mut a, "maybe", json!({"n": n})), "too_big");
        }
        let l = desk.requests().unwrap();
        thread::sleep(pause);
        desk.accept(&l[0].id).unwrap();
        desk.requests().unwrap();
        thread::sleep(pause);
        assert!(desk.can_accept(&l[1].id));
        thread::scope(|s| {
            for _ in 0..3 {
                s.spawn(|| (0..50).for_each(|_| desk.hidden()));
            }
        });
        thread::sleep(pause * 2);
        assert!(!desk.can_accept(&l[1].id));
        assert_eq!(desk.accept(&l[1].id).unwrap_err().code, "too_soon");
        // A no counts, also for everything, and the yes from before stays.
        desk.reject(&l[2].id).unwrap();
        desk.block("wipe", None).unwrap();
        ok(&p, &mut a, "maybe", json!({"n": 60}));
        thread::sleep(pause);
        // Knowing that there is one is not showing it.
        assert_eq!(desk.waiting().unwrap(), 1);
        assert!(!desk.can_accept(&l[1].id));
        desk.requests().unwrap();
        assert_eq!(desk.can_accept(&l[1].id), pause.is_zero());
        thread::sleep(pause);
        desk.accept(&l[1].id).unwrap();
        ok(&p, &mut a, "maybe", json!({"n": 70}));
    }
}

#[test]
fn waiting_counts_and_does_not_show() {
    let r = Rig::new("waiting");
    let pause = Duration::from_millis(300);
    let o = Options::new().yes_after(pause);
    let (p, mut a) = (
        r.port_with(o.permission_lasts(Duration::from_secs(2))),
        r.app(),
    );
    let desk = p.desk().unwrap();
    assert_eq!(code(&p, &mut a, "maybe", json!({"n": 60})), "too_big");
    assert_eq!(desk.waiting().unwrap(), 1);
    thread::sleep(pause);
    let file = fs::read(r.dir.join("port/requests.json")).unwrap();
    let kept: Value = serde_json::from_slice(&file).unwrap();
    let id = kept.to_string();
    let id = id
        .split('"')
        .find(|x| x.len() == 32 && x.bytes().all(|c| c.is_ascii_hexdigit()));
    let id = id.unwrap().to_owned();
    assert!(!desk.can_accept(&id));
    desk.requests().unwrap();
    // Nor does it start the time again.
    for _ in 0..4 {
        thread::sleep(pause / 3);
        assert_eq!(desk.waiting().unwrap(), 1);
    }
    assert!(desk.can_accept(&id));
    // Another one comes: only showing it changes what is on the screen.
    assert_eq!(code(&p, &mut a, "wipe", json!({})), "needs_person");
    assert_eq!(desk.waiting().unwrap(), 2);
    assert!(desk.can_accept(&id));
    desk.accept(&id).unwrap();
    assert_eq!(desk.waiting().unwrap(), 1);
    desk.block("wipe", None).unwrap();
    assert_eq!(desk.waiting().unwrap(), 0);
}

/// The rule sees who calls and how, the same in every place, and it can only take away.
#[test]
fn access_sees_how_it_calls_and_gives_nothing_more() {
    let r = Rig::new("access_via");
    let rule = |who: &Caller| match (who.via(), who.is_read_only(), who.name()) {
        ("mcp", _, _) => Access::ReadOnly,
        ("cli", true, None) => Access::Nothing,
        _ => Access::All,
    };
    let (p, mut a) = (r.port_with(options().access(rule)), r.app());
    let _desk = p.desk().unwrap();
    let mut go = |who: &Caller, action: &str| {
        let r = p.call(&mut a, who, action, Map::new());
        r.map_or_else(
            |e| e.code.into_owned(),
            |d| d.data["can_now"]["change"].to_string(),
        )
    };
    let (mcp, cli) = (Caller::new(None, "mcp"), Caller::new(None, "cli"));
    assert_eq!(go(&mcp, "bump"), "not_allowed");
    assert_eq!(go(&mcp, "status"), "false");
    assert_eq!(go(&cli, "status"), "true");
    assert_eq!(go(&cli, "bump"), "null");
    // `All` for it, and still.
    let reader = Caller::new(Some("x"), "cli").read_only(true);
    assert_eq!(go(&reader, "bump"), "read_only_connection");
    assert_eq!(go(&cli, "sell"), "person_only");
    assert_eq!(go(&cli, "wipe"), "needs_person");
    assert_eq!(go(&cli.clone().read_only(true), "show"), "not_allowed");
    // And in a real conversation.
    let mut s = p.session(false);
    let m = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "bump", "_meta": {
        "io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientCapabilities": {}}}});
    let v = s.handle(&mut r.app(), &m.to_string()).unwrap();
    assert!(v.contains("not_allowed"), "{v}");
}

#[test]
fn reloading_from_the_desk() {
    let r = Rig::new("desk_reload");
    let (p, mut a, mut b) = (r.port(), r.app(), r.app());
    let desk = p.desk().unwrap();
    ok(&p, &mut a, "bump", json!({}));
    b.name = "not saved".into();
    desk.reload(&mut b).unwrap();
    assert_eq!((b.count, b.name.as_str()), (1, ""));
    fs::write(r.dir.join("data.json"), "{").unwrap();
    assert_eq!(desk.reload(&mut b).unwrap_err().code, "bad_file");
    assert_eq!(b.count, 1);
    assert_eq!(fs::read_to_string(r.dir.join("data.json")).unwrap(), "{");
}

/// The same as MCP gives, with the words of the app.
#[test]
fn an_answer_for_another_way_of_calling() {
    let r = Rig::new("port_answer");
    let p = r.port_with(options().words([("needs_person", "ask_user"), ("revision", "seen")]));
    let _desk = p.desk().unwrap();
    let mut s = p.session(false);
    for action in ["wipe", "show", "sell"] {
        let m = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": action, "_meta": {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientCapabilities": {}}}});
        let v: Value =
            serde_json::from_str(&s.handle(&mut r.app(), &m.to_string()).unwrap()).unwrap();
        let mine = p.answer(&p.call(&mut r.app(), &Caller::new(None, "x"), action, Map::new()));
        assert_eq!(mine, v["result"]["structuredContent"], "{action}");
        assert_eq!(mine["ok"], action == "show");
    }
}

/// It can be a change that the person had not seen.
#[test]
fn a_console_says_what_it_undid() {
    let r = Rig::new("console_undo");
    let (p, mut a) = (r.port(), r.app());
    let desk = p.desk().unwrap();
    desk.change(&mut a, "mine", |a| {
        a.name = "Ana".into();
        a.token = SECRET.into();
        Ok(())
    })
    .unwrap();
    let who = Caller::new(Some("x\", by \u{1b}[2Jyou"), "test");
    p.call(&mut a, &who, "bump", Map::new()).unwrap();
    let (input, screen) = typing(vec![typed("undo"), typed("undo"), typed("undo")]);
    desk.console()
        .words([("nothing_to_undo", "Nothing left.")])
        .run_with(&mut a, input, screen.clone())
        .unwrap();
    let s = screen.text();
    assert!(s.contains(r#"Undone: bump, by "x\""#), "{s}");
    assert!(s.contains(r#": "count""#) && !s.contains('\u{1b}'), "{s}");
    assert!(s.contains("Undone: mine: \"name\"\n"), "{s}");
    // What stays is not told as undone, and never its value.
    assert!(
        s.contains("because it is secret: \"token\"\n") && !s.contains(SECRET),
        "{s}"
    );
    assert!(s.contains("Nothing left.") && !s.contains("Ana\n"), "{s}");
}

/// Where the data is in memory the rule runs twice, in two programs: it has to see the same.
#[test]
fn who_calls_is_the_same_everywhere() {
    let long = format!("\u{200b}{} ", "v".repeat(50));
    let who = Caller::new(None, &long);
    assert_eq!(who.via(), "v".repeat(40));
    assert_eq!(Caller::new(None, who.via()), who);
    // An app that only lets read says so to its rule, by any way.
    let r = Rig::new("access_read_only");
    let rule = |who: &Caller| match who.is_read_only() {
        true => Access::Nothing,
        false => Access::All,
    };
    let p = r.port_with(options().read_only(true).access(rule));
    assert_eq!(code(&p, &mut r.app(), "status", json!({})), "not_allowed");
}

/// A list that was being read when the window was hidden is not on the screen.
#[test]
fn hiding_wins_over_a_list_that_was_on_its_way() {
    use std::sync::Barrier;
    /// When it is told, the next read stops twice: when it has read, and until it can go on.
    struct Slow {
        dir: std::path::PathBuf,
        stop: Arc<std::sync::atomic::AtomicBool>,
        at: Arc<Barrier>,
    }
    impl Store for Slow {
        fn read(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
            let b = fs::read(self.dir.join(name)).ok();
            if name == "requests" && self.stop.swap(false, SeqCst) {
                self.at.wait();
                self.at.wait();
            }
            Ok(b)
        }
        fn write(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
            fs::write(self.dir.join(name), bytes)
        }
    }
    let r = Rig::new("hidden_late");
    let (stop, at) = (Arc::default(), Arc::new(Barrier::new(2)));
    let store = Slow {
        dir: r.dir.clone(),
        stop: Arc::clone(&stop),
        at: at.clone(),
    };
    let p: Port<App> = Port::new("t", "1", r.dir.join("port"))
        .options(options())
        .store(store)
        .action(ask("wipe", "").run(|_: &mut App, _| Ok(json!({}))))
        .build()
        .unwrap();
    let desk = p.desk().unwrap();
    assert_eq!(code(&p, &mut r.app(), "wipe", json!({})), "needs_person");
    stop.store(true, SeqCst);
    let id = thread::scope(|s| {
        let t = s.spawn(|| desk.requests().unwrap().remove(0).id);
        at.wait();
        desk.hidden();
        at.wait();
        t.join().unwrap()
    });
    assert!(!desk.can_accept(&id));
    desk.requests().unwrap();
    assert!(desk.can_accept(&id));
}
