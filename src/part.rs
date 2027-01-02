//! The pieces of a panel, for an author who does not write HTML. Here they only become a description, in JSON,
//! which `pieces.html` draws: that page is the same for every language. What can be known before there is any
//! data is checked here, when the port is built.

use crate::{
    Action, Fail, Panel, Port, State,
    action::{Arg, Builtin, Call, Run},
};
use serde_json::{Map, Value, json};

/// What the page says by itself. [`Panel::words`] changes it.
pub(crate) const WORDS: &[(&str, &str)] = &[
    ("send", "Send"),
    ("refresh", "Refresh"),
    ("again", "Try again"),
    ("saving", "Saving…"),
    ("reading", "Reading…"),
    (
        "waits",
        "Not done yet, it needs your yes. Answer in the app's own window or console:",
    ),
    (
        "read_only",
        "Here you can only look: this chat cannot change anything.",
    ),
    ("empty", "Nothing here."),
    ("more", "Show more"),
    ("other", "Other"),
    ("move_to", "Move to:"),
    ("no_data", "This is not in the data:"),
    ("bad_data", "This cannot be shown here:"),
    (
        "revision_changed",
        "It had changed, so nothing was done. Look at it again.",
    ),
    // These already come with a message. Empty: that one.
    ("no_answer", ""),
    // The chat answered, and not the app. Without it, the one of `no_answer`.
    ("chat_answered", ""),
    ("window_closed", ""),
    ("rejected_by_person", ""),
    ("stale_request", ""),
    ("not_known", ""),
];

/// A piece of a [`Panel`] made with [`Panel::parts`]. Experimental: it may change in a later version.
/// `docs/panel.md` shows them all.
///
/// - **A text shows data with braces:** `"{done} of {total}"`. With a dot, what is inside something:
///   `"{owner.name}"`. Inside a list, a table or a board, the names are those of each row.
/// - **A control is one of your actions and one of its arguments.** Its limits and options are those of the
///   argument. The other required arguments come from the data with the same name, or from
///   [`with`](Part::with).
#[derive(Debug, Clone)]
pub struct Part {
    kind: &'static str,
    /// Of the description.
    keys: Map<String, Value>,
    parts: Vec<Part>,
    columns: Vec<(String, Part)>,
    /// What was asked for and this kind does not have.
    wrong: Option<&'static str>,
}

const CONTROLS: [&str; 5] = ["button", "check", "choice", "slider", "field"];

impl Part {
    fn new(kind: &'static str) -> Self {
        Self {
            kind,
            keys: Map::new(),
            parts: Vec::new(),
            columns: Vec::new(),
            wrong: None,
        }
    }
    fn key(mut self, name: &str, v: impl Into<Value>) -> Self {
        self.keys.insert(name.into(), v.into());
        self
    }
    /// The same, but only for some kinds. In another one it is a mistake, and not something that is ignored.
    fn only(mut self, what: &'static str, kinds: &[&str], name: &str, v: impl Into<Value>) -> Self {
        if kinds.contains(&self.kind) {
            return self.key(name, v);
        }
        self.wrong.get_or_insert(what);
        self
    }
    fn inside(mut self, parts: impl IntoIterator<Item = Part>) -> Self {
        self.parts = parts.into_iter().collect();
        self
    }

    /// A line of text.
    pub fn text(text: &str) -> Self {
        Self::new("text").key("text", text)
    }
    /// The title of the panel.
    pub fn heading(text: &str) -> Self {
        Self::new("heading").key("text", text)
    }
    /// A big number, or a short text, with what it is under it.
    pub fn figure(text: &str, label: &str) -> Self {
        Self::new("figure").key("text", text).key("label", label)
    }
    /// How much of something there is. `of` is the name of a number in the data, of 100 unless
    /// [`max`](Part::max) or [`max_from`](Part::max_from) says another.
    pub fn bar(of: &str) -> Self {
        Self::new("bar").key("of", of).key("max", 100)
    }
    /// A chart that can be touched to see each value. `of` is a list in the data; `x` and `y`, the names in each
    /// row of what goes under it and of the number.
    pub fn chart(of: &str, x: &str, y: &str) -> Self {
        Self::new("chart").key("of", of).key("x", x).key("y", y)
    }

