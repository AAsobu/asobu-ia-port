//! The settings of a port and the values they have if the app says nothing. Changing one of those values
//! changes how existing apps behave.

use crate::Caller;
use std::time::Duration;

/// Whether an assistant has to say which revision it read before changing something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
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
#[non_exhaustive]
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
    /// Only these actions, and the included `help`, `status`, `wait` and `result`.
    Only(Vec<String>),
    /// Nothing.
    Nothing,
}
/// How often somebody who follows the app hears from it. See [`Options::follow`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Follow {
    pub(crate) on: bool,
    pub(crate) check: Duration,
    pub(crate) data: Duration,
    pub(crate) alive: Duration,
    pub(crate) longest: Duration,
}
impl Default for Follow {
    fn default() -> Self {
        Self {
            on: true,
            check: Duration::from_secs(1),
            data: Duration::from_secs(10),
            alive: Duration::from_secs(60),
            longest: Duration::from_secs(3600),
        }
    }
}
impl Follow {
    /// The defaults.
    pub fn new() -> Self {
        Self::default()
    }
    /// Offers neither `follow` nor `wait`.
    pub fn off() -> Self {
        Self {
            on: false,
            ..Self::default()
        }
    }
    /// How often it looks for changes, at least 10 milliseconds. A change is told as soon as it is
    /// seen. Default: 1 second.
    pub fn check(mut self, time: Duration) -> Self {
        self.check = time.max(Duration::from_millis(10));
        self
    }
    /// When only the quiet data changes, how often it is told. Default: 10 seconds.
    pub fn data(mut self, time: Duration) -> Self {
        self.data = time;
        self
    }
    /// How long it can be silent before saying that it is still there. Default: 1 minute.
    pub fn alive(mut self, time: Duration) -> Self {
        self.alive = time;
        self
    }
    /// How long `follow` lasts at most. Default: 1 hour.
    pub fn longest(mut self, time: Duration) -> Self {
        self.longest = time;
        self
    }
}
type AccessRule = Box<dyn Fn(&Caller) -> Access + Send + Sync>;

