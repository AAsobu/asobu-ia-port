//! How an app declares its actions: their kind, their arguments and the code they run. Here are also the
//! actions that come included, and [`Call`], which is what that code receives. Both ways in, the command
//! line and MCP, have their arguments checked by `Action::check`.

use crate::{
    Answer, Fail, Options, Request, RevisionCheck,
    follow::{WAIT_DEFAULT, WAIT_MAX},
    requests::Gate,
};
use serde_json::{Map, Value, json};

pub(crate) type ReadFn<S> = dyn Fn(&S, &Call<'_>) -> Result<Value, Fail> + Send + Sync;
pub(crate) type ChangeFn<S> = dyn Fn(&mut S, &Call<'_>) -> Result<Value, Fail> + Send + Sync;
pub(crate) type AskFn<S> = dyn Fn(&S, &Call<'_>) -> Result<Request, Fail> + Send + Sync;

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Text,
    Integer,
    Number,
    Flag,
    Choice(Vec<String>),
    Texts,
    /// The port's own: a number or a text.
    Revision,
}

/// One argument of an action. Anything that does not fit is refused before your code runs.
#[derive(Debug, Clone)]
pub struct Arg {
    pub(crate) name: String,
    help: String,
    kind: Kind,
    pub(crate) required: bool,
    pub(crate) secret: bool,
    min: Option<f64>,
    max: Option<f64>,
}
impl Arg {
    fn new(name: &str, kind: Kind) -> Self {
        Self {
            name: name.into(),
            help: String::new(),
            kind,
            required: false,
            secret: false,
            min: None,
            max: None,
        }
    }
    /// Text. `min` and `max` count letters.
    pub fn text(name: &str) -> Self {
        Self::new(name, Kind::Text)
    }
    /// A whole number.
    pub fn integer(name: &str) -> Self {
        Self::new(name, Kind::Integer)
    }
    /// Any number.
    pub fn number(name: &str) -> Self {
        Self::new(name, Kind::Number)
    }
    /// True or false.
    pub fn flag(name: &str) -> Self {
        Self::new(name, Kind::Flag)
    }
    /// One of these texts.
    pub fn choice(name: &str, options: &[&str]) -> Self {
        Self::new(
            name,
            Kind::Choice(options.iter().map(|s| s.to_string()).collect()),
        )
    }
    /// A list of texts. `min` and `max` count them.
    pub fn texts(name: &str) -> Self {
        Self::new(name, Kind::Texts)
    }
    pub(crate) fn revision(name: &str, required: bool) -> Self {
        let a = Self::new(name, Kind::Revision)
            .help("The revision you last read. The change is refused if the state changed since.");
        Self { required, ..a }
    }
    /// Tells the assistant what it is for.
    pub fn help(mut self, text: &str) -> Self {
        self.help = text.into();
        self
    }
    /// It has to be there.
    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }
    /// Its value is not shown in requests, and the port keeps it out of its own files, unless you
    /// set [`Options::secrets_in_calls`]. If your state stores it, mark that field too, with
    /// [`Saved::secret`](crate::Saved::secret): this only covers the call that sends it. On the command
    /// line, other programs of the same user can see it: use MCP for secrets.
    pub fn secret(mut self) -> Self {
        self.secret = true;
        self
    }
    /// The least allowed.
    pub fn min(mut self, n: impl Into<f64>) -> Self {
        self.min = Some(n.into());
        self
    }
    /// The most allowed.
    pub fn max(mut self, n: impl Into<f64>) -> Self {
        self.max = Some(n.into());
        self
    }

    fn check(&self, v: &Value, options: &Options) -> Result<(), String> {
        let short = |s: &str| s.chars().count() <= options.max_text;
        let (what, size) = match (&self.kind, v) {
            (Kind::Text, Value::String(s)) => {
                if self.max.is_none() && !short(s) {
                    return Err(format!("at most {} letters", options.max_text));
                }
                (" letters", s.chars().count() as f64)
            }
            (Kind::Integer, v) if v.is_i64() => ("", v.as_f64().unwrap_or_default()),
            (Kind::Number, Value::Number(n)) => ("", n.as_f64().unwrap_or_default()),
            (Kind::Flag, Value::Bool(_)) => return Ok(()),
            (Kind::Choice(l), Value::String(s)) if l.contains(s) => return Ok(()),
            (Kind::Texts, Value::Array(l)) if l.iter().all(|x| x.as_str().is_some_and(short)) => {
                (" items", l.len() as f64)
            }
            (Kind::Revision, Value::String(s)) if s.len() <= 256 => return Ok(()),
            (Kind::Revision, v) if v.is_u64() => return Ok(()),
            (Kind::Text, _) => return Err("a text".into()),
            (Kind::Integer, _) => return Err("a whole number".into()),
            (Kind::Number, _) => return Err("a number".into()),
            (Kind::Flag, _) => return Err("true or false".into()),
            (Kind::Choice(l), _) => return Err(format!("one of: {}", l.join(", "))),
            (Kind::Texts, _) => {
                return Err(format!(
                    "a list of texts of at most {} letters",
                    options.max_text
                ));
            }
            (Kind::Revision, _) => return Err("a revision that this app gave you".into()),
        };
        match (self.min, self.max) {
            (Some(m), _) if size < m => Err(format!("at least {m}{what}")),
            (_, Some(m)) if size > m => Err(format!("at most {m}{what}")),
            _ => Ok(()),
        }
    }

    /// From the command line, where everything is text. What does not fit stays as text, so that
    /// `check` explains it.
    pub(crate) fn parse(&self, text: &str, old: Option<Value>) -> Value {
        let same = || Value::from(text);
        match self.kind {
            Kind::Integer => text.parse::<i64>().map_or_else(|_| same(), Value::from),
            Kind::Number => text
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .map_or_else(same, Value::from),
            Kind::Flag => text.parse::<bool>().map_or_else(|_| same(), Value::from),
            Kind::Texts => {
                let mut l = match old {
                    Some(Value::Array(l)) => l,
                    _ => Vec::new(),
                };
                if !text.is_empty() {
                    l.push(same());
                }
                Value::Array(l)
            }
            Kind::Text | Kind::Choice(_) | Kind::Revision => same(),
        }
    }
    pub(crate) fn is_revision(&self) -> bool {
        self.kind == Kind::Revision
    }
    /// For a value that is in the code of the app.
    pub(crate) fn fits(&self, v: &Value) -> Result<(), String> {
        self.check(v, &Options::new())
            .map_err(|m| format!("`{}` has to be {m}.", self.name))
    }
    /// What a control of a panel has to know: the type, the limits, and the options if it has them.
    pub(crate) fn for_control(&self) -> (Value, Option<&[String]>) {
        let (kind, step, options) = match &self.kind {
            Kind::Integer => ("number", json!(1), None),
            Kind::Number => ("number", Value::Null, None),
            Kind::Flag => ("boolean", Value::Null, None),
            Kind::Choice(l) => ("string", Value::Null, Some(l.as_slice())),
            Kind::Text => ("string", Value::Null, None),
            Kind::Texts | Kind::Revision => ("other", Value::Null, None),
        };
        let about = json!({"type": kind, "step": step, "min": self.min, "max": self.max});
        (about, options)
    }
    pub(crate) fn repeats(&self) -> bool {
        self.kind == Kind::Texts
    }

    fn schema(&self, options: &Options) -> Value {
        let (mut v, limits) = match &self.kind {
            Kind::Text => (
                json!({"type": "string", "maxLength": options.max_text}),
                Some(("minLength", "maxLength")),
            ),
            Kind::Integer => (json!({"type": "integer"}), Some(("minimum", "maximum"))),
            Kind::Number => (json!({"type": "number"}), Some(("minimum", "maximum"))),
            Kind::Flag => (json!({"type": "boolean"}), None),
            Kind::Choice(l) => (json!({"type": "string", "enum": l}), None),
            Kind::Texts => (
                json!({"type": "array", "items": {"type": "string", "maxLength": options.max_text}}),
                Some(("minItems", "maxItems")),
            ),
            Kind::Revision => (json!({"type": ["string", "integer"]}), None),
        };
        if let Some((min, max)) = limits {
            // Counts have to be whole numbers in a schema.
            let n = |n: f64| {
                if n.fract() == 0.0 && n.abs() < 9e15 {
                    json!(n as i64)
                } else {
                    json!(n)
                }
            };
            if let Some(m) = self.min {
                v[min] = n(m);
            }
            if let Some(m) = self.max {
                v[max] = n(m);
            }
        }
        if !self.help.is_empty() {
            v["description"] = self.help.as_str().into();
        }
        v
    }
}

/// What your code receives: the arguments, already checked, and a way to ask the person.
pub struct Call<'a> {
    pub(crate) args: &'a Map<String, Value>,
    pub(crate) by: &'a str,
    pub(crate) person: bool,
    pub(crate) gate: Option<&'a Gate<'a>>,
}
impl Call<'_> {
    /// The value, if it was sent.
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.args.get(name)
    }
    /// All that was sent, already checked, to hand it over to code that you already have. The port's own
    /// `revision` and `reason` are not in it. The secret ones are.
    pub fn args(&self) -> &Map<String, Value> {
        self.args
    }
    fn need(&self, name: &str) -> Result<&Value, Fail> {
        self.get(name).ok_or_else(|| missing(name))
    }
    /// A text or a choice. It fails with `missing_argument` if it was not sent.
    pub fn text(&self, name: &str) -> Result<&str, Fail> {
        self.need(name)?.as_str().ok_or_else(|| missing(name))
    }
    /// A whole number. It fails with `missing_argument` if it was not sent.
    pub fn integer(&self, name: &str) -> Result<i64, Fail> {
        self.need(name)?.as_i64().ok_or_else(|| missing(name))
    }
    /// A number. It fails with `missing_argument` if it was not sent.
    pub fn number(&self, name: &str) -> Result<f64, Fail> {
        self.need(name)?.as_f64().ok_or_else(|| missing(name))
    }
    /// True only if it was sent as true.
    pub fn flag(&self, name: &str) -> bool {
        self.get(name).and_then(Value::as_bool).unwrap_or(false)
    }
    /// A list of texts, empty if it was not sent.
    pub fn texts(&self, name: &str) -> Vec<&str> {
        self.get(name)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect()
    }
    /// The name the assistant gives. Not checked.
    pub fn by(&self) -> &str {
        self.by
    }
    /// Why, in the assistant's words, or empty. Nobody checked it: show it only as a quote. Invisible
    /// characters are already gone. In an action that reads it is empty.
    pub fn reason(&self) -> &str {
        self.gate.map_or("", |g| g.reason)
    }
    /// Whether the person is doing this, in the window.
    pub fn is_person(&self) -> bool {
        self.person
    }
    /// Asks the person in the middle of an action. Go on only with [`Answer::Accepted`], and ask
    /// before doing anything that cannot be taken back. The person is never asked about their own
    /// changes.
    pub fn request(&self, request: Request) -> Result<Answer, Fail> {
        match self.gate {
            _ if self.person => Ok(Answer::Accepted),
            Some(g) => g.request(request),
            None => Err(Fail::new(
                "invalid_setup",
                "An action that reads cannot ask the person.",
            )),
        }
    }
    /// Like [`request`](Call::request), but anything except a yes is already the right failure.
    pub fn need_yes(&self, request: Request) -> Result<(), Fail> {
        match self.request(request)? {
            Answer::Accepted => Ok(()),
            Answer::Pending => Err(Fail::new("needs_person", NEEDS_PERSON)),
            Answer::Rejected => Err(Fail::new(
                "rejected_by_person",
                "The person said no. Do not insist.",
            )),
        }
    }
}
/// How both texts of the port for `needs_person` start: the next one and the one of `Inner::to_wait`. `mcp.rs`
/// tells the port's requests from those of an app by it, so keep it in both.
pub(crate) const ASKED: &str = "Nothing was done. The person has to answer in the app's own window";
/// Where `wait` can wait, `Inner::to_wait` says it in another way.
pub(crate) const NEEDS_PERSON: &str = "Nothing was done. The person has to answer in the app's own window or console: a yes in this chat does not count. Tell them to go there, and call again with the same arguments once they have accepted.";
fn missing(name: &str) -> Fail {
    Fail::new("missing_argument", format!("Missing: {name}."))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Builtin {
    Help,
    Status,
    Requests,
    Changes,
    Undo,
    Wait,
    Result,
}
impl Builtin {
    pub const ALL: [Self; 7] = [
        Self::Help,
        Self::Status,
        Self::Requests,
        Self::Changes,
        Self::Undo,
        Self::Wait,
        Self::Result,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Help => "help",
            Self::Status => "status",
            Self::Requests => "requests",
            Self::Changes => "changes",
            Self::Undo => "undo",
            Self::Wait => "wait",
            Self::Result => "result",
        }
    }
}
pub(crate) enum Run<S> {
    Read(Box<ReadFn<S>>),
    Change(Box<ChangeFn<S>>),
    Ask(Box<AskFn<S>>, Box<ChangeFn<S>>),
    PersonOnly,
    Builtin(Builtin),
}

