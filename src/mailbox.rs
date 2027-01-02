//! Calls for a window that keeps its data only in memory: the process that an assistant starts leaves each
//! one in a file, and the window does it and leaves the answer in another.
//! `docs/other-languages/mailbox.md` describes those files, for other languages too: keep both the same.

use crate::{
    Arg, Caller, Desk, Fail, Options, State,
    action::{Action, Builtin, Run},
    files::{Files, Lock, held},
    follow::Look,
    port::{Done, Inner, Pause},
    util,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    fs,
    io::{self, ErrorKind},
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    thread::{self, sleep},
    time::{Duration, Instant, SystemTime},
};

const VERSION: u64 = 1;
const FOLDER: &str = "calls";
const WINDOW: &str = "window.json";
/// `serve` leaves the rest for the next time after this long, so that the window keeps drawing.
const TURN: Duration = Duration::from_millis(10);
/// An answer that nobody collected is gone after this.
const KEPT: Duration = Duration::from_secs(600);
const ENDINGS: [&str; 6] = ["call", "taken", "gone", "answer", "lock", "tmp"];

/// One call, as it travels.
#[derive(Serialize, Deserialize)]
struct Letter {
    version: u64,
    /// The window it is for. Another one does not do it: it answers `window_closed`.
    window: String,
    /// `call`, or `look` for what `wait` and `follow` need.
    kind: String,
    name: Option<String>,
    via: String,
    read_only: bool,
    action: String,
    args: Map<String, Value>,
}

fn window_file(id: &str) -> String {
    json!({"version": VERSION, "id": id}).to_string()
}
fn closed() -> Fail {
    Fail::new(
        "window_closed",
        "Nothing was done. This app keeps its data in its window, and it is closed. Ask the person to open it.",
    )
}

