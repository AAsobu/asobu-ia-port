//! The person's side, for the window of an app: the requests and their answers, undo, the history, and
//! saving what the person does. A yes comes in through here, so nothing in this file may be offered to an
//! assistant.

use crate::{
    Answer, Block, Fail, Port, RequestInfo, State,
    files::{Files, Listed, Lock, Undo},
    mailbox::{NOT_KNOWN, Serving},
    port::Job,
    port::names,
    requests,
};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use std::{
    cell::RefCell,
    sync::{Mutex, MutexGuard},
    time::{Instant, SystemTime},
};

/// Something an assistant tried. Never holds arguments nor values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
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
#[derive(Debug, Clone, PartialEq, Serialize)]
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
    /// If it needed the person's yes and had it, where they gave it: `app`, or `chat` with
    /// [`Options::yes_in_chat`](crate::Options::yes_in_chat).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub yes_in: Option<String>,
    /// Only with [`History::Values`](crate::History::Values).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<Map<String, Value>>,
    /// Only with [`History::Values`](crate::History::Values).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub values: Option<Value>,
}
// How the port reads its own lists. The types above do not say that they can be read: it would be a
// promise about the files. The compiler checks that the fields are the same.
#[derive(Deserialize)]
#[serde(remote = "Activity")]
struct ActivityFile {
    at: u64,
    by: String,
    via: String,
    action: String,
    error: Option<String>,
    times: u32,
}
#[derive(Deserialize)]
#[serde(remote = "Connection")]
struct ConnectionFile {
    name: Option<String>,
    read_only: bool,
    since: u64,
}
#[derive(Deserialize)]
#[serde(remote = "HistoryEntry")]
struct HistoryFile {
    at: u64,
    by: String,
    via: String,
    person: bool,
    action: String,
    fields: Vec<String>,
    error: Option<String>,
    #[serde(default)]
    yes_in: Option<String>,
    #[serde(default)]
    args: Option<Map<String, Value>>,
    #[serde(default)]
    values: Option<Value>,
}
impl Listed for Activity {
    fn read<'de, D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        ActivityFile::deserialize(d)
    }
}
impl Listed for Connection {
    fn read<'de, D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        ConnectionFile::deserialize(d)
    }
}
impl Listed for HistoryEntry {
    fn read<'de, D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        HistoryFile::deserialize(d)
    }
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

fn info(u: Undo) -> UndoInfo {
    UndoInfo {
        fields: names(&u.fields),
        id: u.id,
        at: u.at,
        by: u.by,
        person: u.person,
        action: u.action,
    }
}

/// Remembers what [`Desk::changed_since`] last saw. Start with `Mark::default()`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Mark(Vec<Option<(SystemTime, u64)>>);

/// The requests, since when, and how many times they were hidden.
type Shown = (Vec<(String, Answer, usize)>, Instant, u64);

