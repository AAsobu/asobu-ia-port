use crate::{
    Caller, Connection, Fail, Port, State,
    action::{Action, Builtin, Run},
    desk::Activity,
    options::Follow,
    port::{Done, Inner},
    requests, util,
};
use serde_json::{Map, Value, json};
use std::{
    io,
    thread::sleep,
    time::{Duration, Instant},
};

/// What `status` said at one moment.
pub(crate) struct Look {
    pub done: Done,
    /// Different when anything but the quiet data is.
    pub mark: String,
    quiet: Value,
}

impl Look {
    pub fn new(done: Done, mark: String) -> Self {
        let quiet = done.data.get("quiet").cloned().unwrap_or_default();
        Self { done, mark, quiet }
    }
}

impl<S: State + 'static> Inner<S> {
    /// An app can have a `status` of its own, and not only for reading: that one is not run to look.
    fn looks_with(&self) -> Option<&Action<S>> {
        self.actions.iter().find(|a| {
            a.base.name == Builtin::Status.name()
                && matches!(a.run, Run::Read(_) | Run::Builtin(_))
                && a.check(Map::new(), &self.options).is_ok()
        })
    }
    pub(crate) fn look(&self, app: &mut S, who: &Caller) -> Result<Look, Fail> {
        let included = Action::builtin(Builtin::Status);
        let a = self.looks_with().unwrap_or(&included);
        self.admit(who, a, Map::new())?;
        if self.away(app) {
            return self.far_look(who);
        }
        // If something moves between the two, it would say that there is a change and give the status
        // from before it. So it looks again; and if it does not stop, the older mark is the one that
        // counts: at worst the same thing is told twice.
        let mut around = self.around()?;
        let mut done = self.dispatch(app, who, a, Map::new())?;
        for _ in 0..3 {
            let now = self.around()?;
            if now == around {
                break;
            }
            around = now;
            done = self.dispatch(app, who, a, Map::new())?;
        }
        let (answers, last_change) = around;
        let mut still = done.data.clone();
        if let Some(m) = still.as_object_mut() {
            m.remove("quiet");
        }
        let revision = done.revision.clone().or_else(|| {
            // Not offered to the assistant, but it still tells one state from another.
            self.current(app)
                .map(|r| r.json())
                .or_else(|| last_change.map(Value::from))
        });
        let mark = util::mark(self.files.key(), &json!([still, revision, answers]));
        Ok(Look::new(done, mark))
    }

    /// What can change without this process doing anything: the answers of the person, and the last
    /// change that was saved. The number waiting is not enough: one can be answered while another
    /// arrives.
    fn around(&self) -> Result<(Vec<Value>, Option<String>), Fail> {
        let answers = requests::valid(&self.files, &self.options)?
            .iter()
            .map(|r| json!([r.id, r.answer]))
            .collect();
        Ok((answers, self.files.last_change()))
    }

    /// Answers as soon as something is not as it was, or when the time is over. Holds no lock.
    pub(crate) fn wait(
        &self,
        app: &mut S,
        who: &Caller,
        args: &Map<String, Value>,
    ) -> Result<Done, Fail> {
        let seconds = args.get("seconds").and_then(Value::as_u64);
        // The window itself never waits: it would stop.
        let window = S::in_memory() && !self.away(app);
        let seconds = if who.can_wait && !window {
            seconds.unwrap_or(WAIT_DEFAULT)
        } else {
            0
        };
        let end = Instant::now() + Duration::from_secs(seconds);
        let mut now = self.look(app, who)?;
        let since = match args.get("since").and_then(Value::as_str) {
            Some(s) => s.to_owned(),
            None => now.mark.clone(),
        };
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if now.mark != since || left.is_zero() {
                return Ok(Done {
                    data: json!({"changed": now.mark != since, "mark": now.mark, "status": now.done.data}),
                    ..now.done
                });
            }
            sleep(self.options.follow.check.min(left));
            now = self.look(app, who)?;
        }
    }
}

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
        let times: &Follow = &i.options.follow;
        let included = Action::builtin(Builtin::Status);
        let status = i.looks_with().unwrap_or(&included);
        let first =
            seconds(args, times.longest).and_then(|t| i.admit(who, status, Map::new()).map(|_| t));
        let entry = Activity {
            at: util::now(),
            by: who.shown().into(),
            via: who.via.clone(),
            action: "follow".into(),
            error: first.as_ref().err().map(|e| e.code.to_string()),
            times: 1,
        };
        // Only for show, like being on the list of who is connected.
        let _ = i.files.log_activity(entry, i.options.activity);
        let time = match first {
            Ok(x) => x,
            Err(e) => {
                out(&event("error", &Err(e)))?;
                return Ok(false);
            }
        };
        let _presence = i.files.connect(Connection {
            name: who.name.clone(),
            read_only: who.read_only || i.options.read_only,
            since: util::now(),
        });
        let start = Instant::now();
        // What was told last: the mark, and the quiet data.
        let mut seen = match i.look(app, who) {
            Ok(l) => {
                out(&event("start", &Ok(l.done)))?;
                (l.mark, l.quiet)
            }
            Err(e) => {
                let mark = format!("error {}", e.code);
                out(&event("error", &Err(e)))?;
                (mark, Value::Null)
            }
        };
        let (mut sent, mut sent_data) = (Instant::now(), Instant::now());
        loop {
            let left = time.saturating_sub(start.elapsed());
            if left.is_zero() {
                out(&json!({"ok": true, "event": "end", "at": util::now(), "because": "time"}))?;
                return Ok(true);
            }
            sleep(times.check.min(left));
            let (what, r) = match i.look(app, who) {
                Ok(l) => {
                    let what = if l.mark != seen.0 {
                        "change"
                    } else if l.quiet != seen.1 && sent_data.elapsed() >= times.data {
                        "data"
                    } else {
                        ""
                    };
                    if !what.is_empty() {
                        seen = (l.mark, l.quiet);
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
            };
            if !what.is_empty() {
                out(&event(what, &r))?;
                (sent, sent_data) = (Instant::now(), Instant::now());
            } else if sent.elapsed() >= times.alive {
                out(&json!({"ok": true, "event": "alive", "at": util::now()}))?;
                sent = Instant::now();
            }
        }
    }
}

fn event(what: &str, r: &Result<Done, Fail>) -> Value {
    let mut v = Done::json(r);
    v["event"] = what.into();
    v["at"] = util::now().into();
    v
}

fn seconds(args: &Map<String, Value>, longest: Duration) -> Result<Duration, Fail> {
    let max = longest.as_secs().max(1);
    let bad = || {
        Fail::new(
            "invalid_argument",
            format!("`follow` takes only `seconds`, from 1 to {max}."),
        )
    };
    if args.keys().any(|k| k != "seconds") {
        return Err(bad());
    }
    match args.get("seconds") {
        None => Ok(longest),
        Some(v) => v
            .as_u64()
            .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
            .filter(|n| (1..=max).contains(n))
            .map(Duration::from_secs)
            .ok_or_else(bad),
    }
}
