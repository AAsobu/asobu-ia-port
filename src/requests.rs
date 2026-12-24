use crate::{Fail, Options, files::Files, util};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::cell::{Cell, RefCell};

/// What to ask the person.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub(crate) summary: String,
    pub(crate) details: Value,
}
impl Request {
    /// One sentence: what will happen if they accept.
    pub fn new(summary: impl Into<String>) -> Self {
        Self {
            summary: summary.into(),
            details: Value::Null,
        }
    }
    /// Exactly what it would affect, for the window to show. The permission is tied to it: if it
    /// changes, the person is asked again. It is kept in a file, so leave secrets out.
    pub fn details(mut self, details: Value) -> Self {
        self.details = details;
        self
    }
}

/// What the person has said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// Nothing yet.
    Pending,
    /// Yes, once.
    Accepted,
    /// No, while this window stays open.
    Rejected,
}

/// A request, for the window to show.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RequestInfo {
    /// Identifies exactly this content. If anything changes, it is another request.
    pub id: String,
    /// The action that asked.
    pub action: String,
    /// What will happen.
    pub summary: String,
    /// What it would affect.
    pub details: Value,
    /// The arguments. The secret ones say `(hidden)`.
    pub args: Map<String, Value>,
    /// Why, in the assistant's words. Show it as a quote: nobody checked it. Invisible characters are
    /// already gone from here and from `by`.
    pub reason: String,
    /// The name the assistant gave. Not checked.
    pub by: String,
    /// How they got here, such as `cli` or `mcp`.
    #[serde(default)]
    pub via: String,
    /// The name and the way of others who asked for exactly the same while it was waiting.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) also: Vec<(String, String)>,
    /// What the person said.
    pub answer: Answer,
    /// When it was asked, in seconds since 1970 (UTC).
    pub asked_at: u64,
    #[serde(default)]
    answered_at: u64,
    /// Covers the secret arguments too, without holding them.
    mark: String,
}

/// Enough for the assistants of one person. Whoever does not fit can still call again.
const ALSO_MAX: usize = 16;
impl RequestInfo {
    /// The names of all the assistants that asked for exactly this while it was waiting, at most 17. Any
    /// of them can use the yes, once in all. `reason` is of the first one.
    pub fn asked_by(&self) -> Vec<&str> {
        let mut l = vec![self.by.as_str()];
        for (by, _) in &self.also {
            if !l.contains(&by.as_str()) {
                l.push(by);
            }
        }
        l
    }
    /// Whether this caller asked for it. A list from before does not say by which way.
    pub(crate) fn is_by(&self, by: &str, via: &str) -> bool {
        (self.by == by && (self.via.is_empty() || self.via == via))
            || self.also.iter().any(|(b, v)| b == by && v == via)
    }
    /// Everything the person has to see before saying yes, ready to print or draw: the summary, the
    /// details and the arguments. Characters that could hide or reorder the text are written out,
    /// like `\\u{202e}`.
    pub fn text(&self) -> String {
        let mut out = util::visible(&self.summary);
        // One line for each thing, always as JSON: a text with a line break inside cannot pass for
        // another line.
        match &self.details {
            Value::Null => {}
            Value::Array(l) => {
                for v in l {
                    out += &format!("\n- {}", util::visible(&v.to_string()));
                }
            }
            Value::Object(o) => {
                for (k, v) in o {
                    let k = Value::from(k.as_str());
                    out += &format!(
                        "\n{}: {}",
                        util::visible(&k.to_string()),
                        util::visible(&v.to_string())
                    );
                }
            }
            v => out += &format!("\n{}", util::visible(&v.to_string())),
        }
        for (name, value) in &self.args {
            out += &format!("\n{name}: {}", util::visible(&value.to_string()));
        }
        out
    }
}

/// The list belongs to the window that is open: opening one starts it empty.
pub(crate) fn valid(files: &Files, options: &Options) -> Result<Vec<RequestInfo>, Fail> {
    if !files.window_open()? {
        return Ok(Vec::new());
    }
    let (mut list, now, lasts) = (
        files.requests()?,
        util::now(),
        options.permission_lasts.as_secs(),
    );
    // A clock that went back does not make a permission last longer.
    list.retain(|r| {
        r.answer != Answer::Accepted
            || now
                .checked_sub(r.answered_at)
                .is_some_and(|age| age <= lasts)
    });
    Ok(list)
}

