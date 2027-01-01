//! `wait` and `ai follow`, with which an assistant finds out that something changed without calling again and
//! again. Both look at the status every so often. They wait without the lock of the state, so they stop nobody.

use crate::{
    Answer, Caller, Connection, Fail, Options, Port, RequestInfo, State,
    action::{Action, Builtin, Run},
    desk::Activity,
    options::Follow,
    panel::{LAST_BY_PAGE, PANEL},
    port::{Done, Inner, Pause},
    requests, util,
};
use serde_json::{Map, Value, json};
use std::{
    io,
    thread::sleep,
    time::{Duration, Instant},
};

/// What was answered to one caller, and whether something of theirs still waits for the person.
type Mine = (Value, bool);
/// What was asked and answered that is news for one caller and which window is open, the last change that was
/// saved, and what is about that caller.
type Around = (Value, Option<String>, Mine);

/// What `status` said at one moment.
pub(crate) struct Look {
    pub done: Done,
    /// Different when anything but the quiet data is.
    pub mark: String,
    /// What the person answered to this caller.
    pub answered: Value,
    /// Whether something that this caller asked still waits for the person.
    pub pending: bool,
    quiet: Value,
}

impl Look {
    /// `key` is how the quiet data is called in there.
    pub fn new(done: Done, mark: String, (answered, pending): Mine, key: &str) -> Self {
        let quiet = done.data.get(key).cloned().unwrap_or_default();
        Self {
            done,
            mark,
            answered,
            pending,
            quiet,
        }
    }
}

