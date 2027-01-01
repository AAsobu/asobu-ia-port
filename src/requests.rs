//! What the person is asked, and whether a call may go on. `Gate::request` decides it, for every action that
//! needs a yes. A yes is only for exactly what was shown, and is good once.

use crate::{
    Fail, Options,
    chat::Asking,
    files::{Files, Listed},
    util,
};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value, json};
use std::cell::{Cell, RefCell};

/// What to ask the person.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub(crate) summary: String,
    pub(crate) details: Value,
    pub(crate) topic: Option<String>,
    pub(crate) in_app: bool,
    /// All that is in the details, in sentences, to show these instead.
    pub(crate) says: Vec<String>,
}
impl Request {
    /// One sentence: what will happen if they accept.
    pub fn new(summary: impl Into<String>) -> Self {
        Self {
            summary: summary.into(),
            details: Value::Null,
            topic: None,
            in_app: false,
            says: Vec::new(),
        }
    }
    /// Never ask this in the chat, only in the app's own window or console. It only matters with
    /// [`Options::yes_in_chat`](crate::Options::yes_in_chat).
    pub fn only_in_app(mut self) -> Self {
        self.in_app = true;
        self
    }
    /// Exactly what it would affect, for the window to show. The permission is tied to it: if it
    /// changes, the person is asked again. It is kept in a file, so leave secrets out.
    pub fn details(mut self, details: Value) -> Self {
        self.details = details;
        self
    }
    /// What it is about, such as the name of a profile, so that the person can say no to all of it with
    /// [`Desk::block`](crate::Desk::block). Take it from your data, after checking the arguments: with a
    /// text that the assistant can write in more than one way, it could get around the no.
    pub fn topic(mut self, topic: impl AsRef<str>) -> Self {
        self.topic = Some(util::visible(topic.as_ref()));
        self
    }
}

/// What the person has said. Only `Accepted` is a yes: treat any other, also one that you do not know,
/// as no yes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Answer {
    /// Nothing yet.
    Pending,
    /// Yes, once.
    Accepted,
    /// No, while this window stays open. In the chat, for as long as
    /// [`Options::permission_lasts`](crate::Options::permission_lasts).
    Rejected,
}

/// A request, for the window to show. As JSON it can have other keys, which are the port's own and can
/// change: use only the fields that are explained here.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct RequestInfo {
    /// Identifies exactly this content. If anything changes, it is another request.
    pub id: String,
    /// The action that asked.
    pub action: String,
    /// What it is about, if the app said so. It is safe to print.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    /// What will happen.
    pub summary: String,
    /// What it would affect.
    pub details: Value,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    says: Vec<String>,
    /// The arguments. The secret ones say `(hidden)`.
    pub args: Map<String, Value>,
    /// Why, in the assistant's words. Show it as a quote: nobody checked it. Invisible characters are
    /// already gone from here and from `by`.
    pub reason: String,
    /// The name the assistant gave. Not checked.
    pub by: String,
    /// How they got here, such as `cli` or `mcp`.
    pub via: String,
    /// The name and the way of others who asked for exactly the same while it was waiting.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) also: Vec<(String, String)>,
    /// What the person said.
    pub answer: Answer,
    /// When it was asked, in seconds since 1970 (UTC).
    pub asked_at: u64,
    answered_at: u64,
    /// The no to everything that said no to this one. If it is the `id` of this one, this is that no and
    /// not a request: it is kept in the same list, as a no, so that whatever reads it finds a no.
    #[serde(skip_serializing_if = "Option::is_none")]
    blocked_by: Option<String>,
    /// Covers the secret arguments too, without holding them.
    mark: String,
}
// See `ActivityFile`.
#[derive(Deserialize)]
#[serde(remote = "Answer", rename_all = "snake_case")]
enum AnswerFile {
    Pending,
    Accepted,
    Rejected,
}
#[derive(Deserialize)]
#[serde(remote = "RequestInfo")]
struct RequestFile {
    id: String,
    action: String,
    #[serde(default)]
    topic: Option<String>,
    summary: String,
    details: Value,
    #[serde(default)]
    says: Vec<String>,
    args: Map<String, Value>,
    reason: String,
    by: String,
    #[serde(default)]
    via: String,
    #[serde(default)]
    also: Vec<(String, String)>,
    #[serde(with = "AnswerFile")]
    answer: Answer,
    asked_at: u64,
    #[serde(default)]
    answered_at: u64,
    #[serde(default)]
    blocked_by: Option<String>,
    mark: String,
}
impl Listed for RequestInfo {
    fn read<'de, D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        RequestFile::deserialize(d)
    }
}

