//! The error that every part of the library returns. Assistants and apps decide by its code, so an existing
//! code must keep its name and its meaning.

use std::{borrow::Cow, fmt};

/// Why something was not done. An assistant decides by `code`; `message` is for reading.
///
/// Codes used by this crate: `unknown_action`, `unknown_argument`, `missing_argument`,
/// `invalid_argument`, `person_only`, `read_only_connection`, `not_allowed`, `revision_changed`,
/// `revision_needed`, `no_revision`, `busy`, `needs_person`, `rejected_by_person`, `window_closed`,
/// `window_open`, `too_many_requests`, `stale_request`, `too_soon`, `blocked`, `no_such_block`, `too_many_blocks`, `cannot_ask`, `not_answered`, `cannot_undo`, `cannot_save`, `nothing_to_undo`,
/// `changed_since`, `holds_secret`, `other_version`, `invalid_setup`, `bad_file` and `io_error`. With the data in
/// memory, also `window_not_answering`, `window_cut`, `still_running`, `no_such_call`,
/// `not_known`, `action_failed` and `secret_not_carried`. From [`Console`](crate::Console),
/// `no_person`, `unknown_command`, `which_one` and `not_used`. Add your own.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Fail {
    /// Stable and short, such as `needs_person`.
    pub code: Cow<'static, str>,
    /// One or two sentences.
    pub message: String,
}

impl Fail {
    /// A failure with a code of your own.
    pub fn new(code: impl Into<Cow<'static, str>>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}
impl fmt::Display for Fail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for Fail {}
impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Self {
        Self::new("io_error", e.to_string())
    }
}
