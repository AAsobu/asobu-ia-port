use crate::{
    Fail, Port, RequestInfo, State,
    files::Lock,
    mailbox::{NOT_KNOWN, Serving},
    port::Job,
    port::names,
    requests,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{cell::RefCell, sync::Mutex, time::SystemTime};

/// Something an assistant tried. Never holds arguments nor values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Activity {
    /// The last time, in seconds since 1970 (UTC).
    pub at: u64,
    /// The name it gave. Not checked.
    pub by: String,
    /// `cli`, `mcp` or your own.
    pub via: String,
    /// What it called.
    pub action: String,
    /// The code of the failure, if it failed.
    pub error: Option<String>,
    /// How many times in a row.
    pub times: u32,
}
/// An assistant that is connected now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Connection {
    /// The last name it gave. Not checked.
    pub name: Option<String>,
    /// Whether it can only read.
    pub read_only: bool,
    /// In seconds since 1970 (UTC).
    pub since: u64,
}
/// One change that was made or failed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct HistoryEntry {
    /// In seconds since 1970 (UTC).
    pub at: u64,
    /// The name it gave, or `person`. Trust `person`, the field, and not this.
    pub by: String,
    /// `window`, `cli`, `mcp` or your own.
    pub via: String,
    /// Whether it was the person, in the window.
    pub person: bool,
    /// What it was.
    pub action: String,
    /// The fields that changed.
    pub fields: Vec<String>,
    /// The code of the failure, if it failed.
    pub error: Option<String>,
    /// Only with [`History::Values`](crate::History::Values).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Map<String, Value>>,
    /// Only with [`History::Values`](crate::History::Values).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<Value>,
}
/// A change that can be undone.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct UndoInfo {
    /// For [`Desk::undo`].
    pub id: String,
    /// In seconds since 1970 (UTC).
    pub at: u64,
    /// Who made it, by the name they gave.
    pub by: String,
    /// Whether it was the person.
    pub person: bool,
    /// What it was.
    pub action: String,
    /// The fields it changed.
    pub fields: Vec<String>,
}

/// Remembers what [`Desk::changed_since`] last saw. Start with `Mark::default()`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Mark(Vec<Option<(SystemTime, u64)>>);

