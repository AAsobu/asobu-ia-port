//! An app that keeps its data only in the memory of its window. The window is a thread here; the
//! assistant is another port on the same folder, as another process would be.

use asobu_ia_port::serde_json::{Map, Value, from_slice, from_str, json};
use asobu_ia_port::{
    Answer, Arg, Caller, Desk, Fail, Follow, Mark, Memory, Options, Port, State, ask, change, read,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{
            AtomicBool, AtomicUsize,
            Ordering::{Relaxed, SeqCst},
        },
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Default, Serialize, Deserialize)]
struct Data {
    items: Vec<String>,
    token: String,
    #[serde(default)]
    percent: u8,
    #[serde(skip)]
    draft: String,
}
type App = Memory<Data>;
const PRIVATE: &str = "only-in-memory";
const SECRET: &str = "invented-secret";

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
/// Without the pause before a yes, which has its own test.
fn options() -> Options {
    Options::new().yes_after(Duration::ZERO)
}
struct Rig {
    dir: PathBuf,
    ran: Arc<AtomicUsize>,
}
impl Rig {
    fn new(name: &str) -> Self {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("memory_{name}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self {
            dir,
            ran: Arc::default(),
        }
    }
    fn options() -> Options {
        options().follow(Follow::new().check(ms(20)))
    }
    fn port(&self, o: Options) -> Port<App> {
        let (a, b) = (self.ran.clone(), self.ran.clone());
        Port::new("m", "1", &self.dir)
            .options(o)
            .action(read("show", "").run(|a: &App, _| Ok(json!(a.items))))
            .action(change("add", "").arg(Arg::text("item").required()).run(
                move |s: &mut App, c| {
                    a.fetch_add(1, SeqCst);
                    s.items.push(c.text("item")?.into());
                    Ok(json!(s.items.len()))
                },
            ))
            .action(change("slow", "").arg(Arg::integer("ms").required()).run(
                move |s: &mut App, c| {
                    thread::sleep(ms(c.integer("ms")? as u64));
                    b.fetch_add(1, SeqCst);
                    s.items.push("slow".into());
                    Ok(json!("done"))
                },
            ))
            .action(ask("crash", "").run(|s: &mut App, _| {
                s.items.remove(0);
                panic!("on purpose")
            }))
            .action(
                change("login", "")
                    .arg(Arg::text("token").required().secret())
                    .run(|s: &mut App, c| {
                        s.token = c.text("token")?.into();
                        Ok(json!({}))
                    }),
            )
            .action(
                change("swap", "")
                    .arg(Arg::flag("fail"))
                    .run(|s: &mut App, c| {
                        *s = app();
                        if c.flag("fail") {
                            return Err(Fail::new("on_purpose", ""));
                        }
                        Ok(json!({}))
                    }),
            )
            .action(ask("wipe", "").run(|s: &mut App, _| {
                s.items.clear();
                Ok(json!({}))
            }))
            .build()
            .unwrap()
    }
    fn calls(&self) -> Vec<String> {
        fs::read_dir(self.dir.join("calls"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect()
    }
    /// Runs `f` while a window serves.
    fn with_window<R>(&self, f: impl FnOnce(&Desk<App>) -> R) -> R {
        let desk = self.port(Self::options()).desk().unwrap();
        let end = AtomicBool::new(false);
        thread::scope(|s| {
            s.spawn(|| {
                let mut app = app();
                while !end.load(Relaxed) {
                    desk.serve(&mut app).unwrap();
                    thread::sleep(ms(2));
                }
            });
            // Also if `f` fails, so that the test ends.
            struct Stop<'a>(&'a AtomicBool);
            impl Drop for Stop<'_> {
                fn drop(&mut self) {
                    self.0.store(true, Relaxed);
                }
            }
            let _stop = Stop(&end);
            f(&desk)
        })
    }
}
fn app() -> App {
    Memory::new(Data::default())
        .secret("token")
        .unwatched("percent")
        .keep(|old, new| new.draft = old.draft.clone())
}
fn call(p: &Port<App>, action: &str, v: Value) -> Result<Value, Fail> {
    let Value::Object(m) = v else { panic!() };
    p.call(
        &mut app(),
        &Caller::new(Some("eve"), "test").can_wait(true),
        action,
        m,
    )
    .map(|d| d.data)
}
fn code(p: &Port<App>, action: &str, v: Value) -> String {
    call(p, action, v).unwrap_err().code.into_owned()
}
/// Everything that is written in the folder.
fn written(dir: &Path) -> String {
    let mut out = String::new();
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            out += &written(&p);
        } else if p.extension().is_none_or(|x| x != "lock") {
            out += &format!("{}\n", p.display());
            out += &String::from_utf8_lossy(&fs::read(p).unwrap());
        }
    }
    out
}

#[test]
fn the_window_does_it_under_the_same_rules() {
    let r = Rig::new("rules");
    let p = r.port(Rig::options());
    r.with_window(|desk| {
        assert_eq!(call(&p, "add", json!({"item": PRIVATE})), Ok(json!(1)));
        assert_eq!(call(&p, "show", json!({})), Ok(json!([PRIVATE])));
        assert_eq!(code(&p, "add", json!({"itm": "x"})), "unknown_argument");
        // Permission, once.
        let e = call(&p, "wipe", json!({})).unwrap_err();
        assert_eq!(e.code, "needs_person");
        assert!(e.message.contains("call `wait` with `seconds` 50"));
        let q = desk.requests().unwrap();
        assert_eq!((q[0].by.as_str(), q[0].answer), ("eve", Answer::Pending));
        desk.accept(&q[0].id).unwrap();
        // The answer travels with `wait`.
        let v = call(&p, "wait", json!({"seconds": 1})).unwrap();
        let l = json!([{"id": q[0].id, "action": "wipe", "answer": "accepted"}]);
        assert_eq!(v["answered"], l);
        call(&p, "wipe", json!({})).unwrap();
        assert_eq!(code(&p, "wipe", json!({})), "needs_person");
        // Undoing what the person allowed asks again, and the rest does not.
        assert_eq!(code(&p, "undo", json!({})), "needs_person");
        assert_eq!(call(&p, "status", json!({})).unwrap()["window_open"], true);
        // The revision travels too.
        let who = Caller::new(None, "test");
        let d = p.call(&mut app(), &who, "show", Map::new()).unwrap();
        call(&p, "add", json!({"item": "b"})).unwrap();
        let old = json!({"item": "c", "revision": d.revision});
        assert_eq!(code(&p, "add", old), "revision_changed");
        assert_eq!(desk.undo_list().unwrap().len(), 3);
        // Each one is written down once.
        let l = desk.activity().unwrap();
        assert_eq!(
            l.iter()
                .filter(|a| a.action == "wipe")
                .map(|a| a.times)
                .sum::<u32>(),
            3
        );
        assert_eq!(
            l.iter()
                .filter(|a| a.action == "show")
                .map(|a| a.times)
                .sum::<u32>(),
            2
        );
        assert!(
            desk.history(50)
                .unwrap()
                .iter()
                .any(|h| h.by == "eve" && !h.person)
        );
        // Nothing of the data stays on disk.
        assert!(!written(&r.dir).contains(PRIVATE));
        assert!(!r.dir.join("undo.json").exists() && !r.dir.join("requests.json").exists());
        assert_eq!(r.calls(), [""; 0]);
    });
}

