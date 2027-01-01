//! The centre of the library: how a port is declared, and what happens to a call from the moment it arrives
//! until it is saved. `docs/code.md` follows that path step by step.

mod builder;
mod change;
mod included;
mod undo;

pub use builder::Builder;
pub(crate) use change::{Job, Outcome};

use crate::{
    Access, Action, Call, Desk, Fail, Options, RevisionCheck, Session, State,
    action::{Builtin, NEEDS_PERSON, Run},
    chat::Asking,
    desk::Activity,
    diff::{self, Field},
    files::{Files, Undo},
    follow::WAIT_MAX,
    requests, util,
};
use serde_json::{Map, Value, json};
use std::{
    cell::RefCell,
    path::PathBuf,
    sync::{Arc, Mutex},
};

/// Who is calling. The name is only what they say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    pub(crate) name: Option<String>,
    pub(crate) via: String,
    pub(crate) read_only: bool,
    pub(crate) can_wait: bool,
    /// How things were when a change of its was refused. Only a conversation knows it.
    pub(crate) refused: Option<String>,
}
impl Caller {
    /// `via` says how they got here, such as `cli` or `mcp`.
    pub fn new(name: Option<&str>, via: &str) -> Self {
        Self {
            name: name.map(|n| util::clip(n, 40)).filter(|n| !n.is_empty()),
            // As it arrives at the window, if the data is there: a rule has to see the same in both.
            via: util::clip(via, 40),
            read_only: false,
            can_wait: false,
            refused: None,
        }
    }
    /// Whether `wait` can stop this thread until something happens. The command line and
    /// [`Port::mcp`] say yes. Without it, `wait` answers at once: a window must not stop. Default: no.
    pub fn can_wait(mut self, yes: bool) -> Self {
        self.can_wait = yes;
        self
    }
    /// Refuses every change.
    pub fn read_only(mut self, yes: bool) -> Self {
        self.read_only = yes;
        self
    }
    /// The name it gives, if it gives one. Not checked.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
    /// How it got here: `cli`, `mcp`, or what [`new`](Self::new) was told.
    pub fn via(&self) -> &str {
        &self.via
    }
    /// Whether it can only read.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }
    pub(crate) fn shown(&self) -> &str {
        self.name.as_deref().unwrap_or("(no name)")
    }
}

/// An action that worked.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Done {
    /// What your code returned.
    pub data: Value,
    /// The state it read or left, to send back with the next change.
    pub revision: Option<Value>,
    /// The action worked, but something around it did not. For now, only `history_not_written`.
    pub warning: Option<String>,
}
impl Done {
    /// The answer an assistant gets.
    pub(crate) fn json(r: &Result<Self, Fail>) -> Value {
        match r {
            Ok(d) => {
                let mut v = json!({"ok": true, "data": d.data});
                if let Some(r) = &d.revision {
                    v["revision"] = r.clone();
                }
                if let Some(w) = &d.warning {
                    v["warning"] = w.as_str().into();
                }
                v
            }
            Err(e) => json!({"ok": false, "error": {"code": e.code, "message": e.message}}),
        }
    }
}

/// Your app, as assistants see it. Cloning it is cheap and gives the same port.
pub struct Port<S> {
    pub(crate) inner: Arc<Inner<S>>,
}
impl<S> Clone for Port<S> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}
pub(crate) struct Inner<S> {
    pub name: String,
    pub version: String,
    pub guide: String,
    pub actions: Vec<Action<S>>,
    pub options: Options,
    pub files: Files,
    /// If the data is in memory and the window is in this process: which state it is.
    pub here: Mutex<Option<u64>>,
}