    /// Parts side by side, while they fit.
    pub fn row(parts: impl IntoIterator<Item = Part>) -> Self {
        Self::new("row").inside(parts)
    }
    /// Parts under a title.
    pub fn section(label: &str, parts: impl IntoIterator<Item = Part>) -> Self {
        Self::new("section").key("label", label).inside(parts)
    }
    /// The same parts for each row of `of`, a list in the data.
    pub fn list(of: &str, parts: impl IntoIterator<Item = Part>) -> Self {
        Self::new("list").key("of", of).inside(parts)
    }
    /// A table of `of`, a list in the data. Give it each [`column`](Part::column). The person can sort it.
    pub fn table(of: &str) -> Self {
        Self::new("table").key("of", of)
    }
    /// Cards in columns. `of` is a list in the data, `by` is the name in each row of its column, and `parts` are
    /// what each card has. Name the columns with [`option`](Part::option).
    pub fn board(of: &str, by: &str, parts: impl IntoIterator<Item = Part>) -> Self {
        Self::new("board").key("of", of).key("by", by).inside(parts)
    }

    fn control(kind: &'static str, action: &str, arg: &str) -> Self {
        Self::new(kind)
            .key("do", action)
            .key("arg", arg)
            .key("label", arg)
    }
    /// Uses an action, for example `undo`.
    pub fn button(action: &str, label: &str) -> Self {
        Self::new("button").key("do", action).key("label", label)
    }
    /// A box to tick, for an argument that is true or false. Like the others, it shows the data with the name of
    /// the argument, unless [`value_from`](Part::value_from) says another.
    pub fn check(action: &str, arg: &str) -> Self {
        Self::control("check", action, arg)
    }
    /// One of several, for an argument with options. With the action that the panel shows, it reads again:
    /// for example, with another period.
    pub fn choice(action: &str, arg: &str) -> Self {
        Self::control("choice", action, arg)
    }
    /// To drag, for a number with a least and a most.
    pub fn slider(action: &str, arg: &str) -> Self {
        Self::control("slider", action, arg)
    }
    /// To write in, for an argument that is a text. It is empty, unless [`value_from`](Part::value_from) says where
    /// the text to change is.
    pub fn field(action: &str, arg: &str) -> Self {
        Self::control("field", action, arg)
    }

    /// What it is, for the person. It can have data.
    pub fn label(self, text: &str) -> Self {
        let kinds = [&CONTROLS[..], &["bar", "chart"]].concat();
        self.only("label", &kinds, "label", text)
    }
    /// Smaller and softer.
    pub fn dim(self) -> Self {
        self.only("dim", &["text"], "dim", true)
    }
    /// The number that fills a bar.
    pub fn max(self, n: impl Into<f64>) -> Self {
        self.only("max", &["bar"], "max", n.into())
    }
    /// The name in the data of the number that fills a bar.
    pub fn max_from(self, name: &str) -> Self {
        self.only("max_from", &["bar"], "max_from", name)
    }
    /// Under this number, a bar has another colour and says `text`.
    pub fn low(self, under: impl Into<f64>, text: &str) -> Self {
        let v = json!({"under": under.into(), "text": text});
        self.only("low", &["bar"], "low", v)
    }
    /// With a bar for each value, and not a line.
    pub fn bars(self) -> Self {
        self.only("bars", &["chart"], "bars", true)
    }
    /// A column of a table, with one part for each row.
    pub fn column(mut self, title: &str, part: Part) -> Self {
        if self.kind == "table" {
            self.columns.push((title.into(), part));
        } else {
            self.wrong.get_or_insert("column");
        }
        self
    }
    /// How one option of a choice, or one column of a board, is called for the person, in this order. Without
    /// any, they are those of the argument.
    pub fn option(mut self, value: &str, label: &str) -> Self {
        let mut l = match self.keys.remove("options") {
            Some(Value::Array(l)) => l,
            _ => Vec::new(),
        };
        l.push(json!([value, label]));
        self.only("option", &["choice", "board"], "options", l)
    }
    /// Lets the person move the cards of a board: the action gets the column in its argument called as `by`.
    pub fn moves(self, action: &str) -> Self {
        self.only("moves", &["board"], "do", action)
    }
    /// Where in the data is what a control shows, if it is not called like the argument.
    pub fn value_from(self, name: &str) -> Self {
        self.only("value_from", &CONTROLS[1..], "from", name)
    }
    /// Another argument, always with this value.
    pub fn with(mut self, arg: &str, value: impl Into<Value>) -> Self {
        let mut m = match self.keys.remove("with") {
            Some(Value::Object(m)) => m,
            _ => Map::new(),
        };
        m.insert(arg.into(), value.into());
        let kinds = [&CONTROLS[..], &["board"]].concat();
        self.only("with", &kinds, "with", m)
    }