/// Inside the window `wait` answers at once, so it is not what to do there.
#[test]
fn the_window_itself_is_not_told_to_wait() {
    let r = Rig::new("not_told");
    let p = r.port(Rig::options());
    let desk = p.desk().unwrap();
    let mut own = app();
    desk.serve(&mut own).unwrap();
    let who = Caller::new(Some("eve"), "test").can_wait(true);
    let e = p.call(&mut own, &who, "wipe", Map::new()).unwrap_err();
    assert_eq!(e.code, "needs_person");
    assert!(!e.message.contains("`wait`"), "{}", e.message);
}

#[test]
fn a_window_that_is_closed() {
    let r = Rig::new("closed");
    let p = r.port(Rig::options());
    assert_eq!(code(&p, "add", json!({"item": "a"})), "window_closed");
    assert_eq!(code(&p, "show", json!({})), "window_closed");
    assert_eq!(call(&p, "status", json!({})).unwrap()["phase"], "closed");
    assert!(call(&p, "help", json!({})).is_ok());
    assert_eq!(r.calls(), [""; 0]);
    // Waiting for it to open.
    thread::scope(|s| {
        let v = call(&p, "wait", json!({"seconds": 1})).unwrap();
        assert_eq!(v["changed"], false);
        let args = json!({"seconds": 20, "since": v["mark"]});
        let p = &p;
        let t = s.spawn(move || call(p, "wait", args));
        thread::sleep(ms(100));
        r.with_window(|_| {
            let v = t.join().unwrap().unwrap();
            assert_eq!(v["status"]["window_open"], true);
        });
    });
}

/// A refusal that did not need the window does not make the assistant wait for it, and one that did
/// does not ask it again.
#[test]
fn a_window_that_hangs_is_not_asked_after_a_refusal() {
    let r = Rig::new("hangs_refused");
    let p = r.port(Rig::options().window_answers(ms(3000)));
    let _desk = r.port(Rig::options()).desk().unwrap();
    let mut s = p.session(false).can_wait(true);
    let hello = r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{}}"#;
    s.handle(&mut app(), hello).unwrap();
    let mut go = |action: &str, v: Value| {
        let m = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": action, "arguments": v}});
        let t = Instant::now();
        let a = s.handle(&mut app(), &m.to_string()).unwrap();
        (a, t.elapsed())
    };
    let (a, time) = go("add", json!({}));
    assert!(a.contains("missing_argument") && time < ms(2000), "{a}");
    let (a, time) = go("add", json!({"item": "a"}));
    assert!(a.contains("window_not_answering") && time < ms(5500), "{a}");
}

#[test]
fn a_window_that_hangs() {
    let r = Rig::new("hangs");
    let p = r.port(Rig::options().window_answers(ms(200)));
    let desk = r.port(Rig::options()).desk().unwrap();
    let t = Instant::now();
    assert_eq!(
        code(&p, "add", json!({"item": "a"})),
        "window_not_answering"
    );
    assert!(t.elapsed() < ms(1500));
    // When it comes back there is nothing left to do.
    assert_eq!(desk.serve(&mut app()), Ok(0));
    assert_eq!((r.ran.load(SeqCst), r.calls().len()), (0, 0));
}

#[test]
fn an_action_that_takes_too_long() {
    let r = Rig::new("slow");
    let p = r.port(Rig::options().call_lasts(ms(200)));
    r.with_window(|_| {
        let e = call(&p, "slow", json!({"ms": 900})).unwrap_err();
        assert_eq!(e.code, "still_running");
        let id = e.message.split(' ').next_back().unwrap().trim_matches('.');
        assert_eq!(code(&p, "result", json!({"id": id})), "still_running");
        thread::sleep(ms(1100));
        assert_eq!(call(&p, "result", json!({"id": id})), Ok(json!("done")));
        assert_eq!(code(&p, "result", json!({"id": id})), "no_such_call");
        for bad in ["../key", "x", ""] {
            assert_eq!(code(&p, "result", json!({"id": bad})), "no_such_call");
        }
        assert_eq!((r.ran.load(SeqCst), r.calls().len()), (1, 0));
    });
}

/// Waits for a file of a call with this ending.
fn find(r: &Rig, ending: &str) -> PathBuf {
    loop {
        if let Some(f) = r.calls().iter().find(|f| f.ends_with(ending)) {
            return r.dir.join("calls").join(f);
        }
        thread::sleep(ms(1));
    }
}

#[test]
fn a_window_that_is_cut() {
    let r = Rig::new("cut");
    let p = r.port(Rig::options());
    thread::scope(|s| {
        // Before it was taken, and after.
        for (taken, expected) in [(false, "window_closed"), (true, "window_cut")] {
            let desk = r.port(Rig::options()).desk().unwrap();
            let q = r.port(Rig::options());
            let t = s.spawn(move || code(&q, "add", json!({"item": "a"})));
            let call = find(&r, ".call");
            if taken {
                fs::rename(&call, call.with_extension("taken")).unwrap();
            }
            drop(desk);
            assert_eq!(t.join().unwrap(), expected);
        }
    });
    assert_eq!(code(&p, "show", json!({})), "window_closed");
    // The next one starts clean.
    r.with_window(|desk| {
        assert_eq!(r.calls(), [""; 0]);
        assert_eq!(desk.undo_list().unwrap().len(), 0);
    });
}