impl<S: State + 'static> Port<S> {
    /// Starts declaring. `folder` is where the port keeps its own files: requests, undo, history and
    /// activity. Every process of the app has to use the same one, and nothing else should.
    #[allow(clippy::new_ret_no_self)]
    pub fn new(
        name: impl Into<String>,
        version: impl Into<String>,
        folder: impl Into<PathBuf>,
    ) -> Builder<S> {
        Builder {
            name: name.into(),
            version: version.into(),
            folder: folder.into(),
            guide: String::new(),
            actions: Vec::new(),
            options: Options::default(),
            store: None,
        }
    }
    /// The person's side. Only one can be open at a time; nothing can be asked while there is none,
    /// except in the chat with [`Options::yes_in_chat`].
    /// If your data is in memory, see [`Desk::serve`].
    pub fn desk(&self) -> Result<Desk<S>, Fail> {
        Desk::open(self.clone())
    }
    /// An MCP conversation, one message at a time. [`Port::mcp`] uses it over standard input and
    /// output; with it you can carry the messages in any other way.
    pub fn session(&self, read_only: bool) -> Session<S> {
        Session::new(self.clone(), read_only)
    }
    /// Runs one action for an assistant. The command line and MCP both end up here.
    pub fn call(
        &self,
        app: &mut S,
        who: &Caller,
        action: &str,
        args: Map<String, Value>,
    ) -> Result<Done, Fail> {
        self.call_from(app, who, action, args, None)
    }
    /// What came out of [`call`](Port::call), as the command line and MCP write it, to carry it to an
    /// assistant in a way of your own. It runs nothing.
    pub fn answer(&self, result: &Result<Done, Fail>) -> Value {
        self.inner.options.answer(result)
    }
    /// The same, for a call that can ask in the chat.
    pub(crate) fn call_from(
        &self,
        app: &mut S,
        who: &Caller,
        action: &str,
        args: Map<String, Value>,
        chat: Option<&Asking>,
    ) -> Result<Done, Fail> {
        let i = &*self.inner;
        let found = i.actions.iter().find(|a| a.base.name == action);
        let mut told = false;
        let r = match found {
            Some(a) if i.away(app) => {
                let (r, arrived) = i.relay(app, who, a, args);
                told = arrived;
                r
            }
            Some(a) => i.dispatch(app, who, a, args, chat),
            None => Err(Fail::new(
                "unknown_action",
                format!(
                    "There is no `{}`. `{}` lists them.",
                    util::clip(action, 64),
                    i.options.word("help")
                ),
            )),
        };
        let r = r.map_err(|e| i.to_wait(app, who, e));
        if told {
            return r;
        }
        let entry = Activity {
            at: util::now(),
            by: who.shown().into(),
            via: who.via.clone(),
            action: found.map_or("(unknown)", |a| &a.base.name).into(),
            error: r.as_ref().err().map(|e| e.code.to_string()),
            times: 1,
        };
        // Only for show: the action already happened or not.
        let _ = i.files.log_activity(entry, i.options.activity);
        r
    }
}