impl<S: State + 'static> Inner<S> {
    /// An app can have a `status` of its own, and not only for reading: that one is not run to look.
    fn looks_with(&self) -> Option<&Action<S>> {
        self.actions.iter().find(|a| {
            a.base.name == self.options.word(Builtin::Status.name())
                && matches!(a.run, Run::Read(_) | Run::Builtin(_))
                && a.check(Map::new(), &self.options).is_ok()
        })
    }
    /// What a `status` of the app says is in its own words.
    pub(crate) fn quiet_key(&self) -> &str {
        match self.looks_with().map(|a| &a.run) {
            Some(Run::Read(_)) => "quiet",
            _ => self.options.word("quiet"),
        }
    }
    pub(crate) fn look(&self, app: &mut S, who: &Caller) -> Result<Look, Fail> {
        let included = Action::builtin(Builtin::Status, &self.options);
        let a = self.looks_with().unwrap_or(&included);
        self.admit(who, a, Map::new())?;
        if self.away(app) {
            return self.far_look(who);
        }
        // If something moves between the two, it would say that there is a change and give the status
        // from before it. So it looks again; and if it does not stop, the older mark is the one that
        // counts: at worst the same thing is told twice.
        let mut around = self.around(who)?;
        let mut done = self.dispatch(app, who, a, Map::new(), None, None)?;
        for _ in 0..3 {
            let now = self.around(who)?;
            if now == around {
                break;
            }
            around = now;
            done = self.dispatch(app, who, a, Map::new(), None, None)?;
        }
        let (news, last_change, mine) = around;
        let mut still = done.data.clone();
        if let Some(m) = still.as_object_mut() {
            m.remove(self.quiet_key());
            // It counts what this caller asks too. The news have what others do.
            if !matches!(a.run, Run::Read(_)) {
                m.remove(self.options.word("waiting_for_person"));
            }
        }
        let revision = done.revision.clone().or_else(|| {
            // Not offered to the assistant, but it still tells one state from another.
            self.current(app)
                .map(|r| r.json())
                .or_else(|| last_change.map(Value::from))
        });
        let mark = util::mark(self.files.key(), &json!([still, revision, news]));
        Ok(Look::new(done, mark, mine, self.quiet_key()))
    }

    /// What can change without this process doing anything: the answers of the person, and the last
    /// change that was saved. The number waiting is not enough: one can be answered while another
    /// arrives. What this caller asked is no news for it until it has an answer.
    fn around(&self, who: &Caller) -> Result<Around, Fail> {
        let l = requests::valid(&self.files, &self.options)?;
        let own = |r: &RequestInfo| r.is_by(who.shown(), &who.via);
        let news: Vec<Value> = l
            .iter()
            .filter(|r| r.answer != Answer::Pending || !own(r))
            .map(|r| json!([r.id, r.answer]))
            .collect();
        let (waiting, said): (Vec<_>, Vec<_>) = l
            .iter()
            .filter(|r| own(r))
            .partition(|r| r.answer == Answer::Pending);
        let answered = said
            .iter()
            .map(|r| json!({"id": r.id, "action": r.action, "answer": r.answer}))
            .collect();
        let mine = (answered, !waiting.is_empty());
        Ok((
            json!([news, self.files.opened()]),
            self.files.last_change(),
            mine,
        ))
    }

    /// How things are, for a later `wait`.
    pub(crate) fn mark(&self, app: &mut S, who: &Caller) -> Option<String> {
        self.look(app, who).ok().map(|l| l.mark)
    }

    /// Answers as soon as something is not as it was, or when the time is over. Holds no lock.
    pub(crate) fn wait(
        &self,
        app: &mut S,
        who: &Caller,
        args: &Map<String, Value>,
        mut pause: Option<Pause<S>>,
    ) -> Result<Done, Fail> {
        let word = |w| self.options.word(w);
        let seconds = args.get(word("seconds")).and_then(Value::as_u64);
        // The window itself never waits: it would stop.
        let window = S::in_memory() && !self.away(app);
        let waits = who.can_wait && !window;
        let seconds = if waits {
            seconds.unwrap_or(WAIT_DEFAULT)
        } else {
            0
        };
        let mut end = Instant::now() + Duration::from_secs(seconds);
        // With a mark from before, nobody knows what was done since, and the text says so.
        let before = args.get(word("since")).is_none().then(|| self.done());
        let mut now = self.look(app, who)?;
        // The person may have been quicker than the assistant. That yes has not been used, so it is told now;
        // but not if another request waits: it can be an old one, for something that has changed since.
        // From the look: with data in memory, only the window has the requests.
        let accepted = |l: &Value| {
            let mut l = l.as_array().into_iter().flatten();
            l.any(|r| r["answer"] == json!(Answer::Accepted))
        };
        let ready = args.get(word("since")).is_none() && accepted(&now.answered) && !now.pending;
        let since = match args.get(word("since")).and_then(Value::as_str) {
            Some(s) => s.to_owned(),
            None if ready => now.mark.clone(),
            None => who.refused.clone().unwrap_or_else(|| now.mark.clone()),
        };
        let see = format!("See `{}`.", word("changes"));
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if now.mark != since || ready || left.is_zero() {
                let mut data = json!({word("changed"): now.mark != since, word("mark"): now.mark, word("answered"): self.options.said(now.answered), word("status"): now.done.data});
                let mut said = Vec::new();
                if now.pending {
                    said.push("The person has not answered yet. They do it in the app's own window or console, not in this chat: tell them.");
                }
                if now.mark != since {
                    let l = self.done();
                    let by_page = l.last().is_some_and(|h| !h.person && h.via == PANEL);
                    if by_page && before.as_ref() != Some(&l) {
                        said.push(LAST_BY_PAGE);
                        if self.options.undo > 0 {
                            said.push(&see);
                        }
                    }
                }
                // It asked for some seconds and gets nothing at once: that looks like a failure.
                if !waits && now.mark == since && !ready {
                    said.push(NO_WAIT);
                }
                if !said.is_empty() {
                    data[word("message")] = said.join(" ").into();
                }
                return Ok(Done { data, ..now.done });
            }
            let time = self.options.follow.check.min(left);
            let there = match &mut pause {
                Some(p) => p(app, time),
                None => {
                    sleep(time);
                    true
                }
            };
            if !there {
                end = Instant::now();
            }
            now = self.look(app, who)?;
        }
    }
}

const NO_WAIT: &str = "This answered at once and did not wait. That is not a failure: it cannot wait here. Do not call it again and again. If you need something from the person, tell them, and look again once they say here that it is done.";
pub(crate) const WAIT_DEFAULT: u64 = 20;
/// Many clients give up on a tool after a minute.
pub(crate) const WAIT_MAX: u32 = 50;