/// The person's side: keep it while your window is open. Dropping it, or the program being cut,
/// ends every request and permission.
///
/// Nothing here can be reached by an assistant through the port. Do not offer it as an action.
pub struct Desk<S> {
    pub(crate) port: Port<S>,
    /// If the data is in memory.
    pub(crate) serving: Option<Mutex<Serving>>,
    /// The requests on the screen, and since when they are exactly these.
    shown: Mutex<Shown>,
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
        // An assistant that looks for the help starts the program as a person would, and reads this.
        let window = || {
            files.window().map_err(|mut e| {
                if e.code == "window_open" {
                    let [ai, mcp] = &port.inner.options.start;
                    e.message += &format!(" An assistant does not open one: it starts this program with `{ai}` or `{mcp}`.");
                }
                e
            })
        };
        let (lock, open) = if S::in_memory() {
            // The window that is open must not find this lock taken while this one waits.
            let open = window()?;
            (files.lock()?, open)
        } else {
            // Permissions are looked at with this lock held, so nobody sees the old ones as valid.
            let lock = files.lock()?;
            (lock, window()?)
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
            shown: Mutex::new((Vec::new(), Instant::now(), 0)),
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

    /// Reads the state again, before showing it: an assistant may have changed it. It saves nothing, and
    /// what `app` had and was not saved is lost. If it fails, a [`Saved`](crate::Saved) stays as it was.
    pub fn reload(&self, app: &mut S) -> Result<(), Fail> {
        app.reload()
    }

    /// What the assistants have asked, oldest first, with what was answered.
    /// Show [`RequestInfo::text`] in full. Call it only as you draw them, and not while the window is
    /// hidden: the time before a yes counts starts here. See
    /// [`Options::yes_after`](crate::Options::yes_after).
    pub fn requests(&self) -> Result<Vec<RequestInfo>, Fail> {
        let hidden = self.shown().2;
        let list = self.list()?;
        let drawn: Vec<_> = list.iter().map(RequestInfo::drawn).collect();
        let mut shown = self.shown();
        // If it was hidden while this read them, they are not on the screen.
        if shown.2 == hidden && shown.0 != drawn {
            // Something came, went or takes more place, so another may be under the pointer now.
            (shown.0, shown.1) = (drawn, Instant::now());
        }
        drop(shown);
        Ok(list)
    }
    /// How many requests wait for an answer, to tell the person that there is something to see. Unlike
    /// [`requests`](Desk::requests), it does not count as showing them.
    pub fn waiting(&self) -> Result<usize, Fail> {
        Ok(Files::waiting(&self.list()?))
    }
    /// Optional: say that the requests are not on the screen now, for example when the window is
    /// minimized or shows another page. No yes counts until [`requests`](Desk::requests) gives them
    /// again, and then the time before it starts from zero. Call it as often as you like. A no always
    /// counts, and a yes that was already given stays.
    pub fn hidden(&self) {
        let mut shown = self.shown();
        *shown = (Vec::new(), Instant::now(), shown.2.wrapping_add(1));
    }
    fn shown(&self) -> MutexGuard<'_, Shown> {
        self.shown.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Whether a yes to this request would count now, to draw the button. After an answer, or when a
    /// request comes or goes, it is no for a moment.
    pub fn can_accept(&self, id: &str) -> bool {
        self.could_accept(id, Instant::now())
    }
    pub(crate) fn could_accept(&self, id: &str, at: Instant) -> bool {
        let shown = self.shown();
        at.saturating_duration_since(shown.1) >= self.port.inner.options.yes_after
            && shown.0.iter().any(|x| x.0 == id)
    }
    /// If the requests changed since then, they are on the screen only now.
    pub(crate) fn drawn_since(&self, start: Instant) {
        let mut shown = self.shown();
        if shown.1 >= start {
            shown.1 = Instant::now();
        }
    }
    /// Without counting as shown.
    pub(crate) fn list(&self) -> Result<Vec<RequestInfo>, Fail> {
        let i = &self.port.inner;
        if !requests::untidy(&i.files, &i.options)? {
            return requests::valid(&i.files, &i.options);
        }
        let _lock = i.files.lock()?;
        requests::tidied(&i.files, &i.options)
    }
    /// The person says yes, once, to exactly what this request shows. It fails with `too_soon`, and
    /// nothing changes, if the requests were not on the screen for long enough. See
    /// [`can_accept`](Desk::can_accept).
    pub fn accept(&self, id: &str) -> Result<(), Fail> {
        self.accept_at(id, Instant::now())
    }
    /// For a yes that was given at that moment and is attended now.
    pub(crate) fn accept_at(&self, id: &str, at: Instant) -> Result<(), Fail> {
        self.answer(id, true, at)
    }
    /// The person says no, until this window closes. It also takes back a yes that was not used.
    pub fn reject(&self, id: &str) -> Result<(), Fail> {
        self.answer(id, false, Instant::now())
    }
    fn answer(&self, id: &str, yes: bool, at: Instant) -> Result<(), Fail> {
        let i = &self.port.inner;
        let soon = yes && !self.could_accept(id, at);
        let _lock = i.files.lock()?;
        if soon {
            let list = requests::valid(&i.files, &i.options)?;
            match list.iter().find(|r| r.id == id).map(|r| r.answer) {
                // The second click on the same button. The first one counts, with its own time.
                Some(Answer::Accepted) => return Ok(()),
                Some(_) => {
                    return Err(Fail::new(
                        "too_soon",
                        "The requests on the screen changed only a moment ago, so this yes does not count. Read it and accept it again.",
                    ));
                }
                None => {}
            }
        }
        let done = requests::answer(&i.files, &i.options, id, yes);
        // Also for what was pressed while this waited for the lock.
        self.shown().1 = Instant::now();
        done
    }

    /// The person says no to everything that this action asks, or only about one topic, until this window
    /// closes: they are not asked again. It takes back a yes that was not used. What is not asked, such as
    /// a plain `change`, goes on as always. If a process with an older version of the port, without this,
    /// writes the list meanwhile, the block is lost: it asks again, and it never becomes a yes.
    ///
    /// For a button next to a request: `desk.block(&r.action, r.topic.as_deref())`. Fails with
    /// `unknown_action` if nothing is called like that.
    pub fn block(&self, action: &str, topic: Option<&str>) -> Result<(), Fail> {
        let i = &self.port.inner;
        if !i
            .actions
            .iter()
            .any(|a| a.base.name == action && a.changes())
        {
            return Err(Fail::new(
                "unknown_action",
                format!(
                    "No action that can ask is called `{}`.",
                    crate::visible(action)
                ),
            ));
        }
        let _lock = i.files.lock()?;
        let done = requests::block(&i.files, &i.options, action, topic);
        // What was pressed next is for what was there.
        self.shown().1 = Instant::now();
        done
    }
    /// What is blocked, oldest first. Show it, so that the person can take it back.
    pub fn blocked(&self) -> Result<Vec<Block>, Fail> {
        let i = &self.port.inner;
        requests::blocks(&i.files, &i.options)
    }
    /// Takes one back, by its `id`: from then on the assistants can ask again. It never becomes a yes, and
    /// what the person refused one by one stays refused.
    pub fn unblock(&self, id: &str) -> Result<(), Fail> {
        let i = &self.port.inner;
        let _lock = i.files.lock()?;
        let done = requests::unblock(&i.files, &i.options, id);
        // Its row goes away, so another request may be under the pointer now.
        self.shown().1 = Instant::now();
        done
    }

    /// What can be undone, oldest first.
    pub fn undo_list(&self) -> Result<Vec<UndoInfo>, Fail> {
        let l = self.port.inner.files.undo()?;
        Ok(l.into_iter().map(info).collect())
    }
    /// Undoes the last change, or the one with this id, whoever made it. If one of its fields changed
    /// later nothing is touched. Returns the fields that stay as they are because they are secret.
    pub fn undo(&self, app: &mut S, id: Option<&str>) -> Result<Vec<String>, Fail> {
        Ok(self.undo_which(app, id)?.1)
    }
    /// Also says which one it was.
    pub(crate) fn undo_which(
        &self,
        app: &mut S,
        id: Option<&str>,
    ) -> Result<(Option<UndoInfo>, Vec<String>), Fail> {
        self.port.inner.adopt(app)?;
        let (none, chosen) = (Map::new(), RefCell::default());
        let word = self.port.inner.options.word("undo");
        let job = Job {
            undoing: Some(&chosen),
            ..person(word, &none)
        };
        let kept = self.port.inner.undo(app, job, id)?.value;
        Ok((chosen.into_inner().map(info), kept))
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
        chat: None,
    }
}