impl<S: State + 'static> Inner<S> {
    /// Told only to call again later, an assistant ends its turn, and nobody sees the yes. So where `wait`
    /// can wait, it is told to. Not for ever: each time costs it something.
    fn to_wait(&self, app: &mut S, who: &Caller, e: Fail) -> Fail {
        let wait = |a: &Action<S>| matches!(a.run, Run::Builtin(Builtin::Wait));
        let window = S::in_memory() && !self.away(app);
        // An action of the app can say the same code in its own words.
        if e.message != NEEDS_PERSON || !who.can_wait || window || !self.actions.iter().any(wait) {
            return e;
        }
        let word = |w| self.options.word(w);
        // With an older mark, it would come back at once to tell what the assistant itself did since then. If
        // there is an answer already, `wait` without a mark tells it.
        let since = match self.look(app, who) {
            Ok(l) if l.pending => format!(" and `{}` \"{}\"", word("since"), l.mark),
            _ => String::new(),
        };
        Fail::new(
            e.code,
            format!(
                "Nothing was done. The person has to answer in the app's own window or console: a yes in this chat does not count. Tell them to go there, and then call `{}` with `{}` {WAIT_MAX}{since}, twice at most. Only if `{}` has their yes, call this again with the same arguments. After a no, do not. If there is no answer, stop and ask them to tell you once they have answered.",
                word("wait"),
                word("seconds"),
                word("answered")
            ),
        )
    }
    /// Whether the limits of the app for this name let it use this.
    fn allowed(&self, who: &Caller, a: &Action<S>) -> bool {
        let name = a.base.name.as_str();
        let read_only = who.read_only || self.options.read_only;
        match (self.options.access)(&who.clone().read_only(read_only)) {
            Access::All => true,
            Access::ReadOnly => !a.changes(),
            Access::Only(l) => {
                // An included action with another name answers to both, but never to one that is or
                // was the name of something else: another word must not let more things through.
                let own = |x: &str| {
                    let mut l = self.actions.iter();
                    l.any(|a| a.base.name == x && !matches!(a.run, Run::Builtin(_)))
                };
                let listed = |x: &str| match a.run {
                    Run::Builtin(b) if x == b.name() => !own(x),
                    Run::Builtin(_) => {
                        x == name && x != "follow" && Builtin::ALL.iter().all(|b| b.name() != x)
                    }
                    _ => x == name,
                };
                l.iter().any(|x| listed(x))
                    || matches!(
                        a.run,
                        Run::Builtin(
                            Builtin::Help | Builtin::Status | Builtin::Wait | Builtin::Result
                        )
                    )
            }
            Access::Nothing => false,
        }
    }
    /// What is refused without looking at the state. Gives back the arguments that count.
    pub fn admit(
        &self,
        who: &Caller,
        a: &Action<S>,
        args: Map<String, Value>,
    ) -> Result<Map<String, Value>, Fail> {
        if matches!(a.run, Run::PersonOnly) {
            return Err(Fail::new("person_only", PERSON_ONLY));
        }
        if !self.allowed(who, a) {
            return Err(Fail::new(
                "not_allowed",
                "This app does not let you do this.",
            ));
        }
        if a.changes() {
            self.writable(who)?;
        }
        a.check(args, &self.options)
    }

    pub fn dispatch(
        &self,
        app: &mut S,
        who: &Caller,
        a: &Action<S>,
        args: Map<String, Value>,
        chat: Option<&Asking>,
    ) -> Result<Done, Fail> {
        let name = a.base.name.as_str();
        let mut args = self.admit(who, a, args)?;
        let word = |w| self.options.word(w);
        let read = |v| Done {
            data: v,
            revision: None,
            warning: None,
        };

        // These do not need the state, so they work even if it cannot be read.
        match a.run {
            Run::Builtin(Builtin::Help) => return Ok(read(self.options.said(self.help()))),
            Run::Builtin(Builtin::Requests) => {
                let l = requests::valid(&self.files, &self.options)?;
                let l: Vec<Value> = l.iter().map(|r| json!({"id": r.id, "action": r.action, "answer": r.answer, "asked_at": r.asked_at})).collect();
                let v = json!({"window_open": self.files.window_open()?, "requests": l});
                return Ok(read(self.options.said(v)));
            }
            Run::Builtin(Builtin::Changes) => {
                let l = self.files.undo()?;
                let l = l.iter().filter(|u| !u.person).map(|u| json!({"id": u.id, "at": u.at, "by": u.by, "action": u.action, "fields": names(&u.fields)}));
                return Ok(read(
                    self.options.said(json!({"changes": l.collect::<Vec<_>>()})),
                ));
            }
            Run::Builtin(Builtin::Wait) => return self.wait(app, who, &args),
            Run::Builtin(Builtin::Result) => {
                return self.result(
                    args.get(word("id"))
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                );
            }
            _ => {}
        }

        // `revision` and `reason` are for the port. What is left is for the action.
        app.refresh()?;
        let revision = match self.options.revision {
            RevisionCheck::Off => None,
            _ => args.remove(word("revision")),
        };
        let job_reason = if a.changes() {
            args.remove(word("reason"))
        } else {
            None
        };
        let job_reason = job_reason
            .as_ref()
            .and_then(Value::as_str)
            .map(|r| util::clip(r, self.options.max_reason))
            .unwrap_or_default();
        let shown = a.shown(&args);
        let job = Job {
            action: name,
            by: who.shown(),
            via: &who.via,
            person: false,
            outside: a.base.outside,
            args: &args,
            shown: &shown,
            reason: &job_reason,
            revision: revision.as_ref(),
            undoing: None,
            chat,
        };
        let done = |o: Outcome<Value>| Done {
            data: o.value,
            revision: o.revision,
            warning: o.warning,
        };
        // Each kind of action goes its own way. All that change something end in `change`.
        match &a.run {
            Run::Read(f) => {
                let call = Call {
                    args: &args,
                    by: who.shown(),
                    person: false,
                    gate: None,
                };
                Ok(Done {
                    revision: self.revision(app),
                    ..read(f(app, &call)?)
                })
            }
            Run::Change(f) => self.change(app, &job, None, &mut |s, c| f(s, c)).map(done),
            Run::Ask(q, f) => self
                .change(app, &job, Some(&**q), &mut |s, c| f(s, c))
                .map(done),
            Run::Builtin(Builtin::Undo) => {
                let (id, wanted) = (
                    RefCell::default(),
                    args.get(word("id")).and_then(Value::as_str),
                );
                let o = self.undo(
                    app,
                    Job {
                        undoing: Some(&id),
                        ..job
                    },
                    wanted,
                )?;
                let data = json!({"undone": id.borrow().as_ref().map(|u: &Undo| &u.id), "not_undone": o.value});
                Ok(done(Outcome {
                    value: self.options.said(data),
                    revision: o.revision,
                    warning: o.warning,
                }))
            }
            Run::Builtin(_) => {
                let mut v = app
                    .status()
                    .json(self.may_change(who).and_then(|()| app.can_change()));
                v["app"] = json!({"name": self.name, "version": self.version});
                v["window_open"] = self.files.window_open()?.into();
                v["waiting_for_person"] =
                    Files::waiting(&requests::valid(&self.files, &self.options)?).into();
                Ok(Done {
                    revision: self.revision(app),
                    ..read(self.options.said(v))
                })
            }
            Run::PersonOnly => Err(Fail::new("person_only", PERSON_ONLY)),
        }
    }

    fn writable(&self, who: &Caller) -> Result<(), Fail> {
        if self.options.read_only || who.read_only {
            return Err(Fail::new(
                "read_only_connection",
                "This connection can only read.",
            ));
        }
        Ok(())
    }

    pub fn revision(&self, app: &S) -> Option<Value> {
        if self.options.revision == RevisionCheck::Off {
            return None;
        }
        self.current(app).map(|r| r.json())
    }
    pub fn current(&self, app: &S) -> Option<crate::Revision> {
        app.revision().or_else(|| {
            let mut v = app.snapshot()?;
            for f in app.unwatched_fields() {
                diff::without(&mut v, &f);
            }
            Some(crate::Revision::Text(util::mark(self.files.key(), &v)))
        })
    }
}

const PERSON_ONLY: &str = "Only the person can do this, in the app. Tell them what to do there and go on with the rest; if you need it done first, wait until the app changes or until they tell you.";

pub(crate) fn names(fields: &[Field]) -> Vec<String> {
    fields.iter().map(|f| f.path.join(".")).collect()
}