impl<S: State + 'static> Port<S> {
    /// Writes one JSON value for each thing that happens, until the time is over or nobody reads.
    /// Returns whether it could start.
    pub(crate) fn follow(
        &self,
        app: &mut S,
        who: &Caller,
        args: &Map<String, Value>,
        mut out: impl FnMut(&Value) -> io::Result<()>,
    ) -> io::Result<bool> {
        let i = &*self.inner;
        // Is it asked for well, and may this assistant do it?
        let times: &Follow = &i.options.follow;
        let included = Action::builtin(Builtin::Status, &i.options);
        let status = i.looks_with().unwrap_or(&included);
        let first = seconds(args, times.longest, &i.options)
            .and_then(|t| i.admit(who, status, Map::new()).map(|_| t));
        let entry = Activity {
            at: util::now(),
            by: who.shown().into(),
            via: who.via.clone(),
            action: i.options.word("follow").into(),
            error: first.as_ref().err().map(|e| e.code.to_string()),
            times: 1,
        };
        // Only for show, like being on the list of who is connected.
        let _ = i.files.log_activity(entry, i.options.activity);
        let time = match first {
            Ok(x) => x,
            Err(e) => {
                out(&event("error", &Err(e), &i.options))?;
                return Ok(false);
            }
        };
        let _presence = i.files.connect(Connection {
            name: who.name.clone(),
            read_only: who.read_only || i.options.read_only,
            since: util::now(),
        });
        // The first line says how things are now.
        let start = Instant::now();
        // What was told last: the mark, and the quiet data.
        let mut seen = match i.look(app, who) {
            Ok(l) => {
                out(&event("start", &Ok(l.done), &i.options))?;
                (l.mark, l.quiet)
            }
            Err(e) => {
                let mark = format!("error {}", e.code);
                out(&event("error", &Err(e), &i.options))?;
                (mark, Value::Null)
            }
        };
        // After that, a line for each change, and one from time to time to say that it goes on.
        let (mut sent, mut sent_data) = (Instant::now(), Instant::now());
        loop {
            let left = time.saturating_sub(start.elapsed());
            if left.is_zero() {
                out(&i.options.outside(
                    json!({"ok": true, "event": "end", "at": util::now(), "because": "time"}),
                ))?;
                return Ok(true);
            }
            sleep(times.check.min(left));
            // Asked after looking, which can take a while.
            let quiet_too = || sent_data.elapsed() >= times.data;
            let (what, r) = news(i.look(app, who), &mut seen, quiet_too);
            if !what.is_empty() {
                out(&event(what, &r, &i.options))?;
                (sent, sent_data) = (Instant::now(), Instant::now());
            } else if sent.elapsed() >= times.alive {
                out(&i
                    .options
                    .outside(json!({"ok": true, "event": "alive", "at": util::now()})))?;
                sent = Instant::now();
            }
        }
    }
}

/// Which event this look is, or nothing if it has no news. `seen` is what was told last: the mark, and the
/// quiet data.
fn news(
    look: Result<Look, Fail>,
    seen: &mut (String, Value),
    quiet_too: impl FnOnce() -> bool,
) -> (&'static str, Result<Done, Fail>) {
    match look {
        Ok(l) => {
            let what = if l.mark != seen.0 {
                "change"
            } else if l.quiet != seen.1 && quiet_too() {
                "data"
            } else {
                ""
            };
            if !what.is_empty() {
                *seen = (l.mark, l.quiet);
            }
            (what, Ok(l.done))
        }
        // Said once. When it can be read again, that is a change.
        Err(e) => {
            let mark = format!("error {}", e.code);
            let what = if seen.0 == mark { "" } else { "error" };
            seen.0 = mark;
            (what, Err(e))
        }
    }
}

fn event(what: &str, r: &Result<Done, Fail>, options: &Options) -> Value {
    let mut v = Done::json(r);
    v["event"] = what.into();
    v["at"] = util::now().into();
    options.outside(v)
}

fn seconds(
    args: &Map<String, Value>,
    longest: Duration,
    options: &Options,
) -> Result<Duration, Fail> {
    let (max, name) = (longest.as_secs().max(1), options.word("seconds"));
    let bad = || {
        Fail::new(
            "invalid_argument",
            format!(
                "`{}` takes only `{name}`, from 1 to {max}.",
                options.word("follow")
            ),
        )
    };
    if args.keys().any(|k| k != name) {
        return Err(bad());
    }
    match args.get(name) {
        None => Ok(longest),
        Some(v) => v
            .as_u64()
            .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
            .filter(|n| (1..=max).contains(n))
            .map(Duration::from_secs)
            .ok_or_else(bad),
    }
}