    fn word(&self, name: &str) -> &str {
        self.keys
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
    }
    fn children(&self) -> impl Iterator<Item = &Part> {
        self.parts.iter().chain(self.columns.iter().map(|c| &c.1))
    }
    /// The actions that it uses, and those of what is inside.
    pub(crate) fn uses(&self, l: &mut Vec<String>) {
        let name = self.word("do");
        if !name.is_empty() && !l.iter().any(|n| n == name) {
            l.push(name.into());
        }
        self.children().for_each(|p| p.uses(l));
    }

    /// The description, with what the actions say of their arguments. Or what is wrong in it.
    pub(crate) fn describe<S>(&self, shown: &str, actions: &[Action<S>]) -> Result<Value, String> {
        let kind = self.kind;
        if let Some(what) = self.wrong {
            return Err(format!("`{what}` is not for a `{kind}`."));
        }
        for k in ["text", "label"] {
            names(self.word(k))?;
        }
        for k in ["of", "x", "y", "by", "from", "max_from"] {
            if self.keys.contains_key(k) && !is_name(self.word(k)) {
                return Err(format!("`{}` is not a name of the data.", self.word(k)));
            }
        }
        let mut v = self.keys.clone();
        v.insert("part".into(), kind.into());
        if self.keys.contains_key("do") {
            self.describe_call(shown, actions, &mut v)
                .map_err(|m| format!("a `{kind}` of `{}`: {m}", self.word("do")))?;
        } else if kind == "board" && !v.contains_key("options") {
            return Err(
                "a `board` needs the names of its columns, or the action that moves the cards."
                    .into(),
            );
        }
        let all = |l: &[Part]| -> Result<Vec<Value>, String> {
            l.iter().map(|p| p.describe(shown, actions)).collect()
        };
        if matches!(kind, "row" | "section" | "list" | "board") {
            v.insert("parts".into(), all(&self.parts)?.into());
        }
        if kind == "table" {
            if self.columns.is_empty() {
                return Err("a `table` needs a column.".into());
            }
            let one = |(title, p): &(String, Part)| {
                p.describe(shown, actions)
                    .map(|p| json!({"title": title, "part": p}))
            };
            let l: Result<Vec<Value>, String> = self.columns.iter().map(one).collect();
            v.insert("columns".into(), l?.into());
        }
        Ok(v.into())
    }

    fn describe_call<S>(
        &self,
        shown: &str,
        actions: &[Action<S>],
        v: &mut Map<String, Value>,
    ) -> Result<(), String> {
        let name = self.word("do");
        let a = actions.iter().find(|a| a.base.name == name);
        let a = a.ok_or("there is no such action.")?;
        let again = name == shown;
        let good = match &a.run {
            Run::Read(_) => again && self.kind != "board",
            Run::Builtin(b) => *b == Builtin::Undo,
            Run::PersonOnly => false,
            Run::Change(_) | Run::Ask(..) => true,
        };
        if !good {
            return Err(
                "it has to change something, or be the action that the panel shows.".into(),
            );
        }
        let find = |n: &str| {
            let arg = a.base.args.iter().find(|a| a.name == n && !a.is_revision());
            match arg {
                None => Err(format!("it has no argument `{n}`.")),
                Some(a) if a.secret => Err(format!("`{n}` is secret, and a page has none.")),
                Some(a) => Ok(a),
            }
        };
        let with = v.get("with").and_then(Value::as_object);
        for (n, value) in with.into_iter().flatten() {
            find(n)?.fits(value)?;
        }
        let arg = match self.kind {
            "button" => "",
            "board" => self.word("by"),
            _ => self.word("arg"),
        };
        let needs: Vec<&str> = a
            .base
            .args
            .iter()
            .filter(|a| a.required && !a.is_revision() && a.name != arg)
            .map(|a| a.name.as_str())
            .filter(|n| with.is_none_or(|w| !w.contains_key(*n)))
            .collect();
        for n in &needs {
            find(n)?;
        }
        // Reading again keeps the arguments that it was read with.
        let needs = if again { Vec::new() } else { needs };
        let needs = json!(needs);
        if !arg.is_empty() {
            self.describe_arg(find(arg)?, v)?;
            v.insert("arg".into(), arg.into());
        }
        v.insert("needs".into(), needs);
        Ok(())
    }

