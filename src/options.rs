use std::time::Duration;

/// Whether an assistant has to say which revision it read before changing something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevisionCheck {
    /// Not offered.
    Off,
    /// Checked when it is sent.
    Optional,
    /// Refused without it.
    Required,
}
/// What the history keeps of each change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum History {
    /// Nothing.
    Off,
    /// Who, what, when and the names of the fields.
    Fields,
    /// Also the arguments and the values, except secrets.
    Values,
}
/// What one assistant may do. It only narrows what the class of each action allows.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Access {
    /// Everything.
    All,
    /// Only actions that read.
    ReadOnly,
    /// Only these actions.
    Only(Vec<String>),
    /// Nothing.
    Nothing,
}
type AccessRule = Box<dyn Fn(Option<&str>) -> Access + Send + Sync>;

/// Every setting and its default. The defaults are careful; all of them can be changed.
pub struct Options {
    pub(crate) read_only: bool,
    pub(crate) revision: RevisionCheck,
    pub(crate) undo: usize,
    pub(crate) max_requests: usize,
    pub(crate) max_reason: usize,
    pub(crate) permission_lasts: Duration,
    pub(crate) history: History,
    pub(crate) activity: usize,
    pub(crate) max_text: usize,
    pub(crate) max_message: usize,
    pub(crate) access: AccessRule,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            read_only: false,
            revision: RevisionCheck::Optional,
            undo: 30,
            max_requests: 10,
            max_reason: 200,
            permission_lasts: Duration::from_secs(600),
            history: History::Fields,
            activity: 20,
            max_text: 4096,
            max_message: 1 << 20,
            access: Box::new(|_| Access::All),
        }
    }
}
impl Options {
    /// The defaults.
    pub fn new() -> Self {
        Self::default()
    }
    /// Refuses every change. Default: no.
    pub fn read_only(mut self, yes: bool) -> Self {
        self.read_only = yes;
        self
    }
    /// Default: [`RevisionCheck::Optional`].
    pub fn revision(mut self, check: RevisionCheck) -> Self {
        self.revision = check;
        self
    }
    /// How many changes can be undone. They are kept on disk with their values, except secrets.
    /// Zero turns undo off. Default: 30.
    pub fn undo(mut self, keep: usize) -> Self {
        self.undo = keep;
        self
    }
    /// How many questions can wait for the person. Default: 10.
    pub fn max_requests(mut self, n: usize) -> Self {
        self.max_requests = n;
        self
    }
    /// Letters shown of the reason an assistant gives. Default: 200.
    pub fn max_reason(mut self, letters: usize) -> Self {
        self.max_reason = letters;
        self
    }
    /// How long an accepted request can wait to be used. It is used once. Default: 10 minutes.
    pub fn permission_lasts(mut self, time: Duration) -> Self {
        self.permission_lasts = time;
        self
    }
    /// Default: [`History::Fields`].
    pub fn history(mut self, keep: History) -> Self {
        self.history = keep;
        self
    }
    /// How many entries the activity list shows. It never holds arguments or values. Zero turns it
    /// off. Default: 20.
    pub fn activity(mut self, keep: usize) -> Self {
        self.activity = keep;
        self
    }
    /// Longest text argument, in letters, unless the argument sets its own. Default: 4096.
    pub fn max_text(mut self, letters: usize) -> Self {
        self.max_text = letters;
        self
    }
    /// Longest MCP message, in bytes. Default: 1 MiB.
    pub fn max_message(mut self, bytes: usize) -> Self {
        self.max_message = bytes;
        self
    }
    /// Different limits for each assistant, by the name it gives, or `None` if it gives none.
    /// That name is not checked: this keeps things tidy, it does not protect. Default: all the same.
    pub fn access(mut self, rule: impl Fn(Option<&str>) -> Access + Send + Sync + 'static) -> Self {
        self.access = Box::new(rule);
        self
    }
}