/// Something an assistant can do in your app. Made with [`read`], [`change`], [`ask`] or
/// [`person_only`]: there is no way to leave the class out.
pub struct Action<S> {
    pub(crate) base: Base,
    pub(crate) run: Run<S>,
}
impl<S> Action<S> {
    pub(crate) fn builtin(b: Builtin, options: &Options) -> Self {
        let word = |w| options.word(w);
        let text;
        let help = match b {
            Builtin::Help => "How this app works: its guide and every action.",
            Builtin::Status => "What the app is doing now, and whether it can be changed.",
            Builtin::Requests => "What is waiting for the person, and what they answered.",
            Builtin::Changes => {
                "Changes made by assistants that can still be undone, oldest first."
            }
            Builtin::Undo => {
                "Undoes the last change made by an assistant, or the one you name. It never touches a field that changed later."
            }
            Builtin::Result => {
                text = format!(
                    "The answer of a call that said `{}`. It can be read once.",
                    word("still_running")
                );
                &text
            }
            Builtin::Wait => {
                text = format!(
                    "Waits until something changes, by anyone, or the time is over. Use it to wait for the person instead of asking again and again: `{}` has what they said to your requests. They say it in the app's own window or console, not in the chat: tell them.",
                    word("answered")
                );
                &text
            }
        };
        let mut base = Base::new(word(b.name()), help);
        if b == Builtin::Result {
            base.args
                .push(Arg::text(word("id")).required().max(64).help(&format!(
                    "The one that came with `{}`.",
                    word("still_running")
                )));
        }
        if b == Builtin::Wait {
            base.args.push(
                Arg::integer(word("seconds"))
                    .min(1)
                    .max(WAIT_MAX)
                    .help(&format!("How long at most. Without it, {WAIT_DEFAULT}.")),
            );
            base.args
                .push(Arg::text(word("since")).max(64).help(&format!(
                    "The `{}` of the last `{}`, so that nothing in between is missed.",
                    word("mark"),
                    word("wait")
                )));
        }
        if b == Builtin::Undo {
            base.args.push(Arg::text(word("id")).max(64).help(&format!(
                "From `{}`. Without it, the last one.",
                word("changes")
            )));
        }
        Self {
            base,
            run: Run::Builtin(b),
        }
    }
    pub(crate) fn class(&self) -> &'static str {
        match self.run {
            Run::Builtin(Builtin::Undo) | Run::Change(_) => "change",
            Run::Read(_) | Run::Builtin(_) => "read",
            Run::Ask(..) => "ask",
            Run::PersonOnly => "person_only",
        }
    }
    /// Whether it may change something. A read-only connection refuses these.
    pub(crate) fn changes(&self) -> bool {
        matches!(self.class(), "change" | "ask")
    }
    pub(crate) fn schema(&self, options: &Options) -> Value {
        let list = &self.base.args;
        let properties: Map<String, Value> = list
            .iter()
            .map(|a| (a.name.clone(), a.schema(options)))
            .collect();
        let required: Vec<&str> = list
            .iter()
            .filter(|a| a.required)
            .map(|a| a.name.as_str())
            .collect();
        json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
    }
    /// Lets through only what was declared. A `null` counts as not sent, except for a revision: whoever
    /// sends one wants it checked, and without it the change would be done anyway. The same if it is
    /// an argument of the app.
    pub(crate) fn check(
        &self,
        args: Map<String, Value>,
        options: &Options,
    ) -> Result<Map<String, Value>, Fail> {
        let word = options.word("revision");
        let empty = args.get(word).is_some_and(Value::is_null);
        let args: Map<String, Value> = args.into_iter().filter(|(_, v)| !v.is_null()).collect();
        for name in args.keys() {
            if !self.base.args.iter().any(|a| a.name == *name) {
                let known: Vec<&str> = self.base.args.iter().map(|a| a.name.as_str()).collect();
                let known = if known.is_empty() {
                    "none".into()
                } else {
                    known.join(", ")
                };
                return Err(Fail::new(
                    "unknown_argument",
                    format!(
                        "`{}` has no argument `{}`. It takes: {known}.",
                        self.base.name,
                        crate::util::clip(name, 40)
                    ),
                ));
            }
        }
        if empty && self.base.args.iter().any(|a| a.name == word && !a.required) {
            return Err(Fail::new(
                "invalid_argument",
                format!("`{word}` is empty, and nothing was done. Send the one you last read."),
            ));
        }
        for a in &self.base.args {
            match args.get(&a.name) {
                Some(v) => a.check(v, options).map_err(|e| {
                    Fail::new("invalid_argument", format!("`{}` has to be {e}.", a.name))
                })?,
                None if a.required && a.kind == Kind::Revision => {
                    return Err(Fail::new(
                        "revision_needed",
                        format!("Read first, and send the `{}` you got.", a.name),
                    ));
                }
                None if a.required => return Err(missing(&a.name)),
                None => {}
            }
        }
        Ok(args)
    }
    /// The arguments without the values of the secret ones.
    pub(crate) fn shown(&self, args: &Map<String, Value>) -> Map<String, Value> {
        let secret = |name: &str| self.base.args.iter().any(|a| a.secret && a.name == name);
        args.iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    if secret(k) {
                        "(hidden)".into()
                    } else {
                        v.clone()
                    },
                )
            })
            .collect()
    }
    /// Mistakes in the declaration, found when the app starts and not when an assistant calls.
    pub(crate) fn mistake(&self, options: &Options) -> Option<String> {
        let name = &self.base.name;
        let good = good_name;
        if !good(name) {
            return Some(format!(
                "`{name}`: a name takes 1 to 64 letters without accents, digits, `_`, `-` or `.`."
            ));
        }
        for (i, a) in self.base.args.iter().enumerate() {
            if !good(&a.name) || a.name.starts_with('-') {
                return Some(format!(
                    "`{name}`: `{}` is not a good name for an argument.",
                    a.name
                ));
            }
            // Without its check, the port has no `revision`, and the app can have one.
            let checked = options.revision != RevisionCheck::Off;
            if a.name == options.word("reason") || checked && a.name == options.word("revision") {
                return Some(format!("`{name}`: the port already uses `{}`.", a.name));
            }
            if self.base.args[..i].iter().any(|b| b.name == a.name) {
                return Some(format!("`{name}`: `{}` is there twice.", a.name));
            }
            if matches!(&a.kind, Kind::Choice(l) if l.is_empty())
                || matches!((a.min, a.max), (Some(x), Some(y)) if x > y)
            {
                return Some(format!("`{name}`: nothing would fit in `{}`.", a.name));
            }
        }
        None
    }
}

