//! What the port needs to be able to do with the state of an app: copy it, put it back, read it again and save
//! it. [`Saved`](crate::Saved) and [`Memory`](crate::Memory) already do it for most apps.

use crate::{Call, Fail};
use serde_json::{Value, json};

/// What the port needs from your state. [`Saved`](crate::Saved) already does all of this for a type
/// with serde and `Clone` and one file; write this by hand only when that is not enough.
///
/// New methods will always come with a default, so an implementation keeps working.
pub trait State: Sized {
    /// An exact copy in memory, to go back when something fails.
    type Before;
    /// Takes that copy.
    fn before(&self) -> Self::Before;
    /// Goes back to it. It cannot fail.
    fn rollback(&mut self, before: Self::Before);
    /// Reads the saved state again. Before a change it is called with the lock held, and without it when it is
    /// only to read or to show, as in [`refresh`](State::refresh) and [`Desk::reload`](crate::Desk::reload).
    fn reload(&mut self) -> Result<(), Fail>;
    /// Saves all of it or nothing. Called with the lock held.
    fn save(&mut self) -> Result<(), Fail>;

    /// Whether the state exists only in the memory of the window. Then other processes hand their
    /// calls to it, and the window has to call [`Desk::serve`](crate::Desk::serve). Nothing about undo
    /// or requests is written to disk.
    fn in_memory() -> bool {
        false
    }
    /// Only for states in memory: tells this one from another in the same process, so that a copy is
    /// never taken for the one that the window shows. Anything but 0.
    fn identity(&self) -> u64 {
        0
    }
    /// Fields that move by themselves, such as a percentage. They do not make another revision, so
    /// `wait` and `follow` do not tell them and an assistant can change the rest. Like
    /// [`secret_fields`](State::secret_fields).
    fn unwatched_fields(&self) -> Vec<String> {
        Vec::new()
    }
    /// Called before every action, without the lock, so that reads are up to date.
    fn refresh(&mut self) -> Result<(), Fail> {
        self.reload()
    }
    /// Whether an assistant can change things now. Return your own code, such as `job_running`. It is
    /// asked before the change, never about its result.
    fn can_change(&self) -> Result<(), Fail> {
        Ok(())
    }
    /// The last word before saving. It may ask the person with [`Call::request`].
    fn validate(&self, _before: &Self::Before, _call: &Call<'_>) -> Result<(), Fail> {
        Ok(())
    }
    /// The whole state as JSON, secrets included: the port hides them before writing anything.
    /// Without it there is no undo, and the history does not say which fields changed.
    fn snapshot(&self) -> Option<Value> {
        None
    }
    /// Takes a state that came from [`snapshot`](State::snapshot), for undo.
    fn restore(&mut self, _state: Value) -> Result<(), Fail> {
        Err(Fail::new("cannot_undo", "This app does not support undo."))
    }
    /// What else the person should see before letting an assistant undo something. Called on the state
    /// as undoing would leave it; `_now` is how it is. The request already has each field with its value
    /// now and the one it goes back to, so this is for what they mean: what a profile holds, and not
    /// only its name. Like [`Request::details`](crate::Request::details): the yes is tied to it, and it
    /// is kept in a file, so leave secrets out.
    fn undo_details(&self, _now: &Self::Before) -> Value {
        Value::Null
    }
    /// Fields whose values the port keeps out of its own files: `token`, `accounts.*.password`. Not out of
    /// what an action answers: with the data in memory, an answer stays in a file until it is collected.
    fn secret_fields(&self) -> Vec<String> {
        Vec::new()
    }
    /// Your own revision number. Without it, the port works one out from the snapshot.
    fn revision(&self) -> Option<Revision> {
        None
    }
    /// What `status` answers.
    fn status(&self) -> Status {
        Status::standby()
    }
}

/// Identifies one version of the state. An assistant sends back the one it read.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Revision {
    /// A counter of yours.
    Number(u64),
    /// Anything else.
    Text(String),
}
impl Revision {
    pub(crate) fn json(&self) -> Value {
        match self {
            Self::Number(n) => (*n).into(),
            Self::Text(t) => t.as_str().into(),
        }
    }
    pub(crate) fn is(&self, given: &Value) -> bool {
        match self {
            // The command line sends text.
            Self::Number(n) => given.as_u64() == Some(*n) || given.as_str() == Some(&n.to_string()),
            Self::Text(t) => given.as_str() == Some(t),
        }
    }
}

/// The moment your app is in.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Phase {
    /// Nothing is going on.
    Standby,
    /// Something is running.
    Live,
    /// It could not be found out, and why. Never report this as standby.
    Unknown(String),
}
/// What `status` answers, besides what the port adds.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Status {
    /// The moment your app is in.
    pub phase: Phase,
    /// Anything worth telling.
    pub data: Value,
    /// What changes all the time.
    pub quiet: Value,
}
impl Status {
    /// Nothing is going on.
    pub fn standby() -> Self {
        Self {
            phase: Phase::Standby,
            data: Value::Null,
            quiet: Value::Null,
        }
    }
    /// Something is running.
    pub fn live() -> Self {
        Self {
            phase: Phase::Live,
            ..Self::standby()
        }
    }
    /// It could not be found out.
    pub fn unknown(why: impl Into<String>) -> Self {
        Self {
            phase: Phase::Unknown(why.into()),
            ..Self::standby()
        }
    }
    /// Adds your own data.
    pub fn data(mut self, data: Value) -> Self {
        self.data = data;
        self
    }
    /// Adds data that changes all the time, such as a clock or a percentage. It is told, but it does
    /// not count as a change for `wait` and `follow`. If it comes from your state, say so there too, with
    /// [`Saved::unwatched`](crate::Saved::unwatched): the state is watched as a whole.
    pub fn quiet(mut self, data: Value) -> Self {
        self.quiet = data;
        self
    }
    pub(crate) fn json(&self, change: Result<(), Fail>) -> Value {
        let (phase, why) = match &self.phase {
            Phase::Standby => ("standby", None),
            Phase::Live => ("live", None),
            Phase::Unknown(w) => ("unknown", Some(w)),
        };
        let mut v = json!({"phase": phase, "can_now": {"read": true, "change": change.is_ok()}, "data": self.data});
        if !self.quiet.is_null() {
            v["quiet"] = self.quiet.clone();
        }
        if let Some(w) = why {
            v["unknown_because"] = w.as_str().into();
        }
        if let Err(e) = change {
            v["cannot_change_because"] = json!({"code": e.code, "message": e.message});
        }
        v
    }
}