    /// What the control has to know of its argument, and whether it is good for it.
    fn describe_arg(&self, arg: &Arg, v: &mut Map<String, Value>) -> Result<(), String> {
        let name = &arg.name;
        let (about, options) = arg.for_control();
        let wants = match self.kind {
            "check" => "boolean",
            "slider" => "number",
            _ => "string",
        };
        if about["type"] != wants {
            return Err(format!(
                "`{name}` is not an argument for a `{}`.",
                self.kind
            ));
        }
        if self.kind == "slider" && (about["min"].is_null() || about["max"].is_null()) {
            return Err(format!("`{name}` needs a `min` and a `max`."));
        }
        if matches!(self.kind, "choice" | "board") {
            match (v.get("options").and_then(Value::as_array), &options) {
                (Some(own), Some(l)) => {
                    let known = |o: &&Value| !l.iter().any(|x| o[0] == **x);
                    if let Some(o) = own.iter().find(known) {
                        return Err(format!("`{name}` has no option {}.", o[0]));
                    }
                }
                (None, Some(l)) => {
                    let l: Vec<Value> = l.iter().map(|o| json!([o, o])).collect();
                    v.insert("options".into(), l.into());
                }
                (Some(_), None) => {}
                (None, None) => return Err(format!("`{name}` has no options to choose from.")),
            }
        }
        for k in ["min", "max", "step"] {
            if matches!(self.kind, "slider" | "field") && !about[k].is_null() {
                v.insert(k.into(), about[k].clone());
            }
        }
        if !matches!(self.kind, "field" | "board") && !v.contains_key("from") {
            v.insert("from".into(), name.as_str().into());
        }
        Ok(())
    }
}

fn is_name(s: &str) -> bool {
    !s.is_empty() && !s.contains(['{', '}']) && s.split('.').all(|p| !p.is_empty())
}
/// The names between braces in a text.
fn names(text: &str) -> Result<Vec<&str>, String> {
    let wrong =
        || format!("\"{text}\": braces are only for a name of the data, as in \"{{name}}\".");
    let mut l = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(['{', '}']) {
        let (name, after) = rest[at..]
            .strip_prefix('{')
            .and_then(|r| r.split_once('}'))
            .ok_or_else(wrong)?;
        if !is_name(name) {
            return Err(wrong());
        }
        l.push(name);
        rest = after;
    }
    Ok(l)
}