/// A no to everything an action asks, or to one topic of it. See [`Desk::block`](crate::Desk::block).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Block {
    /// For [`Desk::unblock`](crate::Desk::unblock).
    pub id: String,
    /// The action that is not asked about any more.
    pub action: String,
    /// Only about this. `None`: about anything.
    pub topic: Option<String>,
    /// Since when, in seconds since 1970 (UTC).
    pub at: u64,
}
/// More than a person would ever say.
const BLOCKS_MAX: usize = 100;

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
    /// What takes place on the screen and can change: if it does, something may be somewhere else.
    pub(crate) fn drawn(&self) -> (String, Answer, usize) {
        (self.id.clone(), self.answer, self.also.len())
    }
    pub(crate) fn is_block(&self) -> bool {
        self.blocked_by.as_ref() == Some(&self.id)
    }
    /// Whether this is a no to everything like that.
    fn blocks(&self, action: &str, topic: Option<&str>) -> bool {
        self.is_block()
            && self.action == action
            && (self.topic.is_none() || self.topic.as_deref() == topic)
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
        text(&self.summary, &self.details, &self.says, &self.args)
    }
}
/// See [`RequestInfo::text`].
pub(crate) fn text(
    summary: &str,
    details: &Value,
    says: &[String],
    args: &Map<String, Value>,
) -> String {
    let mut out = util::visible(summary);
    // One line for each thing, always as JSON: a text with a line break inside cannot pass for
    // another line.
    match details {
        _ if !says.is_empty() => {
            for line in says {
                out += &format!("\n- {}", util::visible(line));
            }
        }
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
    for (name, value) in args {
        out += &format!("\n{name}: {}", util::visible(&value.to_string()));
    }
    out
}

/// The requests that count now, without the blocks.
pub(crate) fn valid(files: &Files, options: &Options) -> Result<Vec<RequestInfo>, Fail> {
    let mut list = all(files, options)?;
    list.retain(|r| !r.is_block());
    Ok(list)
}

/// The list belongs to the window that is open: opening one starts it empty.
fn all(files: &Files, options: &Options) -> Result<Vec<RequestInfo>, Fail> {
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
fn tidy(files: &Files, options: &Options) -> Result<Vec<RequestInfo>, Fail> {
    let list = all(files, options)?;
    if files.requests()?.len() != list.len() {
        files.save_requests(&list)?;
    }
    Ok(list)
}

/// Whether [`tidy`] has something to do.
pub(crate) fn untidy(files: &Files, options: &Options) -> Result<bool, Fail> {
    Ok(files.requests()?.len() != all(files, options)?.len())
}
/// Called with the lock held.
pub(crate) fn tidied(files: &Files, options: &Options) -> Result<Vec<RequestInfo>, Fail> {
    tidy(files, options)?;
    valid(files, options)
}

/// Everything that was asked and answered ends, but not what the person never wants to be asked.
pub(crate) fn end_answers(files: &Files) -> Result<(), Fail> {
    // If it cannot be read, an old yes could be there. Without the blocks, it only asks again.
    let mut list = match files.requests() {
        Err(e) if e.code == "other_version" => return Err(e),
        l => l.unwrap_or_default(),
    };
    list.retain(RequestInfo::is_block);
    files.save_requests(&list)
}

pub(crate) fn blocks(files: &Files, options: &Options) -> Result<Vec<Block>, Fail> {
    let list = all(files, options)?.into_iter().filter(|r| r.is_block());
    Ok(list
        .map(|r| Block {
            id: r.id,
            action: r.action,
            topic: r.topic,
            at: r.asked_at,
        })
        .collect())
}

/// Called with the lock held.
pub(crate) fn block(
    files: &Files,
    options: &Options,
    action: &str,
    topic: Option<&str>,
) -> Result<(), Fail> {
    let (mut list, topic) = (tidy(files, options)?, topic.map(util::visible));
    let same = |r: &RequestInfo| r.is_block() && r.action == action && r.topic == topic;
    if list.iter().any(same) {
        return Ok(());
    }
    if list.iter().filter(|r| r.is_block()).count() >= BLOCKS_MAX {
        return Err(Fail::new(
            "too_many_blocks",
            "Too many things are blocked already. Remove one first.",
        ));
    }
    let (id, now) = (util::random_id(), util::now());
    let new = RequestInfo {
        id: id.clone(),
        action: action.into(),
        topic,
        summary: "The person does not want to be asked about this.".into(),
        details: Value::Null,
        says: Vec::new(),
        args: Map::new(),
        reason: String::new(),
        by: String::new(),
        via: String::new(),
        also: Vec::new(),
        answer: Answer::Rejected,
        asked_at: now,
        answered_at: now,
        blocked_by: Some(id.clone()),
        mark: String::new(),
    };
    for r in &mut list {
        if r.answer != Answer::Rejected && new.blocks(&r.action, r.topic.as_deref()) {
            r.answer = Answer::Rejected;
            r.answered_at = now;
            r.blocked_by = Some(id.clone());
        }
    }
    list.push(new);
    files.save_requests(&list)
}

/// What it said no to can be asked again. It gives no yes. Called with the lock held.
pub(crate) fn unblock(files: &Files, options: &Options, id: &str) -> Result<(), Fail> {
    let mut list = tidy(files, options)?;
    if !list.iter().any(|r| r.is_block() && r.id == id) {
        return Err(Fail::new("no_such_block", "That is not blocked any more."));
    }
    list.retain(|r| r.blocked_by.as_deref() != Some(id));
    files.save_requests(&list)
}

/// The person's answer. Called with the lock held.
pub(crate) fn answer(files: &Files, options: &Options, id: &str, yes: bool) -> Result<(), Fail> {
    let mut list = tidy(files, options)?;
    let p = list
        .iter()
        .position(|r| r.id == id && !r.is_block())
        .ok_or_else(|| Fail::new("stale_request", "That request is not there any more."))?;
    let blocked = |r: &RequestInfo| r.blocks(&list[p].action, list[p].topic.as_deref());
    if yes && list.iter().any(blocked) {
        return Err(Fail::new(
            "blocked",
            "You said that you do not want to be asked about this. Remove that first.",
        ));
    }
    let r = &mut list[p];
    r.blocked_by = None;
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
    pub app: &'a str,
    pub action: &'a str,
    pub args: &'a Map<String, Value>,
    pub shown: &'a Map<String, Value>,
    pub reason: &'a str,
    pub by: &'a str,
    pub via: &'a str,
    /// Spend a permission as soon as it is used: what follows cannot be taken back.
    pub at_once: bool,
    /// If this call can ask in the chat when no window is open.
    pub chat: Option<&'a Asking>,
    /// The last yes came from the chat.
    pub in_chat: Cell<bool>,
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
        if self.files.window_open()? {
            return self.ask_in_window(q);
        }
        // Without a window, the only other place to ask is the chat.
        match self.chat {
            Some(chat) if !q.in_app => self.ask_in_chat(chat, q),
            _ => Err(Fail::new(
                "window_closed",
                "Nothing was done. Only the person can allow this, and the app's window is closed. Ask them to open it, and call again.",
            )),
        }
    }
    fn ask_in_chat(&self, chat: &Asking, q: Request) -> Result<Answer, Fail> {
        let yes = Cell::new(false);
        let answer = chat.request(
            self.app,
            self.action,
            self.args,
            self.shown,
            self.reason,
            q,
            self.options,
            &yes,
        );
        if yes.get() {
            self.allowed.set(true);
            self.in_chat.set(true);
        }
        answer
    }
    /// Looks for the same request in the list, and adds it if it is not there.
    fn ask_in_window(&self, q: Request) -> Result<Answer, Fail> {
        // Has the person already been asked exactly this?
        let mark = util::mark(
            self.files.key(),
            &json!([self.action, self.args, q.summary, q.details]),
        );
        let mut list = tidy(self.files, self.options)?;
        // Before any yes: this no is the last word.
        if list
            .iter()
            .any(|r| r.blocks(self.action, q.topic.as_deref()))
        {
            return Ok(Answer::Rejected);
        }
        let same = |r: &&RequestInfo| {
            !r.is_block()
                && r.mark == mark
                && r.topic == q.topic
                && r.action == self.action
                && r.summary == q.summary
                && r.details == q.details
                && r.says == q.says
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
        // No: from now on it waits for them.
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
            topic: q.topic,
            summary: q.summary,
            details: q.details,
            says: q.says,
            args: self.shown.clone(),
            reason: util::clip(self.reason, self.options.max_reason),
            by: self.by.into(),
            via: self.via.into(),
            also: Vec::new(),
            answer: Answer::Pending,
            asked_at: util::now(),
            answered_at: 0,
            blocked_by: None,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;
    use std::{
        env, fs, io,
        sync::{Arc, Mutex},
    };

    /// What it was given, and whether reading fails now.
    #[derive(Clone, Default)]
    struct Shelf(Arc<Mutex<(Vec<u8>, bool)>>);
    impl Store for Shelf {
        fn read(&self, _: &str) -> io::Result<Option<Vec<u8>>> {
            let shelf = self.0.lock().unwrap();
            if shelf.1 {
                return Err(io::ErrorKind::Other.into());
            }
            Ok(Some(shelf.0.clone()))
        }
        fn write(&self, _: &str, bytes: &[u8]) -> io::Result<()> {
            self.0.lock().unwrap().0 = bytes.into();
            Ok(())
        }
    }

    #[test]
    fn answers_end_even_if_they_cannot_be_read() {
        let dir = env::temp_dir().join(format!("ia-port-answers-{}", std::process::id()));
        let shelf = Shelf::default();
        let files = Files::open(dir.clone(), false, Some(Box::new(shelf.clone()))).unwrap();
        let open = files.window().unwrap();
        block(&files, &Options::new(), "wipe", None).unwrap();
        end_answers(&files).unwrap();
        assert_eq!(files.requests().unwrap().len(), 1, "a no stays");
        shelf.0.lock().unwrap().1 = true;
        assert!(files.requests().is_err());
        end_answers(&files).unwrap();
        shelf.0.lock().unwrap().1 = false;
        assert!(files.requests().unwrap().is_empty());
        drop(open);
        fs::remove_dir_all(&dir).unwrap();
    }
}
