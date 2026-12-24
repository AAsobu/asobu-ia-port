//! Two ports on the same folder behave like two processes: each one opens its own files.

use asobu_ia_port::serde_json::{Map, Value, json};
use asobu_ia_port::{
    Access, Answer, Arg, Call, Caller, Fail, Follow, History, Mark, Options, Port, Request,
    RevisionCheck, Saved, State, Status, ask, change, person_only, read,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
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
        self.port_with(Options::new())
    }
    fn port_with(&self, o: Options) -> Port<App> {
        let fired = self.fired.clone();
        Port::new("test", "1", self.dir.join("port"))
            .options(o)
            .action(
                read("show", "").run(|a: &App, _| {
                    Ok(json!({"items": a.items, "name": a.name, "count": a.count}))
                }),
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
            .action(ask("secret_wipe", "").arg(Arg::text("token").secret()).run(
                |a: &mut App, _| {
                    a.items.clear();
                    Ok(json!({}))
                },
            ))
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

    let strict = r.port_with(Options::new().revision(RevisionCheck::Required));
    assert_eq!(code(&strict, &mut a, "bump", json!({})), "revision_needed");
    let off = r.port_with(Options::new().revision(RevisionCheck::Off));
    assert_eq!(
        code(&off, &mut a, "bump", json!({"revision": "x"})),
        "unknown_argument"
    );
    assert_eq!(try_call(&off, &mut a, "bump", json!({})).unwrap().1, None);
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
    let (p, mut a) = (
        r.port_with(Options::new().history(History::Values)),
        r.app(),
    );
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
        r.port_with(Options::new().permission_lasts(Duration::from_secs(1))),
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

#[test]
fn there_is_a_limit_of_requests() {
    let r = Rig::new("limit");
    let (p, mut a) = (r.port_with(Options::new().max_requests(2)), r.app());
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
    let rule = |n: Option<&str>| match n {
        Some("all") => Access::All,
        Some("reader") => Access::ReadOnly,
        Some("bumper") => Access::Only(vec!["bump".into()]),
        _ => Access::Nothing,
    };
    let (p, mut a) = (r.port_with(Options::new().access(rule)), r.app());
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
    let (p, mut a) = (r.port_with(Options::new().max_message(600)), r.app());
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
    for bad in [
        &["maybe", "n=four"][..],
        &["maybe", "4"],
        &["maybe", "n=1", "n=2"],
        &["maybe", "--json", "[]"],
        &["--what"],
        &["login", SECRET],
    ] {
        assert_eq!(run(bad)["error"]["code"], "invalid_argument", "{bad:?}");
    }
    assert_eq!(
        run(&["--read-only", "bump"])["error"]["code"],
        "read_only_connection"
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
    let p = r.port_with(Options::new().history(History::Values));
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
    let o = Options::new().max_text(5).revision(RevisionCheck::Required);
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
        let (p, mut a) = (r.port_with(Options::new().undo(1)), r.app());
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
    let window = r.port_with(Options::new().undo(0));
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
    let (p, mut a) = (
        r.port_with(Options::new().follow(quick.clone())),
        app(&tick),
    );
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
        let line = ["--name", "eve", "follow", "seconds=2"].map(String::from);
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
        assert_eq!(run(Options::new(), &["follow", bad]), "invalid_argument");
    }
    let nobody = Options::new().access(|_| Access::Nothing);
    assert_eq!(run(nobody, &["follow"]), "not_allowed");
    let off = || Options::new().follow(Follow::off());
    assert_eq!(run(off(), &["follow"]), "unknown_action");
    assert_eq!(run(off(), &["wait"]), "unknown_action");
}

#[test]
fn wait_for_the_person() {
    let r = Rig::new("wait");
    let o = Options::new().follow(Follow::new().check(Duration::from_millis(20)));
    let (p, mut a) = (r.port_with(o), r.app());
    let desk = p.desk().unwrap();
    // Nothing happens.
    let v = wait(&p, &mut a, json!({"seconds": 1}));
    assert_eq!(v["changed"], false);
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

#[test]
fn an_answer_in_the_middle_of_a_look_is_not_lost() {
    let r = Rig::new("middle");
    let desk = Arc::new(r.port().desk().unwrap());
    let (d, now) = (desk.clone(), Arc::new(AtomicUsize::new(0)));
    let n = now.clone();
    let p: Port<App> = Port::new("t", "1", r.dir.join("port"))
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
        .options(Options::new().follow(quick))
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
    let p = r.port_with(Options::new().follow(quick));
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
    assert_eq!(v["result"]["structuredContent"]["data"]["changed"], false);
    assert!(start.elapsed() < Duration::from_secs(1));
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
    let only = Options::new().access(|_| Access::Only(vec!["show".into()]));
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