/// The same as `pieces.html` does to find it: nothing there is a mistake, `null` is empty.
fn get<'a>(v: &'a Value, name: &str) -> Result<&'a Value, String> {
    name.split('.')
        .try_fold(v, |v, k| v.as_object()?.get(k))
        .ok_or_else(|| format!("there is no `{name}` in the data."))
}
fn is(v: &Value, name: &str, good: fn(&Value) -> bool, what: &str) -> Result<(), String> {
    let v = get(v, name)?;
    if v.is_null() || good(v) {
        return Ok(());
    }
    Err(format!("`{name}` is not {what}."))
}
fn rows<'a>(v: &'a Value, name: &str) -> Result<&'a [Value], String> {
    is(v, name, Value::is_array, "a list")?;
    Ok(get(v, name)?.as_array().map_or(&[], Vec::as_slice))
}
fn plain(v: &Value) -> bool {
    !v.is_object() && !v.is_array()
}
/// Whether the data has the arguments that the action of a part needs. A page rounds a longer number, and it would
/// be that of another row.
fn needs(p: &Value, data: &Value) -> Result<(), String> {
    const MOST: f64 = 9_007_199_254_740_991.0;
    let good = |v: &Value| v.as_f64().is_none_or(|n| n.abs() <= MOST);
    for n in p["needs"].as_array().into_iter().flatten() {
        let n = n.as_str().unwrap_or_default();
        is(data, n, good, "a number that a page can hold")?;
    }
    Ok(())
}
/// Whether the data has what one part shows. `p` is its description.
fn check(p: &Value, data: &Value) -> Result<(), String> {
    let word = |k: &str| p[k].as_str();
    for k in ["text", "label"] {
        for n in names(word(k).unwrap_or_default())? {
            is(data, n, plain, "something to write")?;
        }
    }
    let inside = p["parts"].as_array().into_iter().flatten();
    match word("part").unwrap_or_default() {
        "bar" => {
            is(
                data,
                word("of").unwrap_or_default(),
                Value::is_number,
                "a number",
            )?;
            if let Some(n) = word("max_from") {
                is(data, n, Value::is_number, "a number")?;
            }
        }
        "chart" => {
            for r in rows(data, word("of").unwrap_or_default())? {
                let x = word("x").unwrap_or_default();
                is(r, x, plain, "something to write")?;
                is(
                    r,
                    word("y").unwrap_or_default(),
                    Value::is_number,
                    "a number",
                )?;
            }
        }
        "list" | "table" | "board" => {
            let columns = p["columns"].as_array().into_iter().flatten();
            let inside: Vec<&Value> = inside.chain(columns.map(|c| &c["part"])).collect();
            for r in rows(data, word("of").unwrap_or_default())? {
                // What a board needs is in each card.
                if let Some(by) = word("by") {
                    get(r, by)?;
                    needs(p, r)?;
                }
                for p in &inside {
                    check(p, r)?;
                }
            }
        }
        "row" | "section" => {
            for p in inside {
                check(p, data)?;
            }
        }
        kind => {
            needs(p, data)?;
            if let Some(from) = word("from") {
                let (good, what): (fn(&Value) -> bool, _) = match kind {
                    "check" => (Value::is_boolean, "true or false"),
                    "slider" => (Value::is_number, "a number"),
                    _ => (Value::is_string, "a text"),
                };
                is(data, from, good, what)?;
            }
        }
    }
    Ok(())
}

impl<S: State + 'static> Port<S> {
    /// Whether the data has all that the panels made with [`Panel::parts`] show. For a test of your app: with an
    /// empty list, what its rows should have cannot be known. It uses the action of each panel without
    /// arguments, and changes nothing.
    pub fn check_panels(&self, app: &S) -> Result<(), Fail> {
        for p in &self.inner.panels {
            let Some(parts) = p.described() else { continue };
            let a = self.inner.actions.iter().find(|a| a.base.name == p.shown);
            let Some((a, Run::Read(read))) = a.map(|a| (a, &a.run)) else {
                continue;
            };
            let args = a.check(Map::new(), &self.inner.options)?;
            let data = read(
                app,
                &Call {
                    args: &args,
                    by: "",
                    person: false,
                    gate: None,
                },
            )?;
            for part in parts {
                check(part, &data).map_err(|m| {
                    Fail::new("invalid_setup", format!("The panel of `{}`: {m}", p.shown))
                })?;
            }
        }
        Ok(())
    }
}

impl Panel {
    /// A page made of parts, without writing HTML. `action` is one of your [`read`](crate::read) actions, as in
    /// [`Panel::new`]. The page can use the actions that its parts name, and no others.
    ///
    /// ```
    /// use asobu_ia_port::{Panel, Part};
    /// let panel = Panel::parts("list", [
    ///     Part::list("tasks", [Part::check("mark", "done").label("{title}")]),
    /// ]);
    /// ```
    pub fn parts(action: &str, parts: impl IntoIterator<Item = Part>) -> Self {
        let parts: Vec<Part> = parts.into_iter().collect();
        let mut can = Vec::new();
        parts.iter().for_each(|p| p.uses(&mut can));
        can.retain(|n| n != action);
        Self::made_of(action, can, parts)
    }
}