#[test]
fn an_action_that_panics() {
    let r = Rig::new("panic");
    let p = r.port(Rig::options());
    let (desk, mut a) = (r.port(Rig::options()).desk().unwrap(), app());
    a.items = vec!["a".into(), "b".into()];
    let mut run = |expected: &str| {
        thread::scope(|s| {
            let t = s.spawn(|| code(&p, "crash", json!({})));
            while !t.is_finished() {
                let go = std::panic::AssertUnwindSafe(|| desk.serve(&mut a));
                let _ = std::panic::catch_unwind(go);
                thread::sleep(ms(2));
            }
            assert_eq!(t.join().unwrap(), expected);
        });
        assert_eq!(a.items.len(), 2);
    };
    run("needs_person");
    desk.accept(&desk.requests().unwrap()[0].id).unwrap();
    run("action_failed");
    // The yes is spent.
    run("needs_person");
    assert_eq!((r.calls().len(), desk.undo_list().unwrap().len()), (0, 0));
}

#[test]
fn only_its_own_calls_and_nothing_of_others() {
    let r = Rig::new("others");
    let p = r.port(Rig::options());
    let mine = ["notes.txt", "x.call", "0123.answer", "photo.json"];
    for d in ["calls", "connections", "."] {
        for f in mine {
            fs::write(r.dir.join(d).join(f), "mine").unwrap();
        }
    }
    let desk = p.desk().unwrap();
    let window: Value = from_slice(&fs::read(r.dir.join("window.json")).unwrap()).unwrap();
    let letter = |version: u64, window: &Value, kind: &str, action: &str| {
        json!({"version": version, "window": window, "kind": kind, "name": null, "via": "test", "read_only": false, "action": action, "args": {"item": "z"}}).to_string()
    };
    let put =
        |id: &str, text: &str| fs::write(r.dir.join(format!("calls/{id}.call")), text).unwrap();
    let id = |c: char| c.to_string().repeat(32);
    // Whoever made this one is gone.
    put(&id('a'), &letter(1, &window["id"], "call", "add"));
    assert_eq!(desk.serve(&mut app()), Ok(0));
    assert!(!r.dir.join(format!("calls/{}.call", id('a'))).exists());
    // These are waited for, and they are not for this window, or not understood.
    let wait = json!({"version": 1, "window": window["id"], "kind": "call", "name": null, "via": "", "read_only": false, "action": "wait", "args": {"seconds": 50}}).to_string();
    let all = [
        (
            'b',
            letter(1, &json!(id('0')), "call", "add"),
            "window_closed",
        ),
        (
            'c',
            letter(2, &window["id"], "call", "add"),
            "other_version",
        ),
        ('d', "{\"version\":1".to_owned(), "io_error"),
        (
            'e',
            letter(1, &window["id"], "other", "add"),
            "other_version",
        ),
        // The window never waits.
        ('f', wait, ""),
    ];
    for (c, text, expected) in all {
        let lock = fs::File::create(r.dir.join(format!("calls/{}.lock", id(c)))).unwrap();
        lock.lock().unwrap();
        put(&id(c), &text);
        let t = Instant::now();
        assert_eq!(desk.serve(&mut app()), Ok(1));
        assert!(t.elapsed() < ms(1000));
        let v: Value =
            from_slice(&fs::read(r.dir.join(format!("calls/{}.answer", id(c)))).unwrap()).unwrap();
        assert_eq!(v["error"]["code"].as_str().unwrap_or_default(), expected);
    }
    assert_eq!(r.ran.load(SeqCst), 0);
    let _ = desk.connections();
    drop(desk);
    drop(p.desk().unwrap());
    for d in ["calls", "connections", "."] {
        for f in mine {
            assert_eq!(
                fs::read_to_string(r.dir.join(d).join(f)).unwrap(),
                "mine",
                "{d}/{f}"
            );
        }
    }
    assert_eq!(r.calls().len(), mine.len());
}

#[test]
fn secrets_do_not_travel() {
    let r = Rig::new("secrets");
    let p = r.port(Rig::options());
    let desk = r.port(Rig::options()).desk().unwrap();
    // Nobody serves: if it were written, it would be there.
    assert_eq!(
        code(&p, "login", json!({"token": SECRET})),
        "secret_not_carried"
    );
    assert!(!written(&r.dir).contains(SECRET));
    drop(desk);
    let p = r.port(Rig::options().secrets_in_calls(true));
    r.with_window(|_| {
        call(&p, "login", json!({"token": SECRET})).unwrap();
        assert!(!written(&r.dir).contains(SECRET));
    });
}

#[test]
fn many_at_once_and_none_twice() {
    let r = Rig::new("many");
    r.with_window(|_| {
        thread::scope(|s| {
            for t in 0..4 {
                let p = r.port(Rig::options());
                s.spawn(move || {
                    for n in 0..10 {
                        call(&p, "add", json!({"item": format!("{t}-{n}")})).unwrap();
                    }
                });
            }
        });
        let l = call(&r.port(Rig::options()), "show", json!({})).unwrap();
        let mut l: Vec<String> = l
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.to_string())
            .collect();
        l.sort();
        l.dedup();
        assert_eq!((l.len(), r.ran.load(SeqCst)), (40, 40));
    });
}

#[test]
fn one_window_at_a_time() {
    let r = Rig::new("two");
    let (p, q) = (r.port(Rig::options()), r.port(Rig::options()));
    let (first, mut a) = (p.desk().unwrap(), app());
    first
        .change(&mut a, "add", |a| {
            a.items.push("x".into());
            Ok(())
        })
        .unwrap();
    let e = q.desk().err().unwrap();
    assert_eq!(e.code, "window_open");
    assert!(e.message.contains("with `ai` or `mcp`"), "{e:?}");
    assert_eq!(first.undo_list().unwrap().len(), 1);
    drop(first);
    assert_eq!(q.desk().unwrap().undo_list().unwrap().len(), 0);
}

#[test]
fn waiting_does_not_stop_the_window_nor_fill_its_lists() {
    let r = Rig::new("wait");
    let p = r.port(Rig::options());
    let desk = r.port(Rig::options()).desk().unwrap();
    let mut app = app();
    let woken = Arc::new(AtomicUsize::new(0));
    let w = woken.clone();
    desk.on_call(move || {
        w.fetch_add(1, SeqCst);
    })
    .unwrap();
    thread::scope(|s| {
        let t = s.spawn(|| {
            let v = call(&p, "wait", json!({"seconds": 1})).unwrap();
            assert_eq!(v["changed"], false);
            call(&p, "wait", json!({"seconds": 30, "since": v["mark"]})).unwrap()
        });
        let start = Instant::now();
        // The window sleeps until it is told that there is something to do.
        while woken.load(SeqCst) == 0 && start.elapsed() < ms(1000) {
            thread::sleep(ms(2));
        }
        let mut longest = Duration::ZERO;
        while !t.is_finished() && start.elapsed() < ms(20_000) {
            let turn = Instant::now();
            desk.serve(&mut app).unwrap();
            longest = longest.max(turn.elapsed());
            // The person types: no `desk.change`.
            if start.elapsed() > ms(1500) && app.items.is_empty() {
                app.items.push("typed".into());
            }
            thread::sleep(ms(2));
        }
        assert_eq!(t.join().unwrap()["changed"], true);
        assert!(
            start.elapsed() < ms(5000) && longest < ms(500),
            "{longest:?}"
        );
    });
    assert!(woken.load(SeqCst) > 0);
    let l = desk.activity().unwrap();
    assert_eq!(
        l.iter()
            .map(|a| (a.action.as_str(), a.times))
            .collect::<Vec<_>>(),
        [("wait", 2)]
    );
    assert!(desk.history(10).unwrap().is_empty());
}

