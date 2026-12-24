//! Lets an app change the words that assistants see, with [`Options::words`]: the names of the included
//! actions, their arguments, the keys of an answer and the codes. Adding a word to `KNOWN` can stop an app that
//! already uses it as a name for something else, so say it in the notes of that version.

use crate::{Fail, Options, port::Done};
use serde_json::{Map, Value};

/// Everything that can be called something else: the actions that come included, their arguments, the
/// keys of an answer and the codes of a failure. One word is the same thing everywhere.
const KNOWN: &[&str] = &[
    // Actions, and the command.
    "help",
    "status",
    "requests",
    "changes",
    "undo",
    "wait",
    "result",
    "follow",
    // Arguments.
    "revision",
    "reason",
    "seconds",
    "since",
    "id",
    // Every answer.
    "ok",
    "data",
    "warning",
    "error",
    "code",
    "message",
    "event",
    "at",
    "because",
    // What is inside, if the action came included.
    "phase",
    "can_now",
    "cannot_change_because",
    "unknown_because",
    "quiet",
    "app",
    "name",
    "version",
    "window_open",
    "waiting_for_person",
    "action",
    "answer",
    "asked_at",
    "by",
    "fields",
    "undone",
    "not_undone",
    "changed",
    "mark",
    "answered",
    "command_line",
    "guide",
    "classes",
    "rules",
    "actions",
    "class",
    "arguments",
    // Failures. `window_open` is above.
    "unknown_action",
    "unknown_argument",
    "missing_argument",
    "invalid_argument",
    "person_only",
    "read_only_connection",
    "not_allowed",
    "revision_changed",
    "revision_needed",
    "no_revision",
    "busy",
    "needs_person",
    "rejected_by_person",
    "window_closed",
    "too_many_requests",
    "cannot_ask",
    "not_answered",
    "stale_request",
    "cannot_undo",
    "cannot_save",
    "nothing_to_undo",
    "changed_since",
    "holds_secret",
    "invalid_setup",
    "bad_file",
    "io_error",
    "window_not_answering",
    "window_cut",
    "still_running",
    "no_such_call",
    "not_known",
    "action_failed",
    "secret_not_carried",
    "other_version",
];
/// What is under these is the app's, or a list of values and not of keys.
const LEFT_ALONE: &[&str] = &["data", "quiet", "guide", "arguments", "classes", "can_now"];

impl Options {
    /// How this app says it.
    pub(crate) fn word<'a>(&'a self, word: &'a str) -> &'a str {
        self.words
            .iter()
            .find(|(old, _)| old == word)
            .map_or(word, |(_, new)| new)
    }

    /// Mistakes in the list, found when the app starts.
    pub(crate) fn wrong_words(&self) -> Option<String> {
        let [ai, mcp] = &self.start;
        for new in [ai, mcp] {
            if !crate::action::good_name(new) || new.starts_with('-') {
                return Some(format!("`{new}` is not a good word to start with."));
            }
        }
        if ai == mcp {
            return Some(format!("`{ai}` would start two things."));
        }
        for (i, (old, new)) in self.words.iter().enumerate() {
            if !KNOWN.contains(&old.as_str()) {
                return Some(format!("`{old}` is not a word of the port."));
            }
            if self.words[..i].iter().any(|(o, _)| o == old) {
                return Some(format!("`{old}` is changed twice."));
            }
            if !crate::action::good_name(new) || new.starts_with('-') {
                return Some(format!("`{new}` is not a good word."));
            }
            // Two things with the same name could not be told apart.
            if KNOWN.iter().any(|w| w != old && self.word(w) == new) {
                return Some(format!("`{new}` would mean two things."));
            }
        }
        None
    }

    fn renamed(&self, m: Map<String, Value>) -> Map<String, Value> {
        m.into_iter()
            .map(|(k, v)| (self.word(&k).to_owned(), v))
            .collect()
    }

    /// The data of an action that comes included. What the app put in it stays as it is.
    pub(crate) fn said(&self, v: Value) -> Value {
        if self.words.is_empty() {
            return v;
        }
        match v {
            Value::Object(m) => {
                let one = |(k, v): (String, Value)| {
                    let v = match v {
                        Value::String(s) if k == "code" => self.word(&s).into(),
                        v if LEFT_ALONE.contains(&k.as_str()) => v,
                        v => self.said(v),
                    };
                    (self.word(&k).to_owned(), v)
                };
                Value::Object(m.into_iter().map(one).collect())
            }
            Value::Array(l) => l.into_iter().map(|v| self.said(v)).collect(),
            v => v,
        }
    }

    /// The answer as an assistant gets it. Only what is around the data: that is already said.
    pub(crate) fn outside(&self, v: Value) -> Value {
        let Value::Object(mut m) = v else { return v };
        if self.words.is_empty() {
            return m.into();
        }
        if let Some(e) = m.remove("error") {
            m.insert("error".into(), self.said(e));
        }
        self.renamed(m).into()
    }
    pub(crate) fn answer(&self, r: &Result<Done, Fail>) -> Value {
        self.outside(Done::json(r))
    }
}