impl Files {
    fn letter(&self, id: &str, ending: &str) -> PathBuf {
        self.dir().join(FOLDER).join(format!("{id}.{ending}"))
    }
    /// The files here that are ours, by their name: `(id, ending)`. Anything else is left alone.
    fn letters(&self) -> io::Result<Vec<(String, String)>> {
        let mut out = Vec::new();
        for e in fs::read_dir(self.dir().join(FOLDER))? {
            let name = e?.file_name();
            if let Some((id, end)) = name.to_str().and_then(|n| n.split_once('.'))
                && util::is_id(id)
                && ENDINGS.contains(&end)
            {
                out.push((id.to_owned(), end.to_owned()));
            }
        }
        Ok(out)
    }
    /// The calls that wait for the window, oldest first.
    fn calls(&self) -> io::Result<Vec<String>> {
        let mut calls: Vec<(SystemTime, String)> = self
            .letters()?
            .into_iter()
            .filter(|(_, end)| end == "call")
            .filter_map(|(id, _)| {
                let m = fs::metadata(self.letter(&id, "call")).ok()?;
                Some((m.modified().ok()?, id))
            })
            .collect();
        calls.sort();
        Ok(calls.into_iter().map(|(_, id)| id).collect())
    }
    /// The window that is open now. It is an error if there is one and it is not known which. Without the
    /// file it is only opening, and for a call that is still closed. A damaged one is put right by the
    /// window when it serves.
    fn window_id(&self) -> Result<Option<String>, Fail> {
        if !self.window_open()? {
            return Ok(None);
        }
        let bytes = util::read(&self.dir().join(WINDOW))?.ok_or_else(closed)?;
        let v: Value = serde_json::from_slice(&bytes).unwrap_or_default();
        let id = v["id"].as_str().map(str::to_owned);
        id.map(Some).ok_or_else(|| {
            Fail::new(
                "window_not_answering",
                "Nothing was done. The app's window is open, but not ready. Try again in a moment.",
            )
        })
    }
    /// Only for the window: whether the file that has to say which one it is does not say it. What
    /// another version wrote is left alone.
    fn window_lost(&self, id: &str) -> io::Result<bool> {
        let there = util::read(&self.dir().join(WINDOW))?;
        let v = there.and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        let v = v.unwrap_or_default();
        let other = v["version"].as_u64().is_some_and(|n| n != VERSION);
        Ok(!other && v["id"] != id)
    }
    fn keep_window(&self, id: &str) -> io::Result<()> {
        if !self.window_lost(id)? {
            return Ok(());
        }
        let path = self.dir().join(WINDOW);
        util::write_whole(&path, window_file(id).as_bytes(), false)
    }
    /// Whether the one that made this call is still waiting. An error means that it is not known now.
    fn waited_for(&self, id: &str) -> io::Result<bool> {
        let f = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(self.letter(id, "lock"));
        match f {
            Ok(f) => held(&f),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }
    /// The window tries once each time, because it cannot stop; the others insist.
    fn put(&self, id: &str, ending: &str, bytes: &[u8], times: u32) -> io::Result<()> {
        let tmp = self.letter(id, "tmp");
        util::write_through(&tmp, &self.letter(id, ending), bytes, false, times)
    }
    /// Only one of the two sides gets to move a call: the window to do it, or whoever made it to take
    /// it back. `Ok(false)`: the other one was first.
    fn move_call(&self, id: &str, to: &str, times: u32) -> io::Result<bool> {
        let r = util::insist(times, || {
            fs::rename(self.letter(id, "call"), self.letter(id, to))
        });
        match r {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }
    /// Whoever made the call takes it back. Only `true` means that nobody will do it.
    fn take_back(&self, id: &str) -> bool {
        let done = matches!(self.move_call(id, "gone", util::INSIST), Ok(true));
        if done {
            self.discard(id, &["gone"]);
        }
        done
    }
    fn discard(&self, id: &str, endings: &[&str]) {
        for e in endings {
            // Whatever cannot be deleted now is deleted by the next window.
            let _ = fs::remove_file(self.letter(id, e));
        }
    }
    /// Takes away what nobody will come for.
    fn sweep(&self, all: bool) -> io::Result<()> {
        for (id, end) in self.letters()? {
            if self.waited_for(&id).unwrap_or(true) {
                continue;
            }
            let old = || {
                fs::metadata(self.letter(&id, &end))
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| {
                        SystemTime::now()
                            .duration_since(t)
                            .is_ok_and(|age| age > KEPT)
                    })
            };
            if all || old() {
                self.discard(&id, &[&end]);
            }
        }
        Ok(())
    }
}

/// The window's end of it.
pub(crate) struct Serving {
    window: String,
    /// Answers that could not be written yet. What they answer is already done.
    late: Vec<(String, Vec<u8>)>,
    swept: Instant,
    /// When it last looked at the file that says which window this is.
    looked: Instant,
    open: Arc<AtomicBool>,
    /// There are late answers, so the window has to come back even if nobody calls.
    owes: Arc<AtomicBool>,
}
impl Serving {
    /// Called with the lock of the window held.
    pub fn start(files: &Files) -> Result<Self, Fail> {
        let window = util::random_id();
        files.sweep(true)?;
        let text = window_file(&window);
        util::write_whole(&files.dir().join(WINDOW), text.as_bytes(), false)?;
        Ok(Self {
            window,
            late: Vec::new(),
            swept: Instant::now(),
            looked: Instant::now(),
            open: Arc::new(AtomicBool::new(true)),
            owes: Arc::default(),
        })
    }
    pub fn stop(&mut self, files: &Files) {
        self.open.store(false, SeqCst);
        // There is no next time.
        self.deliver(files, util::INSIST);
        let _ = files.sweep(true);
    }
    /// What has to be done from time to time, whether there are calls or not.
    fn tidy(&mut self, files: &Files) {
        self.deliver(files, 1);
        if self.swept.elapsed() > Duration::from_secs(60) {
            self.swept = Instant::now();
            let _ = files.sweep(false);
        }
        if self.looked.elapsed() > Duration::from_secs(1) {
            self.looked = Instant::now();
            let _ = files.keep_window(&self.window);
        }
    }
    fn deliver(&mut self, files: &Files, times: u32) {
        self.late.retain(|(id, bytes)| {
            let done = files.put(id, "answer", bytes, times).is_ok();
            if done {
                files.discard(id, &["taken"]);
            }
            !done
        });
        self.owes.store(!self.late.is_empty(), SeqCst);
    }
}

/// A call that was taken gets an answer, even if the action panics.
struct Taken<'a> {
    files: &'a Files,
    serving: &'a Mutex<Serving>,
    id: String,
    answer: Option<Value>,
}
impl Drop for Taken<'_> {
    fn drop(&mut self) {
        let failed = || {
            Done::json(&Err(Fail::new(
                "action_failed",
                "The app failed while doing this. Its data is as it was before. If the action did something outside the app, it may have happened: check before repeating it.",
            )))
        };
        let v = self.answer.take().unwrap_or_else(failed);
        let late = (self.id.clone(), v.to_string().into_bytes());
        let mut s = self.serving.lock().unwrap_or_else(PoisonError::into_inner);
        s.late.push(late);
        s.deliver(self.files, 1);
    }
}