/// The requests are only in the window, and `wait` looks from outside.
#[test]
fn wait_knows_what_the_window_has_of_the_one_who_waits() {
    let r = Rig::new("wait_knows");
    let p = r.port(Rig::options());
    r.with_window(|desk| {
        call(&p, "add", json!({"item": "a"})).unwrap();
        assert_eq!(code(&p, "wipe", json!({})), "needs_person");
        let v = call(&p, "wait", json!({"seconds": 1})).unwrap();
        assert!(
            v["message"].as_str().unwrap().contains("not answered yet"),
            "{v}"
        );
        // Of another one, it says nothing.
        let other = Caller::new(Some("bob"), "test").can_wait(true);
        let one = Map::from_iter([("seconds".to_string(), json!(1))]);
        let v = p.call(&mut app(), &other, "wait", one).unwrap().data;
        assert!(v.get("message").is_none(), "{v}");
        // The yes came before the wait, which does not let the time go by.
        desk.accept(&desk.requests().unwrap()[0].id).unwrap();
        let start = Instant::now();
        let v = call(&p, "wait", json!({"seconds": 50})).unwrap();
        assert!(start.elapsed() < ms(20_000), "{v}");
        assert_eq!(v["answered"][0]["answer"], "accepted");
        assert!(v.get("message").is_none(), "{v}");
        // But it does if something else still waits.
        assert_eq!(code(&p, "crash", json!({})), "needs_person");
        let start = Instant::now();
        let v = call(&p, "wait", json!({"seconds": 1})).unwrap();
        assert!(start.elapsed() >= ms(1000), "{v}");
        call(&p, "wipe", json!({})).unwrap();
    });
}

/// The window would stop, so there it never waits, and it says so.
#[test]
fn wait_in_the_window_itself_says_that_it_does_not_wait() {
    let r = Rig::new("wait_inside");
    let p = r.port(Rig::options());
    let desk = p.desk().unwrap();
    let mut app = app();
    desk.serve(&mut app).unwrap();
    let who = Caller::new(Some("eve"), "test").can_wait(true);
    let start = Instant::now();
    let v = p.call(&mut app, &who, "wait", Map::new()).unwrap().data;
    assert!(start.elapsed() < ms(5000));
    assert!(
        v["message"].as_str().unwrap().contains("did not wait"),
        "{v}"
    );
}

#[test]
fn a_window_that_sleeps_puts_its_file_right() {
    let r = Rig::new("sleeps");
    let p = r.port(Rig::options());
    let desk = r.port(Rig::options()).desk().unwrap();
    let (wake, woken) = std::sync::mpsc::channel();
    desk.on_call(move || wake.send(()).unwrap_or_default())
        .unwrap();
    let mut a = app();
    desk.serve(&mut a).unwrap();
    let file = r.dir.join("window.json");
    let good = fs::read_to_string(&file).unwrap();
    fs::write(&file, "{").unwrap();
    assert_eq!(
        code(&p, "add", json!({"item": "a"})),
        "window_not_answering"
    );
    let start = Instant::now();
    while fs::read_to_string(&file).unwrap() != good {
        assert!(start.elapsed() < ms(5000));
        if woken.recv_timeout(ms(20)).is_ok() {
            desk.serve(&mut a).unwrap();
        }
    }
    // Nothing to do: it is left to sleep.
    while woken.try_recv().is_ok() {}
    assert!(woken.recv_timeout(ms(1500)).is_err());
}

#[test]
fn undo_does_not_step_on_what_the_person_typed() {
    let r = Rig::new("typed");
    let p = r.port(Rig::options());
    let (desk, mut a) = (p.desk().unwrap(), app());
    let who = Caller::new(None, "test");
    // Which of the copies is the one of the window.
    desk.serve(&mut a).unwrap();
    let mut mark = Mark::default();
    desk.changed_since(&mut mark);
    let args = json!({"item": "a"}).as_object().unwrap().clone();
    p.call(&mut a, &who, "add", args).unwrap();
    assert!(desk.changed_since(&mut mark));
    a.items.push("typed".into());
    let e = p.call(&mut a, &who, "undo", Map::new()).unwrap_err();
    assert_eq!((e.code.as_ref(), a.items.len()), ("changed_since", 2));
    a.items.pop();
    p.call(&mut a, &who, "undo", Map::new()).unwrap();
    assert!(a.items.is_empty());
}