pub(crate) fn good_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
}

pub(crate) struct Base {
    pub name: String,
    pub help: String,
    pub args: Vec<Arg>,
    pub outside: bool,
    pub destructive: Option<bool>,
}
impl Base {
    fn new(name: &str, help: &str) -> Self {
        Self {
            name: name.into(),
            help: help.into(),
            args: Vec::new(),
            outside: false,
            destructive: None,
        }
    }
}

/// An action that only reads. See [`read`].
pub struct Read(Base);
/// An action that changes something. See [`change`].
pub struct Change(Base);
/// An action that waits for the person. See [`ask`].
pub struct Ask(Base);
/// An [`Ask`] that already says what to show the person.
pub struct Asked<S>(Base, Box<AskFn<S>>);

/// Only reads. Your code gets `&S`, so it cannot change the state by accident.
pub fn read(name: &str, help: &str) -> Read {
    Read(Base::new(name, help))
}
/// Changes the state without asking. The port locks, reads again, runs your code, saves, and goes
/// back if anything fails.
pub fn change(name: &str, help: &str) -> Change {
    Change(Base::new(name, help))
}
/// Like [`change`], but your code does not run until the person accepts it.
pub fn ask(name: &str, help: &str) -> Ask {
    Ask(Base::new(name, help))
}
/// Never runs. It is announced so that the assistant can tell the person to do it.
pub fn person_only<S>(name: &str, help: &str) -> Action<S> {
    Action {
        base: Base::new(name, help),
        run: Run::PersonOnly,
    }
}