/// The same, and what is not valid is gone for good: the clock could come back to where it was.
/// Called with the lock held.
pub(crate) fn tidy(files: &Files, options: &Options) -> Result<Vec<RequestInfo>, Fail> {
    let list = valid(files, options)?;
    if files.requests()?.len() != list.len() {
        files.save_requests(&list)?;
    }
    Ok(list)
}

/// The person's answer. Called with the lock held.
pub(crate) fn answer(files: &Files, options: &Options, id: &str, yes: bool) -> Result<(), Fail> {
    let mut list = tidy(files, options)?;
    let r = list
        .iter_mut()
        .find(|r| r.id == id)
        .ok_or_else(|| Fail::new("stale_request", "That request is not there any more."))?;
    r.answer = if yes {
        Answer::Accepted
    } else {
        Answer::Rejected
    };
    r.answered_at = util::now();
    files.save_requests(&list)
}

/// Lets one call through, if the person said so. It exists only while the lock is held.
pub(crate) struct Gate<'a> {
    pub files: &'a Files,
    pub options: &'a Options,
    pub action: &'a str,
    pub args: &'a Map<String, Value>,
    pub shown: &'a Map<String, Value>,
    pub reason: &'a str,
    pub by: &'a str,
    pub via: &'a str,
    /// Spend a permission as soon as it is used: what follows cannot be taken back.
    pub at_once: bool,
    pub used: RefCell<Vec<String>>,
    /// The person said yes to something in this call.
    pub allowed: Cell<bool>,
}
impl Gate<'_> {
    pub fn request(&self, q: Request) -> Result<Answer, Fail> {
        if self.at_once && self.allowed.get() {
            // The first yes is already spent, so a second question could never be answered in time.
            return Err(Fail::new(
                "invalid_setup",
                "An action outside the state can ask only once. Put everything in one request.",
            ));
        }
        if !self.files.window_open()? {
            return Err(Fail::new(
                "window_closed",
                "Nothing was done. Only the person can allow this, and the app's window is closed. Ask them to open it, and call again.",
            ));
        }
        let mark = util::mark(
            self.files.key(),
            &json!([self.action, self.args, q.summary, q.details]),
        );
        let mut list = tidy(self.files, self.options)?;
        let same = |r: &&RequestInfo| {
            r.mark == mark
                && r.action == self.action
                && r.summary == q.summary
                && r.details == q.details
                && r.args == *self.shown
        };
        if let Some(p) = list.iter().position(|r| same(&r)) {
            let r = &mut list[p];
            let (id, answer) = (r.id.clone(), r.answer);
            if answer == Answer::Pending && !r.is_by(self.by, self.via) && r.also.len() < ALSO_MAX {
                // Only for `wait` to tell them too.
                r.also.push((self.by.into(), self.via.into()));
                self.files.save_requests(&list)?;
            }
            if answer == Answer::Accepted && !self.used.borrow().contains(&id) {
                self.used.borrow_mut().push(id);
                self.allowed.set(true);
                if self.at_once {
                    self.spend()?;
                }
            }
            return Ok(answer);
        }
        if list.iter().filter(|r| r.answer == Answer::Pending).count() >= self.options.max_requests
        {
            return Err(Fail::new(
                "too_many_requests",
                "Too many things are already waiting for the person.",
            ));
        }
        list.push(RequestInfo {
            id: util::random_id(),
            action: self.action.into(),
            summary: q.summary,
            details: q.details,
            args: self.shown.clone(),
            reason: util::clip(self.reason, self.options.max_reason),
            by: self.by.into(),
            via: self.via.into(),
            also: Vec::new(),
            answer: Answer::Pending,
            asked_at: util::now(),
            answered_at: 0,
            mark,
        });
        self.files.save_requests(&list)?;
        Ok(Answer::Pending)
    }
    /// Written before the change itself: if the program is cut in between, the person is asked
    /// again, and nothing runs twice.
    pub fn spend(&self) -> Result<(), Fail> {
        let used = self.used.take();
        if used.is_empty() {
            return Ok(());
        }
        let mut list = self.files.requests()?;
        list.retain(|r| !used.contains(&r.id));
        self.files.save_requests(&list)
    }
}