impl<S: State + 'static> Desk<S> {
    /// Does what the assistants are asking for, if this app keeps its data in memory
    /// ([`Memory`](crate::Memory)). Call it often, from where your state lives: it never waits for
    /// anybody, and with nothing to do it only looks into a folder. The actions run here, so a slow
    /// one stops your window as a slow button would.
    ///
    /// Returns how many calls it did. After 10 milliseconds it leaves the rest for the next time. If it
    /// fails, the folder could not be read or was busy: nothing is lost, so show it and go on.
    ///
    /// The state you give here is the one that assistants use. If you give another one, undo and the
    /// requests start empty, because they were about the first. If the port is also used inside this
    /// process, call this once right after opening the desk: until then those calls fail at once.
    pub fn serve(&self, app: &mut S) -> Result<usize, Fail> {
        let i = &*self.port.inner;
        let Some(serving) = &self.serving else {
            return Ok(0);
        };
        i.adopt(app)?;
        // Its lock is not kept while the actions run.
        let window = {
            let mut s = serving.lock().unwrap_or_else(PoisonError::into_inner);
            s.tidy(&i.files);
            s.window.clone()
        };
        let calls = i.files.calls()?;
        let (start, mut done) = (Instant::now(), 0);
        for (n, id) in calls.into_iter().enumerate() {
            if n > 0 && start.elapsed() > TURN {
                break;
            }
            match i.files.waited_for(&id) {
                Ok(true) => {}
                // Whoever asked is gone: nobody would know that it was done.
                Ok(false) => {
                    i.files.discard(&id, &["call", "lock"]);
                    continue;
                }
                Err(_) => continue,
            }
            // Another program can have the file open for an instant. Then it is not done: next time.
            if !matches!(i.files.move_call(&id, "taken", 1), Ok(true)) {
                continue;
            }
            let mut taken = Taken {
                files: &i.files,
                serving,
                id,
                answer: None,
            };
            taken.answer = Some(match self.open_letter(&window, &taken.id) {
                Ok(letter) => self.attend(app, letter),
                Err(e) => Done::json(&Err(e)),
            });
            drop(taken);
            done += 1;
        }
        Ok(done)
    }

    fn open_letter(&self, window: &str, id: &str) -> Result<Letter, Fail> {
        let unread = || {
            Fail::new(
                "io_error",
                "The call could not be read, and nothing was done.",
            )
        };
        let bytes = util::read(&self.port.inner.files.letter(id, "taken"))?.ok_or_else(unread)?;
        let v: Value = serde_json::from_slice(&bytes).map_err(|_| unread())?;
        if v["version"] != VERSION {
            return Err(Fail::new(
                "other_version",
                "Nothing was done. The window is from another version of this app.",
            ));
        }
        let l: Letter = serde_json::from_value(v).map_err(|_| unread())?;
        if l.window != window {
            return Err(closed());
        }
        Ok(l)
    }

    fn attend(&self, app: &mut S, l: Letter) -> Value {
        let i = &*self.port.inner;
        let who = Caller::new(l.name.as_deref(), &util::clip(&l.via, 40)).read_only(l.read_only);
        match l.kind.as_str() {
            "call" => Done::json(&self.port.call(app, &who, &l.action, l.args)),
            "look" => match i.look(app, &who) {
                Ok(look) => {
                    let mut v = Done::json(&Ok(look.done));
                    v["mark"] = look.mark.into();
                    v["answered"] = look.answered;
                    v["pending"] = look.pending.into();
                    v
                }
                Err(e) => Done::json(&Err(e)),
            },
            _ => Done::json(&Err(Fail::new("other_version", "Nothing was done."))),
        }
    }

    /// Calls `wake` from another thread while there are calls waiting or answers to write, so that a window that only
    /// draws when something happens can wake up and call [`serve`](Desk::serve). `wake` must return
    /// at once and not touch your state: ask for a new frame, or send yourself a message. It ends with
    /// the desk. Does nothing if this app keeps its data on disk.
    pub fn on_call(&self, wake: impl Fn() + Send + 'static) -> Result<(), Fail> {
        let Some(serving) = &self.serving else {
            return Ok(());
        };
        let serving = serving.lock().unwrap_or_else(PoisonError::into_inner);
        let (port, open) = (self.port.clone(), serving.open.clone());
        let (owes, window) = (serving.owes.clone(), serving.window.clone());
        thread::Builder::new()
            .name("ia-port".into())
            .spawn(move || {
                let mut looked = Instant::now();
                while open.load(SeqCst) {
                    let waiting = |l: Vec<(String, String)>| l.iter().any(|(_, e)| e == "call");
                    if owes.load(SeqCst) || port.inner.files.letters().is_ok_and(waiting) {
                        wake();
                    }
                    // Without that file no call gets here, so nothing else would wake the window.
                    if looked.elapsed() > Duration::from_secs(1) {
                        looked = Instant::now();
                        if port.inner.files.window_lost(&window).unwrap_or(false) {
                            wake();
                        }
                    }
                    sleep(Duration::from_millis(20));
                }
            })?;
        Ok(())
    }
}

