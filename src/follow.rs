use crate::{
    Caller, Connection, Fail, Port, State,
    action::Builtin,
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
    done: Done,
    /// Different when anything but the quiet data is.
    mark: String,
    quiet: Value,
}

impl<S: State + 'static> Inner<S> {
    fn look(&self, app: &mut S, who: &Caller) -> Result<Look, Fail> {
        let status = Builtin::Status.name();
        let a = self
            .actions
            .iter()
            .find(|a| a.base.name == status)
            .ok_or_else(|| Fail::new("unknown_action", "There is no `status`."))?;
        let done = self.dispatch(app, who, a, Map::new())?;
        let mut still = done.data.clone();
        let quiet = still
            .as_object_mut()
            .and_then(|m| m.remove("quiet"))
            .unwrap_or_default();
        let revision = done.revision.clone().or_else(|| {
            // Not offered to the assistant, but it still tells one state from another.
            self.current(app).map(|r| r.json())
        });
        // One answered while another arrives: the number waiting would be the same.
        let answers: Vec<Value> = requests::valid(&self.files, &self.options)?
            .iter()
            .map(|r| json!([r.id, r.answer]))
            .collect();
        let mark = util::mark(self.files.key(), &json!([still, revision, answers]));
        Ok(Look { done, mark, quiet })
    }

    /// Answers as soon as something is not as it was, or when the time is over. Holds no lock.
    pub(crate) fn wait(
        &self,
        app: &mut S,
        who: &Caller,
        args: &Map<String, Value>,
    ) -> Result<Done, Fail> {
        let seconds = args.get("seconds").and_then(Value::as_u64);
        let end = Instant::now() + Duration::from_secs(seconds.unwrap_or(WAIT_DEFAULT));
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
        let who = &who.clone().read_only(true);
        let first = seconds(args, times.longest).and_then(|t| Ok((t, i.look(app, who)?)));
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
        let (time, mut seen) = match first {
            Ok(x) => x,
            Err(e) => {
                out(&event("error", &Err(e)))?;
                return Ok(false);
            }
        };
        let _presence = i.files.connect(Connection {
            name: who.name.clone(),
            read_only: true,
            since: util::now(),
        });
        let start = Instant::now();
        out(&event("start", &Ok(seen.done.clone())))?;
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
                    let what = if l.mark != seen.mark {
                        "change"
                    } else if l.quiet != seen.quiet && sent_data.elapsed() >= times.data {
                        "data"
                    } else {
                        ""
                    };
                    let done = l.done.clone();
                    if !what.is_empty() {
                        seen = l;
                    }
                    (what, Ok(done))
                }
                // Said once. When it can be read again, that is a change.
                Err(e) => {
                    let mark = format!("error {}", e.code);
                    let what = if seen.mark == mark { "" } else { "error" };
                    seen.mark = mark;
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