impl Read {
    /// Adds an argument.
    pub fn arg(mut self, a: Arg) -> Self {
        self.0.args.push(a);
        self
    }
    /// Your code.
    pub fn run<S>(
        self,
        f: impl Fn(&S, &Call<'_>) -> Result<Value, Fail> + Send + Sync + 'static,
    ) -> Action<S> {
        Action {
            base: self.0,
            run: Run::Read(Box::new(f)),
        }
    }
}
macro_rules! changing {
    ($t:ty) => {
        impl $t {
            /// Adds an argument.
            pub fn arg(mut self, a: Arg) -> Self {
                self.0.args.push(a);
                self
            }
            /// It does something outside the saved state, such as opening a program. The state is
            /// not saved, changes to it are dropped, and it cannot be undone. It can ask the person only
            /// once.
            pub fn outside_state(mut self) -> Self {
                self.0.outside = true;
                self
            }
            /// A hint for MCP clients. Without it, they assume that it may destroy something.
            pub fn destructive(mut self, yes: bool) -> Self {
                self.0.destructive = Some(yes);
                self
            }
        }
    };
}
changing!(Change);
changing!(Ask);
impl Change {
    /// Your code.
    pub fn run<S>(
        self,
        f: impl Fn(&mut S, &Call<'_>) -> Result<Value, Fail> + Send + Sync + 'static,
    ) -> Action<S> {
        Action {
            base: self.0,
            run: Run::Change(Box::new(f)),
        }
    }
}
/// What [`Ask::request`] can return: a [`Request`], or a `Result` with one.
pub trait IntoRequest {
    /// The request, or why it cannot be asked.
    fn into_request(self) -> Result<Request, Fail>;
}
impl IntoRequest for Request {
    fn into_request(self) -> Result<Request, Fail> {
        Ok(self)
    }
}
impl IntoRequest for Result<Request, Fail> {
    fn into_request(self) -> Result<Request, Fail> {
        self
    }
}
impl Ask {
    /// What the person will see, besides the name of the action and its arguments. If it is
    /// different when the assistant calls again, the person is asked again.
    ///
    /// It can return a [`Request`], or a `Result` to refuse what cannot be done, such as a name that
    /// does not exist: then the assistant gets the failure and the person is never asked. It is
    /// checked again after a yes. A failure then does not use up a yes given in the window; one given in the
    /// chat is only for that call.
    pub fn request<S, R: IntoRequest>(
        self,
        f: impl Fn(&S, &Call<'_>) -> R + Send + Sync + 'static,
    ) -> Asked<S> {
        Asked(self.0, Box::new(move |s, c| f(s, c).into_request()))
    }
    /// Your code. A yes lets one change through. If this returns a failure, a yes given in the window is
    /// not used up, except with `outside_state`.
    pub fn run<S>(
        self,
        f: impl Fn(&mut S, &Call<'_>) -> Result<Value, Fail> + Send + Sync + 'static,
    ) -> Action<S> {
        let help = self.0.help.clone();
        self.request(move |_: &S, _| Request::new(help.clone()))
            .run(f)
    }
}
impl<S> Asked<S> {
    /// Your code. A yes lets one change through. If this returns a failure, a yes given in the window is
    /// not used up, except with `outside_state`.
    pub fn run(
        self,
        f: impl Fn(&mut S, &Call<'_>) -> Result<Value, Fail> + Send + Sync + 'static,
    ) -> Action<S> {
        Action {
            base: self.0,
            run: Run::Ask(self.1, Box::new(f)),
        }
    }
}