/// The window is in this process, but it has not said yet which state is the good one.
pub(crate) const NOT_KNOWN: u64 = 0;

/// The assistant's end of one call. Whatever happens, dropping it leaves nothing waiting.
struct Sent<'f> {
    files: &'f Files,
    id: String,
    lock: Option<Lock>,
}
impl Drop for Sent<'_> {
    fn drop(&mut self) {
        self.files.take_back(&self.id);
        self.lock = None;
        self.files.discard(&self.id, &["lock"]);
    }
}

impl<S: State + 'static> Inner<S> {
    /// This is not the data that the window has: it is another process, or another copy in this one.
    pub(crate) fn away(&self, app: &S) -> bool {
        S::in_memory() && *self.here() != Some(app.identity())
    }
    fn here(&self) -> MutexGuard<'_, Option<u64>> {
        self.here.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// The window says which state is the good one.
    pub(crate) fn adopt(&self, app: &S) -> Result<(), Fail> {
        if !S::in_memory() || !self.away(app) {
            return Ok(());
        }
        // Nobody can be answering a request about the old one meanwhile.
        let _lock = self.files.lock()?;
        let old = self.here().replace(app.identity());
        if old.is_some_and(|o| o != NOT_KNOWN) {
            self.files.forget_state();
        }
        Ok(())
    }
    /// An action can put a new value in place of the whole state. It is still the one of the window.
    /// Returns whether it was replaced.
    pub(crate) fn still_here(&self, before: u64, app: &S) -> bool {
        let (mut here, now) = (self.here(), app.identity());
        let replaced = S::in_memory() && *here == Some(before) && now != before;
        if replaced {
            *here = Some(now);
        }
        replaced
    }
    /// Has the window do it. Also returns whether the window got it, and so wrote it down.
    pub(crate) fn relay(
        &self,
        app: &mut S,
        who: &Caller,
        a: &Action<S>,
        args: Map<String, Value>,
        pause: Option<Pause<S>>,
    ) -> (Result<Done, Fail>, bool) {
        // Checked here too, so that what would be refused does not go through the disk.
        let args = match self.admit(who, a, args) {
            Ok(x) => x,
            Err(e) => return (Err(e), false),
        };
        // These run here, so the window never has to wait. `wait` only asks it how things are, each time it looks.
        if let Run::Builtin(Builtin::Help | Builtin::Result | Builtin::Wait) = a.run {
            return (self.dispatch(app, who, a, args, None, pause), false);
        }
        let secret = |x: &&Arg| x.secret && args.contains_key(&x.name);
        if let Some(x) = a.base.args.iter().find(secret)
            && !self.options.secrets_in_calls
        {
            return (
                Err(Fail::new(
                    "secret_not_carried",
                    format!(
                        "Nothing was done. `{}` is a secret, and it would go through the disk on its way to the window. Ask the person to put it in the app.",
                        x.name
                    ),
                )),
                false,
            );
        }
        let r = self.post(who, "call", &a.base.name, args);
        let is_closed = matches!(&r, Err(e) if e.code == "window_closed");
        if is_closed && matches!(a.run, Run::Builtin(Builtin::Status)) {
            return (Ok(self.closed_status()), false);
        }
        let arrived = !matches!(&r, Err(e) if ["window_closed", "window_not_answering", "window_cut", "not_known", "io_error"].contains(&&*e.code));
        (r.and_then(open_answer).map(|(d, _)| d), arrived)
    }

    /// What `status` says, for `wait` and `follow`. The window does not write it down.
    pub(crate) fn far_look(&self, who: &Caller) -> Result<Look, Fail> {
        match self
            .post(who, "look", "status", Map::new())
            .and_then(|mut v| {
                // A window from before does not send it.
                let answered = match v.get_mut("answered").map(Value::take) {
                    None => json!([]),
                    Some(l) if l.is_array() => l,
                    Some(_) => return Err(strange()),
                };
                let pending = v["pending"] == true;
                open_answer(v).map(|(done, mark)| (done, mark, (answered, pending)))
            }) {
            Ok((done, mark, mine)) => Ok(Look::new(done, mark, mine, self.quiet_key())),
            Err(e) if e.code == "window_closed" => {
                let done = self.closed_status();
                let mark = util::mark(self.files.key(), &done.data);
                let nothing = (json!([]), false);
                Ok(Look::new(done, mark, nothing, self.options.word("quiet")))
            }
            Err(e) => Err(e),
        }
    }

    fn closed_status(&self) -> Done {
        let e = closed();
        Done {
            data: self.options.said(json!({
                "phase": "closed",
                "can_now": {"read": false, "change": false},
                "cannot_change_because": {"code": e.code, "message": e.message},
                "app": {"name": self.name, "version": self.version},
                "window_open": false,
                "waiting_for_person": 0,
                "data": null,
            })),
            revision: None,
            warning: None,
        }
    }

    fn post(
        &self,
        who: &Caller,
        kind: &str,
        action: &str,
        args: Map<String, Value>,
    ) -> Result<Value, Fail> {
        let files = &self.files;
        if *self.here() == Some(NOT_KNOWN) {
            // This may be the thread that would have to do it.
            return Err(Fail::new(
                "window_not_answering",
                "Nothing was done. The app's window is still opening. Try again in a moment.",
            ));
        }
        let Some(window) = files.window_id()? else {
            return Err(closed());
        };
        // Leave the call for the window. The lock says that somebody is waiting for the answer.
        let id = util::random_id();
        let lock = files.wait_lock(&format!("{FOLDER}/{id}.lock"), Duration::from_secs(1))?;
        let _sent = Sent {
            files,
            id: id.clone(),
            lock: Some(lock),
        };
        let letter = Letter {
            version: VERSION,
            window: window.clone(),
            kind: kind.into(),
            name: who.name.clone(),
            via: who.via.clone(),
            read_only: who.read_only,
            action: action.into(),
            args,
        };
        let bytes =
            serde_json::to_vec(&letter).map_err(|e| Fail::new("io_error", e.to_string()))?;
        if let Err(e) = files.put(&id, "call", &bytes, util::INSIST) {
            files.discard(&id, &["tmp"]);
            return Err(e.into());
        }
        self.await_answer(&id, &window)
    }

    /// Waits until there is an answer, the window closes or the time is over. What it says was done, or
    /// not, has to be true: the assistant repeats the call or not by it.
    fn await_answer(&self, id: &str, window: &str) -> Result<Value, Fail> {
        let files = &self.files;
        let (start, mut taken, mut looked) = (Instant::now(), None, Instant::now());
        let options = &self.options;
        let limit = options.window_answers.saturating_add(options.call_lasts);
        loop {
            if let Some(v) = self.collect(id) {
                return v;
            }
            // What cannot be read now is not known yet: it goes on until the time is over.
            let waiting = files.letter(id, "call").try_exists();
            if taken.is_none() && matches!(waiting, Ok(false)) {
                taken = Some(Instant::now());
            }
            if looked.elapsed() >= Duration::from_millis(200) {
                looked = Instant::now();
                if files
                    .window_id()
                    .is_ok_and(|w| w.as_deref() != Some(window))
                {
                    // Another window would only refuse it, so while it is still there nothing was done.
                    if files.take_back(id)
                        || matches!(files.letter(id, "call").try_exists(), Ok(true))
                    {
                        return Err(closed());
                    }
                    // It may have answered just before closing.
                    return self.collect(id).unwrap_or_else(|| {
                        files.discard(id, &["taken"]);
                        Err(cut())
                    });
                }
            }
            match taken {
                Some(t) if t.elapsed() >= options.call_lasts => return Err(running(id, options)),
                None if start.elapsed() >= options.window_answers => {
                    if files.take_back(id) {
                        return Err(Fail::new(
                            "window_not_answering",
                            "Nothing was done. The app's window is open, but it is not answering. Try again later, or tell the person.",
                        ));
                    }
                    if start.elapsed() >= limit {
                        return Err(Fail::new(
                            "not_known",
                            format!(
                                "Another program has the file of this call open, so it is not known whether it will be done. Look before repeating it, or ask for its answer later with `{}` and the id {id}.",
                                options.word("result")
                            ),
                        ));
                    }
                }
                _ => {}
            }
            sleep(Duration::from_millis(
                if start.elapsed() < Duration::from_secs(1) {
                    5
                } else {
                    25
                },
            ));
        }
    }

    /// Takes the answer, once. `None`: it is not there, or it cannot be read now.
    fn collect(&self, id: &str) -> Option<Result<Value, Fail>> {
        let b = util::read(&self.files.letter(id, "answer")).ok()??;
        self.files.discard(id, &["answer"]);
        Some(
            serde_json::from_slice(&b)
                .map_err(|_| Fail::new("io_error", "It was done, but the answer cannot be read.")),
        )
    }

    /// What came out of a call that was still running.
    pub(crate) fn result(&self, id: &str) -> Result<Done, Fail> {
        let none = || {
            Fail::new(
                "no_such_call",
                "There is no answer with that id. It can be read once, during ten minutes, while the window stays open.",
            )
        };
        if !util::is_id(id) {
            return Err(none());
        }
        let ready = || Some(self.collect(id)?.and_then(open_answer).map(|(d, _)| d));
        if let Some(r) = ready() {
            return r;
        }
        let Some(b) = util::read(&self.files.letter(id, "taken"))? else {
            // It may have ended between the two looks, or somebody has it open.
            let there = !matches!(self.files.letter(id, "answer").try_exists(), Ok(false));
            return ready().unwrap_or_else(|| {
                Err(if there {
                    running(id, &self.options)
                } else {
                    none()
                })
            });
        };
        let l: Value = serde_json::from_slice(&b).unwrap_or_default();
        match (self.files.window_id(), l["window"].as_str()) {
            (Ok(None), _) => {}
            (Ok(Some(w)), Some(of)) if w != of => {}
            (Ok(Some(_)), Some(_)) => return Err(running(id, &self.options)),
            // The call or the window cannot be read, so nothing is said about what was done.
            _ => {
                return Err(Fail::new(
                    "not_known",
                    format!(
                        "It started, and it is not known now whether it has finished. Do not call it again: ask later with `{}` and the id {id}.",
                        self.options.word("result")
                    ),
                ));
            }
        }
        // It may have answered just before closing.
        ready().unwrap_or_else(|| {
            self.files.discard(id, &["taken"]);
            Err(cut())
        })
    }
}

fn running(id: &str, options: &Options) -> Fail {
    Fail::new(
        "still_running",
        format!(
            "It started and it has not finished. Do not call it again: ask for its answer later with `{}` and the id {id}.",
            options.word("result")
        ),
    )
}
fn cut() -> Fail {
    Fail::new(
        "window_cut",
        "The window was cut while it was doing this. What it kept in memory is gone. If the action did something outside the app, it may have happened: check before repeating it.",
    )
}

/// The answer as the window wrote it, and the mark if it was a look.
fn open_answer(mut v: Value) -> Result<(Done, String), Fail> {
    if v["ok"] == true {
        let done = Done {
            data: v["data"].take(),
            revision: v.get("revision").cloned(),
            warning: v["warning"].as_str().map(str::to_owned),
        };
        return Ok((done, v["mark"].as_str().unwrap_or_default().to_owned()));
    }
    let text = |k: &str| v["error"][k].as_str().map(str::to_owned);
    match (text("code"), text("message")) {
        (Some(code), Some(message)) => Err(Fail::new(code, message)),
        _ => Err(strange()),
    }
}
fn strange() -> Fail {
    Fail::new("io_error", "The answer of the window cannot be understood.")
}