#[test]
fn follow_goes_through_the_window() {
    let r = Rig::new("follow");
    let p = r.port(Rig::options());
    let mut out = Vec::new();
    thread::scope(|s| {
        s.spawn(|| {
            thread::sleep(ms(200));
            r.with_window(|_| {
                thread::sleep(ms(300));
                call(&r.port(Rig::options()), "add", json!({"item": "a"})).unwrap();
                thread::sleep(ms(300));
            });
        });
        let line = ["follow", "seconds=2"].map(String::from);
        assert!(p.cli(&mut app(), line, &mut out).unwrap());
    });
    let l: Vec<Value> = std::str::from_utf8(&out)
        .unwrap()
        .lines()
        .map(|l| from_str(l).unwrap())
        .collect();
    let seen: Vec<(&str, &str)> = l
        .iter()
        .map(|v| {
            (
                v["event"].as_str().unwrap(),
                v["data"]["phase"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    let expected = [
        ("start", "closed"),
        ("change", "standby"),
        ("change", "standby"),
        ("change", "closed"),
        ("end", ""),
    ];
    assert_eq!(seen, expected);
}

/// An antivirus or a copy to the cloud can have a file open for a moment, and Windows then refuses
/// to rename it.
#[cfg(windows)]
#[test]
fn a_file_that_somebody_has_open() {
    use std::os::windows::fs::OpenOptionsExt;
    let lock = |p: &Path| loop {
        if let Ok(f) = fs::OpenOptions::new().read(true).share_mode(0).open(p) {
            return f;
        }
        thread::sleep(ms(1));
    };
    let hold = |r: &Rig| lock(&find(r, ".call"));
    // The window does not do it until it is certain that it is the one doing it.
    let r = Rig::new("held");
    let (p, mut a) = (r.port(Rig::options()), app());
    let desk = r.port(Rig::options()).desk().unwrap();
    thread::scope(|s| {
        let t = s.spawn(|| call(&p, "add", json!({"item": "a"})));
        let file = hold(&r);
        assert_eq!((desk.serve(&mut a), r.ran.load(SeqCst)), (Ok(0), 0));
        drop(file);
        assert_eq!(desk.serve(&mut a), Ok(1));
        assert_eq!(t.join().unwrap(), Ok(json!(1)));
    });
    drop(desk);
    // And whoever asked does not say that nothing was done until it has taken it back.
    let r = Rig::new("held_back");
    let p = r.port(Rig::options().window_answers(ms(100)));
    let desk = r.port(Rig::options()).desk().unwrap();
    thread::scope(|s| {
        let t = s.spawn(|| code(&p, "add", json!({"item": "a"})));
        let file = hold(&r);
        thread::sleep(ms(800));
        assert!(!t.is_finished());
        drop(file);
        assert_eq!(t.join().unwrap(), "window_not_answering");
    });
    assert_eq!((desk.serve(&mut a), r.ran.load(SeqCst)), (Ok(0), 0));
    drop(desk);

    // Not being able to see whether somebody waits is not the same as nobody waiting.
    let r = Rig::new("held_lock");
    let p = r.port(Rig::options());
    let desk = r.port(Rig::options()).desk().unwrap();
    thread::scope(|s| {
        let t = s.spawn(|| call(&p, "add", json!({"item": "a"})));
        // The caller has it open, so nobody else can ask for it alone: refuse it in another way.
        let path = find(&r, ".call").with_extension("lock");
        let mut rights = fs::metadata(&path).unwrap().permissions();
        rights.set_readonly(true);
        fs::set_permissions(&path, rights.clone()).unwrap();
        assert_eq!(desk.serve(&mut app()), Ok(0));
        #[allow(clippy::permissions_set_readonly_false)]
        rights.set_readonly(false);
        fs::set_permissions(&path, rights).unwrap();
        assert_eq!(desk.serve(&mut app()), Ok(1));
        assert_eq!(t.join().unwrap(), Ok(json!(1)));
    });

    // Nor the answer, nor the window, is lost for not being readable for a while.
    let p = r.port(Rig::options());
    thread::scope(|s| {
        let t = s.spawn(|| call(&p, "slow", json!({"ms": 900})));
        let w = s.spawn(|| {
            find(&r, ".taken");
            let file = lock(&r.dir.join("window.json"));
            thread::sleep(ms(500));
            drop(file);
        });
        let mut a = app();
        while !t.is_finished() {
            desk.serve(&mut a).unwrap();
        }
        w.join().unwrap();
        assert_eq!(t.join().unwrap(), Ok(json!("done")));
    });

    // An answer that cannot be written waits, and the window does not.
    let p = r.port(Rig::options().call_lasts(ms(300)));
    thread::scope(|s| {
        let t = s.spawn(|| call(&p, "add", json!({"item": "late"})).unwrap_err());
        let tmp = find(&r, ".call").with_extension("tmp");
        fs::write(&tmp, "").unwrap();
        let file = lock(&tmp);
        let mut a = app();
        assert_eq!(desk.serve(&mut a), Ok(1));
        let start = Instant::now();
        for _ in 0..5 {
            desk.serve(&mut a).unwrap();
        }
        assert!(start.elapsed() < ms(100), "{:?}", start.elapsed());
        let e = t.join().unwrap();
        assert_eq!(e.code, "still_running");
        let id = tmp.file_stem().unwrap().to_str().unwrap().to_owned();
        assert_eq!(code(&p, "result", json!({"id": id})), "still_running");
        drop(file);
        desk.serve(&mut a).unwrap();
        assert_eq!(call(&p, "result", json!({"id": id})), Ok(json!(1)));
    });

    // A window that sleeps until it is called comes back for it by itself.
    let p = r.port(Rig::options());
    let (wake, woken) = std::sync::mpsc::channel();
    desk.on_call(move || wake.send(()).unwrap_or_default())
        .unwrap();
    thread::scope(|s| {
        let t = s.spawn(|| call(&p, "add", json!({"item": "a"})));
        let tmp = find(&r, ".call").with_extension("tmp");
        fs::write(&tmp, "").unwrap();
        let file = lock(&tmp);
        let (mut a, start) = (app(), Instant::now());
        while desk.serve(&mut a) != Ok(1) {}
        s.spawn(move || {
            thread::sleep(ms(200));
            drop(file);
        });
        while !t.is_finished() {
            if woken.recv_timeout(ms(20)).is_ok() {
                desk.serve(&mut a).unwrap();
            }
            assert!(start.elapsed() < ms(5000));
        }
        assert_eq!(t.join().unwrap(), Ok(json!(1)));
    });

    // An answer that cannot be read yet is not a failure.
    thread::scope(|s| {
        let t = s.spawn(|| call(&p, "add", json!({"item": "a"})));
        let path = find(&r, ".call");
        fs::rename(&path, path.with_extension("taken")).unwrap();
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .open(path.with_extension("answer"))
            .unwrap();
        std::io::Write::write_all(&mut file, br#"{"ok": true, "data": "done"}"#).unwrap();
        thread::sleep(ms(600));
        assert!(!t.is_finished());
        drop(file);
        assert_eq!(t.join().unwrap(), Ok(json!("done")));
        fs::remove_file(path.with_extension("taken")).unwrap();
    });

    // If it never gets to know, it says so.
    let o = Rig::options().window_answers(ms(100)).call_lasts(ms(100));
    let p = r.port(o);
    thread::scope(|s| {
        let t = s.spawn(|| code(&p, "add", json!({"item": "a"})));
        let file = hold(&r);
        assert_eq!(t.join().unwrap(), "not_known");
        drop(file);
    });
    assert_eq!(desk.serve(&mut app()), Ok(0));

    // Calls that cannot be taken cost nothing.
    let p = r.port(Rig::options());
    thread::scope(|s| {
        let t = s.spawn(|| call(&p, "add", json!({"item": "x"})));
        let file = hold(&r);
        let start = Instant::now();
        for _ in 0..5 {
            assert_eq!(desk.serve(&mut app()), Ok(0));
        }
        assert!(start.elapsed() < ms(100), "{:?}", start.elapsed());
        drop(file);
        desk.serve(&mut app()).unwrap();
        t.join().unwrap().unwrap();
    });
}

#[test]
fn undo_keeps_what_serde_skips() {
    let r = Rig::new("skip");
    let p = r.port(Rig::options());
    let (desk, mut a) = (p.desk().unwrap(), app());
    desk.serve(&mut a).unwrap();
    let args = json!({"item": "a"}).as_object().unwrap().clone();
    let who = Caller::new(None, "test");
    p.call(&mut a, &who, "add", args).unwrap();
    a.draft = "typed".into();
    p.call(&mut a, &who, "undo", Map::new()).unwrap();
    assert_eq!((a.items.len(), a.draft.as_str()), (0, "typed"));
}

#[test]
fn a_second_window_does_not_stop_the_first() {
    let r = Rig::new("second");
    let (p, q) = (r.port(Rig::options()), r.port(Rig::options()));
    let (desk, mut a) = (p.desk().unwrap(), app());
    thread::scope(|s| {
        let t = s.spawn(|| q.desk().err().unwrap().code);
        while !t.is_finished() {
            desk.change(&mut a, "x", |a| {
                a.items.push("x".into());
                Ok(())
            })
            .unwrap();
            thread::sleep(ms(5));
        }
        assert_eq!(t.join().unwrap(), "window_open");
    });
}

#[test]
fn a_copy_in_the_same_process_is_not_the_window() {
    let r = Rig::new("copy");
    let p = r.port(Rig::options());
    let (desk, mut real) = (p.desk().unwrap(), app());
    desk.serve(&mut real).unwrap();
    thread::scope(|s| {
        let q = p.clone();
        let t = s.spawn(move || {
            let mut other = app();
            let args = json!({"item": "a"}).as_object().unwrap().clone();
            q.call(&mut other, &Caller::new(None, "test"), "add", args)
                .unwrap();
            other.items.len()
        });
        while !t.is_finished() {
            desk.serve(&mut real).unwrap();
            thread::sleep(ms(2));
        }
        assert_eq!((t.join().unwrap(), real.items.len()), (0, 1));
    });
    // Another document in the same window: what is noted was about the first one. But not while
    // somebody is changing those lists.
    assert_eq!(desk.undo_list().unwrap().len(), 1);
    let lock = fs::File::open(r.dir.join("state.lock")).unwrap();
    lock.lock().unwrap();
    assert_eq!(desk.serve(&mut app()).unwrap_err().code, "busy");
    assert_eq!(desk.undo_list().unwrap().len(), 1);
    drop(lock);
    desk.serve(&mut app()).unwrap();
    assert_eq!(desk.undo_list().unwrap().len(), 0);
}

#[test]
fn times_without_end() {
    let r = Rig::new("max");
    r.with_window(|_| {
        for o in [
            Rig::options().call_lasts(Duration::MAX),
            Rig::options().window_answers(Duration::MAX),
        ] {
            call(&r.port(o), "status", json!({})).unwrap();
        }
    });
}

#[test]
fn what_moves_by_itself_is_not_a_change() {
    let r = Rig::new("moves");
    let p = r.port(Rig::options());
    let (desk, mut a) = (r.port(Rig::options()).desk().unwrap(), app());
    thread::scope(|s| {
        let t = s.spawn(|| {
            let who = Caller::new(None, "test");
            let d = p.call(&mut app(), &who, "show", Map::new()).unwrap();
            let v = call(&p, "wait", json!({"seconds": 1})).unwrap();
            assert_eq!(v["changed"], false);
            let add = json!({"item": "a", "revision": d.revision});
            call(&p, "add", add).unwrap();
        });
        while !t.is_finished() {
            desk.serve(&mut a).unwrap();
            a.percent = a.percent.wrapping_add(1);
            thread::sleep(ms(5));
        }
    });
    assert_eq!(a.items.len(), 1);
}

#[test]
fn before_the_first_serve_nothing_waits_for_itself() {
    let r = Rig::new("first");
    let p = r.port(Rig::options());
    let _desk = p.desk().unwrap();
    let start = Instant::now();
    assert_eq!(code(&p, "show", json!({})), "window_not_answering");
    assert_eq!(code(&p, "wait", json!({})), "window_not_answering");
    assert!(start.elapsed() < ms(1000));
}

#[test]
fn an_action_can_replace_the_whole_state() {
    let r = Rig::new("swap");
    let p = r.port(Rig::options());
    let (desk, mut a) = (r.port(Rig::options()).desk().unwrap(), app());
    // Two calls for the same turn.
    let mut both = |x: &str, v: Value, y: &str, w: Value| {
        thread::scope(|s| {
            let one = s.spawn(|| call(&p, x, v).map_err(|e| e.code.into_owned()));
            find(&r, ".call");
            thread::sleep(ms(20));
            let two = s.spawn(|| call(&p, y, w).map_err(|e| e.code.into_owned()));
            while r.calls().iter().filter(|f| f.ends_with(".call")).count() < 2 {
                thread::sleep(ms(1));
            }
            let start = Instant::now();
            while !(one.is_finished() && two.is_finished()) {
                desk.serve(&mut a).unwrap();
                thread::sleep(ms(1));
            }
            assert!(start.elapsed() < ms(2000), "{:?}", start.elapsed());
            (one.join().unwrap(), two.join().unwrap())
        })
    };
    let (asked, added) = both("wipe", json!({}), "add", json!({"item": "a"}));
    assert_eq!((asked, added), (Err("needs_person".into()), Ok(json!(1))));
    // It fails: everything is as it was, also what the person has to answer.
    let fail = json!({"fail": true});
    let (swapped, added) = both("swap", fail, "add", json!({"item": "b"}));
    assert_eq!((swapped, added), (Err("on_purpose".into()), Ok(json!(2))));
    assert_eq!(desk.requests().unwrap().len(), 1);
    assert_eq!(desk.undo_list().unwrap().len(), 2);
    // It works, and can be undone.
    let (swapped, undone) = both("swap", json!({}), "undo", json!({}));
    assert_eq!((swapped, undone.is_ok()), (Ok(json!({})), true));
    // What was asked was about the one that is not there any more.
    assert_eq!(desk.requests().unwrap().len(), 0);
    assert_eq!(a.items, ["a", "b"]);
}

#[test]
fn result_belongs_to_the_port() {
    let dir = Rig::new("result");
    let p = Port::<App>::new("t", "1", &dir.dir)
        .action(read("result", "").run(|_: &App, _| Ok(json!(1))))
        .build();
    assert_eq!(p.err().unwrap().code, "invalid_setup");
}

/// A state written by hand, that goes back whole.
#[derive(Clone)]
struct Own(u64, u32);
impl State for Own {
    type Before = Self;
    fn in_memory() -> bool {
        true
    }
    fn identity(&self) -> u64 {
        self.0
    }
    fn before(&self) -> Self {
        self.clone()
    }
    fn rollback(&mut self, b: Self) {
        *self = b;
    }
    fn reload(&mut self) -> Result<(), Fail> {
        Ok(())
    }
    fn save(&mut self) -> Result<(), Fail> {
        Ok(())
    }
}

#[test]
fn a_failed_replacement_in_a_state_of_the_app() {
    let r = Rig::new("own");
    let p = Port::new("t", "1", &r.dir)
        .options(options())
        .action(change("swap", "").run(|s: &mut Own, _| {
            *s = Own(2, 0);
            Err(Fail::new("on_purpose", ""))
        }))
        .action(ask("up", "").run(|s: &mut Own, _| {
            s.1 += 1;
            Ok(json!({}))
        }))
        .build()
        .unwrap();
    let (desk, mut a) = (p.desk().unwrap(), Own(1, 0));
    desk.serve(&mut a).unwrap();
    let mut run = |action: &str| {
        let who = Caller::new(None, "test");
        let code = p
            .call(&mut a, &who, action, Map::new())
            .err()
            .map(|e| e.code);
        desk.serve(&mut a).unwrap();
        code.unwrap_or_default()
    };
    assert_eq!(run("up"), "needs_person");
    desk.accept(&desk.requests().unwrap()[0].id).unwrap();
    assert_eq!(run("swap"), "on_purpose");
    assert_eq!(run("up"), "");
    assert_eq!(a.1, 1);
}

#[test]
fn other_words_through_the_window() {
    let r = Rig::new("words");
    let o = || {
        Rig::options().words([
            ("status", "how"),
            ("phase", "moment"),
            ("result", "collect"),
            ("still_running", "not_yet"),
            ("window_closed", "shut"),
            ("data", "content"),
        ])
    };
    // Only the slow call is made by one that gives up soon.
    let (p, hasty) = (r.port(o()), r.port(o().call_lasts(ms(100))));
    let by = |p: &Port<App>, args: &[&str]| -> Value {
        let mut out = Vec::new();
        p.cli(&mut app(), args.iter().map(|a| a.to_string()), &mut out)
            .unwrap();
        from_slice(&out).unwrap()
    };
    let line = |args: &[&str]| by(&p, args);
    // Closed, the answer is made here; open, by the window. Both say the same words.
    let v = line(&["how"]);
    assert_eq!(v["content"]["moment"], "closed");
    assert_eq!(v["content"]["cannot_change_because"]["code"], "shut");
    assert_eq!(line(&["show"])["error"]["code"], "shut");
    let desk = r.port(o()).desk().unwrap();
    let end = AtomicBool::new(false);
    thread::scope(|s| {
        s.spawn(|| {
            let mut a = app();
            while !end.load(Relaxed) {
                desk.serve(&mut a).unwrap();
                thread::sleep(ms(2));
            }
        });
        let how = line(&["how"]);
        let wait = line(&["wait", "seconds=1"]);
        let slow = by(&hasty, &["slow", "ms=1000"]);
        let said = slow["error"]["message"].as_str().unwrap_or_default();
        let id = said.rsplit(' ').next().unwrap().trim_end_matches('.');
        let late = (0..500)
            .map(|_| {
                thread::sleep(ms(20));
                line(&["collect", &format!("id={id}")])
            })
            .find(|v| v["error"]["code"] != "not_yet")
            .unwrap_or_default();
        end.store(true, Relaxed);
        assert_eq!(how["content"]["moment"], "standby");
        assert_eq!(wait["content"]["how"]["moment"], "standby");
        assert_eq!(slow["error"]["code"], "not_yet");
        assert!(
            slow["error"]["message"]
                .as_str()
                .unwrap()
                .contains("`collect`")
        );
        assert_eq!(late["content"], "done");
    });
}

/// A window that answers something else, or that is from before some of it.
#[test]
fn a_strange_answer_of_the_window_is_an_error_and_not_a_crash() {
    let r = Rig::new("strange");
    let p = r.port(Rig::options());
    let _desk = r.port(Rig::options()).desk().unwrap();
    let answer = |text: &str| {
        thread::scope(|s| {
            let t = s.spawn(|| call(&p, "wait", json!({"seconds": 1})));
            let start = Instant::now();
            while !t.is_finished() && start.elapsed() < ms(20_000) {
                for f in r.calls() {
                    let Some(id) = f.strip_suffix(".call") else {
                        continue;
                    };
                    let file = |end: &str| r.dir.join(format!("calls/{id}.{end}"));
                    // Whole, as the window does it.
                    if fs::rename(file("call"), file("taken")).is_ok() {
                        fs::write(file("tmp"), text).unwrap();
                        fs::rename(file("tmp"), file("answer")).unwrap();
                        let _ = fs::remove_file(file("taken"));
                    }
                }
                thread::sleep(ms(1));
            }
            t.join().expect("no panic")
        })
    };
    for bad in [
        "[]",
        "\"x\"",
        "7",
        "true",
        r#"{"ok":true,"data":{},"mark":"m","answered":7}"#,
    ] {
        assert_eq!(answer(bad).unwrap_err().code, "io_error", "{bad}");
    }
    let old = r#"{"ok":true,"data":{},"mark":"m"}"#;
    assert_eq!(answer(old).unwrap()["answered"], json!([]));
}

/// Opening another document ends every yes, but not what the person never wants to be asked.
#[test]
fn a_no_to_everything_outlives_the_document() {
    let r = Rig::new("blocked");
    let p = Port::new("t", "1", &r.dir)
        .options(options())
        .action(change("swap", "").run(|s: &mut Own, _| {
            *s = Own(2, 0);
            Ok(json!({}))
        }))
        .action(ask("up", "").run(|_: &mut Own, _| Ok(json!({}))))
        .action(ask("down", "").run(|_: &mut Own, _| Ok(json!({}))))
        .build()
        .unwrap();
    let (desk, mut a) = (p.desk().unwrap(), Own(1, 0));
    desk.serve(&mut a).unwrap();
    let mut run = |action: &str| {
        let who = Caller::new(None, "test");
        let code = p
            .call(&mut a, &who, action, Map::new())
            .err()
            .map(|e| e.code);
        desk.serve(&mut a).unwrap();
        code.unwrap_or_default()
    };
    desk.block("up", None).unwrap();
    assert_eq!(run("down"), "needs_person");
    desk.accept(&desk.requests().unwrap()[0].id).unwrap();
    assert_eq!(run("swap"), "");
    assert_eq!(
        run("down"),
        "needs_person",
        "that yes was for the other one"
    );
    assert_eq!(run("up"), "rejected_by_person");
    // Now it is the window that shows another one.
    let mut b = Own(3, 0);
    desk.serve(&mut b).unwrap();
    assert!(desk.requests().unwrap().is_empty());
    let who = Caller::new(None, "test");
    let e = p.call(&mut b, &who, "up", Map::new()).unwrap_err();
    assert_eq!(e.code, "rejected_by_person");

    // It has its own limit.
    for n in 1..100 {
        desk.block("down", Some(&n.to_string())).unwrap();
    }
    let e = desk.block("down", None).unwrap_err();
    assert_eq!(e.code, "too_many_blocks");
    let l = desk.blocked().unwrap();
    assert_eq!((l.len(), l[1].topic.as_deref()), (100, Some("1")));
}

/// The person says nothing for a while, and the assistants are answered all the same.
#[test]
fn a_console_serves_while_nobody_types() {
    struct Quiet(std::sync::mpsc::Receiver<String>);
    impl std::io::Read for Quiet {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            let line = self.0.recv().unwrap_or_default();
            b[..line.len()].copy_from_slice(line.as_bytes());
            Ok(line.len())
        }
    }
    let r = Rig::new("console");
    let (send, lines) = std::sync::mpsc::channel();
    let port = r.port(Rig::options());
    let window = thread::spawn(move || {
        let mut a = Memory::new(Data::default());
        let desk = port.desk().unwrap();
        let mut out = Vec::new();
        let input = std::io::BufReader::new(Quiet(lines));
        desk.console()
            .show(|a: &App| a.items.clone())
            .run_with(&mut a, input, &mut out)
            .unwrap();
        String::from_utf8(out).unwrap()
    });
    let far = r.port(Rig::options());
    let mut a = Memory::new(Data::default());
    let who = Caller::new(Some("far"), "cli");
    let mut add = |item: &str| {
        let args = json!({"item": item}).as_object().unwrap().clone();
        far.call(&mut a, &who, "add", args)
    };
    let start = Instant::now();
    while add("one").is_err() {
        assert!(start.elapsed() < ms(5000));
        thread::sleep(ms(10));
    }
    assert_eq!(add("two").unwrap().data, json!(2));
    send.send("\n".into()).unwrap();
    thread::sleep(ms(200));
    drop(send);
    let out = window.join().unwrap();
    assert!(out.ends_with("one\ntwo\n> "), "{out}");
}

/// What was typed before the request was seen does not count, also if attending it took a while.
#[test]
fn a_console_counts_the_pause_from_when_it_was_typed() {
    struct Ahead(u8, Arc<AtomicBool>);
    impl std::io::Read for Ahead {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            self.0 += 1;
            if self.0 == 1 {
                // Until the request is on the screen and the other call is being attended.
                while !self.1.load(SeqCst) {
                    thread::sleep(ms(5));
                }
                thread::sleep(ms(100));
            }
            let line: &[u8] = match self.0 {
                1 => b"yes 1\n",
                _ => b"",
            };
            b[..line.len()].copy_from_slice(line);
            Ok(line.len())
        }
    }
    let r = Rig::new("console_ahead");
    let port = r.port(Rig::options().yes_after(ms(1000)));
    let mut a = Memory::new(Data::default());
    a.items.push("one".into());
    let desk = port.desk().unwrap();
    desk.serve(&mut a).unwrap();
    let far = r.port(Rig::options());
    let ready = Arc::new(AtomicBool::new(false));
    let go = ready.clone();
    let assistant = thread::spawn(move || {
        let (mut b, who) = (Memory::new(Data::default()), Caller::new(None, "cli"));
        let asked = far.call(&mut b, &who, "crash", Map::new());
        assert_eq!(asked.unwrap_err().code, "needs_person");
        go.store(true, SeqCst);
        let v = json!({"ms": 1500}).as_object().unwrap().clone();
        far.call(&mut b, &who, "slow", v).unwrap();
    });
    let mut out = Vec::new();
    let input = std::io::BufReader::new(Ahead(0, ready));
    desk.console().run_with(&mut a, input, &mut out).unwrap();
    assert_eq!(desk.requests().unwrap()[0].answer, Answer::Pending);
    desk.serve(&mut a).unwrap();
    assistant.join().unwrap();
    assert!(
        String::from_utf8(out)
            .unwrap()
            .contains("only a moment ago")
    );
}

/// While it is not known which window is open, a call that was taken is not said to be done, not done, or
/// still running.
#[test]
fn a_damaged_window_file() {
    let r = Rig::new("window_file");
    let p = r.port(Rig::options().call_lasts(ms(100)));
    let desk = p.desk().unwrap();
    let mut a = app();
    desk.serve(&mut a).unwrap();
    let file = r.dir.join("window.json");
    let good = fs::read_to_string(&file).unwrap();
    let id = "e".repeat(32);
    let taken = r.dir.join(format!("calls/{id}.taken"));
    let ask = || code(&p, "result", json!({"id": id}));
    for bad in ["{", "{}", ""] {
        fs::write(&file, bad).unwrap();
        let e = call(&p, "add", json!({"item": "a"})).unwrap_err();
        assert_eq!(e.code, "window_not_answering");
        assert!(e.message.contains("not ready"), "{e}");
        fs::write(&taken, "{\"version\":").unwrap();
        assert_eq!(ask(), "not_known");
        assert!(taken.exists());
    }
    // Without the file it looks closed, as while it opens. It still says nothing of what was done.
    fs::remove_file(&file).unwrap();
    assert_eq!(code(&p, "add", json!({"item": "a"})), "window_closed");
    assert_eq!(call(&p, "status", json!({})).unwrap()["phase"], "closed");
    assert_eq!(ask(), "not_known");
    assert_eq!(r.calls().len(), 1);
    // The window puts it right by itself, and the calls go on.
    thread::sleep(ms(1100));
    desk.serve(&mut a).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), good);
    assert_eq!(ask(), "not_known");
    // Not if it is of another version.
    let other = r#"{"version":2,"id":"x"}"#;
    fs::write(&file, other).unwrap();
    thread::sleep(ms(1100));
    desk.serve(&mut a).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), other);
    // Closed: nobody will finish it.
    drop(desk);
    fs::write(&taken, "{\"version\":").unwrap();
    assert_eq!(ask(), "window_cut");
    assert_eq!(ask(), "no_such_call");
}