/// Every setting and its default. The defaults are careful; all of them can be changed.
pub struct Options {
    pub(crate) read_only: bool,
    pub(crate) revision: RevisionCheck,
    pub(crate) undo: usize,
    pub(crate) max_requests: usize,
    pub(crate) max_reason: usize,
    pub(crate) permission_lasts: Duration,
    pub(crate) yes_after: Duration,
    pub(crate) yes_in_chat: bool,
    pub(crate) history: History,
    pub(crate) activity: usize,
    pub(crate) max_text: usize,
    pub(crate) max_message: usize,
    pub(crate) follow: Follow,
    pub(crate) window_answers: Duration,
    pub(crate) call_lasts: Duration,
    pub(crate) secrets_in_calls: bool,
    pub(crate) access: AccessRule,
    pub(crate) words: Vec<(String, String)>,
    pub(crate) start: [String; 2],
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
            yes_after: Duration::from_millis(800),
            yes_in_chat: false,
            history: History::Fields,
            activity: 20,
            max_text: 4096,
            max_message: 1 << 20,
            follow: Follow::default(),
            window_answers: Duration::from_secs(5),
            call_lasts: Duration::from_secs(45),
            secrets_in_calls: false,
            access: Box::new(|_| Access::All),
            words: Vec::new(),
            start: ["ai".into(), "mcp".into()],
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
    /// How many changes can be undone. They are kept with their values, except secrets: on disk, or in the
    /// window's memory if your data is there.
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
    /// How long an accepted request can wait to be used. It is used once. In the chat, how long a question
    /// waits for its yes, and how long a no is remembered. Default: 10 minutes.
    pub fn permission_lasts(mut self, time: Duration) -> Self {
        self.permission_lasts = time;
        self
    }
    /// A yes counts only when the requests on the screen have been the same for this long, also since
    /// the last answer. So the second click of a double click never accepts the next one, unread.
    /// Before that, [`Desk::accept`](crate::Desk::accept) fails with `too_soon`. A no always counts.
    /// Default: 800 milliseconds. Zero takes this protection away: it is only for tests.
    pub fn yes_after(mut self, time: Duration) -> Self {
        self.yes_after = time;
        self
    }
    /// While no window or console of the app is open, an MCP program that knows how can ask the person in
    /// the chat. A yes is good for that one call. Default: no.
    ///
    /// The yes is then whatever that program says. Anything that can start programs on this computer,
    /// also an assistant with a command line, can start your app, pass for a chat and answer yes, and a
    /// chat can be set up to answer by itself. So this avoids mistakes; it does not protect. Keep what
    /// cannot be taken back in [`person_only`](crate::person_only) or
    /// [`Request::only_in_app`](crate::Request::only_in_app). See `docs/chat.md`.
    pub fn yes_in_chat(mut self, yes: bool) -> Self {
        self.yes_in_chat = yes;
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
    /// Longest MCP message, or object for `--json -`, in bytes. Default: 1 MiB.
    pub fn max_message(mut self, bytes: usize) -> Self {
        self.max_message = bytes;
        self
    }
    /// Following the app while it changes. Default: on, see [`Follow`].
    pub fn follow(mut self, times: Follow) -> Self {
        self.follow = times;
        self
    }
    /// Only for apps that keep their data in memory: how long a call waits for the window to start it.
    /// After that it is taken back, and nothing was done. Default: 5 seconds.
    pub fn window_answers(mut self, time: Duration) -> Self {
        self.window_answers = time;
        self
    }
    /// Only for apps that keep their data in memory: how long to wait for an action that has started.
    /// After that the assistant is told how to ask for the answer later. Many clients give up after a
    /// minute. Default: 45 seconds.
    pub fn call_lasts(mut self, time: Duration) -> Self {
        self.call_lasts = time;
        self
    }
    /// Only for apps that keep their data in memory: lets secret arguments go through a file, for an
    /// instant, on their way to the window. Default: no, they are refused.
    pub fn secrets_in_calls(mut self, yes: bool) -> Self {
        self.secrets_in_calls = yes;
        self
    }
    /// Different limits for each assistant, by the name it gives or by how it calls:
    /// `.access(|who| if who.name() == Some("reader") { Access::ReadOnly } else { Access::All })`.
    /// It only takes away: a read-only connection stays so, and what needs the person still does.
    /// The name is not checked, and an assistant may be able to call in another way: this keeps things
    /// tidy, it does not protect. `help` and the list of tools of MCP also show the actions that it does
    /// not let use: they are refused when called. Default: all the same.
    pub fn access(mut self, rule: impl Fn(&Caller) -> Access + Send + Sync + 'static) -> Self {
        self.access = Box::new(rule);
        self
    }
    /// Other words for what the port says: `.words([("undo", "revert"), ("needs_person", "ask_user")])`.
    /// Each pair is a word of the port and yours. It can be the name of an action that comes included,
    /// or `follow`; one of its arguments; a key of an answer; or the code of a failure. It changes
    /// everywhere it means something, for the command line, MCP and the data of included actions. The
    /// keys of MCP itself and what your actions return stay as they are.
    ///
    /// In Rust, [`Port::call`](crate::Port::call) takes the new names of actions and arguments and
    /// returns that same data, and requests, history and activity show those names. Codes do not change
    /// there: a [`Fail`](crate::Fail) and the lists keep the ones of the port. If a failure of yours uses
    /// one of those codes, the assistant gets your word for it too.
    ///
    /// Values are not words: `event`, `class`, `phase` and `warning` say the same as always.
    ///
    /// It only changes words: what an action may do stays the same. In `Access::Only`, an included
    /// action answers to both names; if two of them swap names, or the old one is now an action of
    /// yours, only to the one that cannot be confused.
    ///
    /// Building the port fails if a word is not one of the port's, or if two things would have the
    /// same name, also with an action or an argument of yours. A later version can add words: if yours is
    /// one of them, building fails until you choose another. The changelog lists them. Default: none.
    pub fn words<A: Into<String>, B: Into<String>>(
        mut self,
        list: impl IntoIterator<Item = (A, B)>,
    ) -> Self {
        let list = list.into_iter().map(|(old, new)| (old.into(), new.into()));
        self.words.extend(list);
        self
    }
    /// The first argument that [`Port::run_from_args`](crate::Port::run_from_args) looks for, if your app
    /// already uses `ai` or `mcp` for something else: `.start_words("robot", "robot-mcp")`. The usual ones
    /// are then free for your app, and `help` tells assistants the new one. Building the port fails if
    /// they are equal or not good as a word. It changes nothing about what may be done.
    /// Default: `ai` and `mcp`.
    pub fn start_words(mut self, ai: impl Into<String>, mcp: impl Into<String>) -> Self {
        self.start = [ai.into(), mcp.into()];
        self
    }
}