/// The person's side: keep it while your window is open. Dropping it, or the program being cut,
/// ends every request and permission.
///
/// Nothing here can be reached by an assistant through the port. Do not offer it as an action.
pub struct Desk<S> {
    pub(crate) port: Port<S>,
    /// If the data is in memory.
    pub(crate) serving: Option<Mutex<Serving>>,
    _open: Lock,
}
impl<S> Drop for Desk<S> {
    fn drop(&mut self) {
        let i = &self.port.inner;
        if let Some(s) = &mut self.serving {
            *i.here.lock().unwrap_or_else(|e| e.into_inner()) = None;
            s.get_mut()
                .unwrap_or_else(|e| e.into_inner())
                .stop(&i.files);
            i.files.forget_lists();
        }
    }
}
impl<S: State + 'static> Desk<S> {
    pub(crate) fn open(port: Port<S>) -> Result<Self, Fail> {
        let files = &port.inner.files;
        let (lock, open) = if S::in_memory() {
            // The window that is open must not find this lock taken while this one waits.
            let open = files.window()?;
            (files.lock()?, open)
        } else {
            // Permissions are looked at with this lock held, so nobody sees the old ones as valid.
            let lock = files.lock()?;
            (lock, files.window()?)
        };
        files.forget_lists();
        files.end_requests()?;
        let serving = if S::in_memory() {
            Some(Mutex::new(Serving::start(files)?))
        } else {
            None
        };
        if S::in_memory() {
            *port.inner.here.lock().unwrap_or_else(|e| e.into_inner()) = Some(NOT_KNOWN);
        }
        drop(lock);
        Ok(Self {
            port,
            serving,
            _open: open,
        })
    }

    /// Makes and saves a change by the person. Always save through here: it takes the same lock and
    /// reads again first, so that neither side overwrites the other. Changes that `app` had and were
    /// not saved are lost, so make them inside.
    ///
    /// `what` is a short name for the history. [`State::can_change`] is not asked: it is about
    /// assistants, and your window already knows what it offers.
    pub fn change<R>(
        &self,
        app: &mut S,
        what: &str,
        f: impl FnOnce(&mut S) -> Result<R, Fail>,
    ) -> Result<R, Fail> {
        self.port.inner.adopt(app)?;
        let (none, mut f) = (Map::new(), Some(f));
        let mut body = |s: &mut S, _: &crate::Call<'_>| match f.take() {
            Some(f) => f(s),
            None => Err(Fail::new("invalid_setup", "A change runs once.")),
        };
        Ok(self
            .port
            .inner
            .change(app, &person(what, &none), None, &mut body)?
            .value)
    }

    /// What the assistants have asked, oldest first, with what was answered.
    /// Show [`RequestInfo::text`] in full.
    pub fn requests(&self) -> Result<Vec<RequestInfo>, Fail> {
        let i = &self.port.inner;
        let list = requests::valid(&i.files, &i.options)?;
        if i.files.requests()?.len() == list.len() {
            return Ok(list);
        }
        let _lock = i.files.lock()?;
        requests::tidy(&i.files, &i.options)
    }
    /// The person says yes, once, to exactly what this request shows.
    pub fn accept(&self, id: &str) -> Result<(), Fail> {
        self.answer(id, true)
    }
    /// The person says no, until this window closes. It also takes back a yes that was not used.
    pub fn reject(&self, id: &str) -> Result<(), Fail> {
        self.answer(id, false)
    }
    fn answer(&self, id: &str, yes: bool) -> Result<(), Fail> {
        let i = &self.port.inner;
        let _lock = i.files.lock()?;
        requests::answer(&i.files, &i.options, id, yes)
    }

    /// What can be undone, oldest first.
    pub fn undo_list(&self) -> Result<Vec<UndoInfo>, Fail> {
        let l = self.port.inner.files.undo()?;
        Ok(l.into_iter()
            .map(|u| UndoInfo {
                fields: names(&u.fields),
                id: u.id,
                at: u.at,
                by: u.by,
                person: u.person,
                action: u.action,
            })
            .collect())
    }
    /// Undoes the last change, or the one with this id, whoever made it. If one of its fields changed
    /// later nothing is touched. Returns the fields that stay as they are because they are secret.
    pub fn undo(&self, app: &mut S, id: Option<&str>) -> Result<Vec<String>, Fail> {
        self.port.inner.adopt(app)?;
        let (none, chosen) = (Map::new(), RefCell::default());
        let word = self.port.inner.options.word("undo");
        let job = Job {
            undoing: Some(&chosen),
            ..person(word, &none)
        };
        Ok(self.port.inner.undo(app, job, id)?.value)
    }

    /// Who is connected now.
    pub fn connections(&self) -> Result<Vec<Connection>, Fail> {
        self.port.inner.files.connections()
    }
    /// The last things that assistants tried, oldest first.
    pub fn activity(&self) -> Result<Vec<Activity>, Fail> {
        self.port.inner.files.activity()
    }
    /// The last `max` changes, oldest first.
    pub fn history(&self, max: usize) -> Result<Vec<HistoryEntry>, Fail> {
        self.port.inner.files.history(max)
    }
    /// Whether anything above may have changed since the last time. It is cheap: ask it as often as
    /// you draw, and when it says yes, call `reload` on your state too. It does not notice a
    /// connection that was cut or a permission that ran out, so look at those every few seconds.
    pub fn changed_since(&self, mark: &mut Mark) -> bool {
        let now = Mark(self.port.inner.files.stamps());
        let changed = now != *mark;
        *mark = now;
        changed
    }
}

fn person<'j>(action: &'j str, none: &'j Map<String, Value>) -> Job<'j> {
    Job {
        action,
        by: "person",
        via: "window",
        person: true,
        outside: false,
        args: none,
        shown: none,
        reason: "",
        revision: None,
        undoing: None,
    }
}
