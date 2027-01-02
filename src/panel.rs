//! A page of the app that some chats show (MCP Apps, `io.modelcontextprotocol/ui`). This file announces it,
//! hands it over with `panel.js` inside, and takes its calls. They go the same way as any other, with the same
//! limits, and a click is never a yes: `Inner::from_page` never lets them bring an answer given in the chat. A
//! chat's program that let a page use the tools of the assistant would get round that. `announce` tells it not to.

use crate::{
    Action, Caller, Fail, HistoryEntry, Port, State,
    action::{Builtin, Run},
    part::{Part, WORDS},
    port::{Done, Inner, NOT_ALLOWED},
};
use serde_json::{Map, Value, json};
use std::collections::VecDeque;

const SCRIPT: &str = include_str!("panel.js");
/// Draws the parts of a panel that has no page of its own.
const PIECES: &str = include_str!("pieces.html");
const PAGE_TYPE: &str = "text/html;profile=mcp-app";
const EXTENSION: &str = "io.modelcontextprotocol/ui";
/// Each action that the page can use has a twin with this before its name. The chat offers it to the page and
/// not to the assistant, so what comes through it is known not to be from the assistant, if the chat's
/// program keeps the rules. Nothing that matters may depend on that.
const TWIN: &str = "panel_";
/// With `TWIN` before it: what waits for the person.
const ASKED: &str = "asked";
const CLICK: &str = "click_id";
/// The `via` of what comes from a page.
pub(crate) const PANEL: &str = "panel";
/// For the assistant. It says what is known and no more: `via` depends on the chat's program.
pub(crate) const BY_PAGE: &str = "A change with `via`: `panel` came through the app's page in a chat, where the person can click. `by` is then the name of that chat's program. It was probably the person, but this is not proof: if it matters, ask them.";
pub(crate) const LAST_BY_PAGE: &str = "The last change in the history came through the app's page in a chat, where the person can click. It may not be what changed just now. It was probably the person, but this is not proof: if it matters, ask them.";
/// How many clicks are remembered, so that one that is repeated is not done twice.
const CLICKS: usize = 50;

/// A page of your app, for the chats that can show one. Add it with
/// [`Builder::panel`](crate::Builder::panel). Experimental: it may change in a later version.
/// `docs/panel.md` has all of it.
///
/// The page is yours. Before your own code runs it has `iaPort`, with which it gets the data and uses
/// your actions:
///
/// ```html
/// <ul id="list"></ul>
/// <script>
/// iaPort.start({
///   data: (d) => list.replaceChildren(...d.tasks.map((t) => {
///     const li = document.createElement("li");
///     li.textContent = t.title; // As text: an assistant can write it.
///     li.onclick = () => iaPort.call("mark", { number: t.number, done: true });
///     return li;
///   })),
/// });
/// </script>
/// ```
///
/// A click is never a yes: an [`ask`](crate::ask) action still waits for the person, in your window or
/// console.
#[derive(Debug, Clone)]
pub struct Panel {
    pub(crate) shown: String,
    pub(crate) can: Vec<String>,
    html: String,
    border: bool,
    parts: Vec<Part>,
    words: Map<String, Value>,
    /// `parts`, once the actions are known.
    described: Option<Vec<Value>>,
}
impl Panel {
    /// `action` is one of your [`read`](crate::read) actions. When an assistant uses it, the chat shows this
    /// page, and the page gets its data from the same action. It can load nothing from the internet.
    pub fn new(action: &str, html: impl Into<String>) -> Self {
        Self {
            shown: action.into(),
            can: Vec::new(),
            html: html.into(),
            border: true,
            parts: Vec::new(),
            words: Map::new(),
            described: None,
        }
    }
    pub(crate) fn made_of(action: &str, can: Vec<String>, parts: Vec<Part>) -> Self {
        let words = WORDS.iter().map(|(k, v)| ((*k).into(), (*v).into()));
        Self {
            can,
            parts,
            words: words.collect(),
            ..Self::new(action, PIECES)
        }
    }
    /// Says in another way, or in another language, what a page made with [`Panel::parts`] says by itself:
    /// `.words([("send", "Enviar"), ("refresh", "Actualizar")])`. `docs/panel.md` has the list.
    pub fn words<A: Into<String>, B: Into<String>>(
        mut self,
        list: impl IntoIterator<Item = (A, B)>,
    ) -> Self {
        let list = list.into_iter().map(|(k, v)| (k.into(), v.into().into()));
        self.words.extend(list);
        self
    }
    pub(crate) fn described(&self) -> Option<&[Value]> {
        self.described.as_deref()
    }
    /// Gives each part what its action says, and finds what is wrong in them.
    pub(crate) fn describe<S>(&mut self, actions: &[Action<S>]) -> Result<(), String> {
        let wrong = |m: String| format!("The panel of `{}`: {m}", self.shown);
        let known = |k: &String| !WORDS.iter().any(|w| w.0 == k);
        if let Some(k) = self.words.keys().find(|k| known(k)) {
            return Err(wrong(format!("it has no word `{k}`.")));
        }
        if self.html != PIECES {
            return Ok(());
        }
        let one = |p: &Part| p.describe(&self.shown, actions);
        let l: Result<Vec<Value>, String> = self.parts.iter().map(one).collect();
        self.described = Some(l.map_err(wrong)?);
        Ok(())
    }
    /// Another action that the page may use. Besides your own, `undo` and `changes`.
    pub fn can(mut self, action: &str) -> Self {
        self.can.push(action.into());
        self
    }
    /// Whether the chat draws a border around it. Default: yes.
    pub fn border(mut self, yes: bool) -> Self {
        self.border = yes;
        self
    }
    fn uses(&self) -> impl Iterator<Item = &str> {
        std::iter::once(&self.shown)
            .chain(&self.can)
            .map(String::as_str)
    }
}

/// What is wrong in the panels, if something is. `actions` has the included ones too.
pub(crate) fn mistake<S>(panels: &[Panel], actions: &[Action<S>]) -> Option<String> {
    let find = |n: &str| actions.iter().find(|a| a.base.name == n);
    for (i, p) in panels.iter().enumerate() {
        let shown = &p.shown;
        if !find(shown).is_some_and(|a| matches!(a.run, Run::Read(_))) {
            return Some(format!(
                "`{shown}` cannot have a panel: it has to be a `read` action of the app."
            ));
        }
        if panels[..i].iter().any(|q| q.shown == *shown) {
            return Some(format!("`{shown}` has two panels."));
        }
        for name in p.uses() {
            let good = find(name).is_some_and(|a| match a.run {
                Run::Builtin(b) => matches!(b, Builtin::Undo | Builtin::Changes),
                Run::PersonOnly => false,
                _ => true,
            });
            if !good {
                return Some(format!("The panel of `{shown}` cannot use `{name}`."));
            }
            let twin = format!("{TWIN}{name}");
            if twin.len() > 64 {
                return Some(format!("`{name}` is too long a name for a panel."));
            }
            if name == ASKED || find(&twin).is_some() || find(&format!("{TWIN}{ASKED}")).is_some() {
                return Some(format!("With a panel, the port uses `{twin}` itself."));
            }
            let args = &find(name)?.base.args;
            if args.iter().any(|a| a.name == CLICK) {
                return Some(format!("`{name}`: with a panel, the port uses `{CLICK}`."));
            }
        }
    }
    None
}

/// The clicks of one conversation: the number that the page gave, what it was and what was answered.
#[derive(Default)]
pub(crate) struct Clicks(VecDeque<(String, Value, Value)>);

impl<S: State + 'static> Inner<S> {
    /// The changes that were done, for `wait` to tell which came from a page. Empty without a panel or a
    /// history. What the app saves by itself is not here, nor what the person answers.
    pub(crate) fn done(&self) -> Vec<HistoryEntry> {
        if self.panels.is_empty() {
            return Vec::new();
        }
        let mut l = self.files.history(usize::MAX).unwrap_or_default();
        l.retain(|h| h.error.is_none());
        l
    }
    /// The actions that some page can use, each one once.
    fn page_actions(&self) -> Vec<&Action<S>> {
        let used = |a: &&Action<S>| {
            let mut l = self.panels.iter().flat_map(Panel::uses);
            l.any(|n| n == a.base.name)
        };
        self.actions.iter().filter(used).collect()
    }

    /// Adds to the list of tools what the chat's program needs to show the pages. Without a panel it stays as
    /// it is.
    pub(crate) fn announce(&self, tools: &mut Vec<Value>, read_only: bool) {
        if self.panels.is_empty() {
            return;
        }
        for t in tools.iter_mut() {
            // Without this, a page could use every action.
            let mut ui = json!({"visibility": ["model"]});
            if let Some(p) = self.panels.iter().find(|p| t["name"] == *p.shown) {
                ui["resourceUri"] = self.address(p).into();
            }
            t["_meta"] = json!({"ui": ui});
        }
        let only_page = json!({"ui": {"visibility": ["app"]}});
        for a in self.page_actions() {
            if read_only && a.changes() {
                continue;
            }
            let mut schema = a.schema(&self.options);
            let mut hints = json!({"readOnlyHint": !a.changes()});
            if a.changes() {
                schema["properties"][CLICK] = json!({"type": "string", "maxLength": 64});
                if let Some(d) = a.base.destructive {
                    hints["destructiveHint"] = d.into();
                }
            }
            tools.push(json!({
                "name": format!("{TWIN}{}", a.base.name),
                "description": format!("Only for the app's own panel. {}", a.base.help),
                "inputSchema": schema,
                "annotations": hints,
                "_meta": only_page,
            }));
        }
        if self.page_asks(read_only) {
            tools.push(json!({
                "name": format!("{TWIN}{ASKED}"),
                "description": "Only for the app's own panel. What is waiting for the person.",
                "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
                "annotations": {"readOnlyHint": true},
                "_meta": only_page,
            }));
        }
    }
    fn page_asks(&self, read_only: bool) -> bool {
        !read_only && self.page_actions().iter().any(|a| a.changes())
    }
    /// What to add to the capabilities.
    pub(crate) fn capabilities(&self) -> Value {
        if self.panels.is_empty() {
            return json!({"tools": {}});
        }
        json!({"tools": {}, "resources": {}, "extensions": {EXTENSION: {}}})
    }

    /// Letters that are good in an address. Another name with the same ones makes no difference: each
    /// app has its own conversation.
    fn address(&self, p: &Panel) -> String {
        let name: String = self
            .name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        format!("ui://{}/{}.html", name.to_ascii_lowercase(), p.shown)
    }
    /// `resources/list`, `resources/templates/list` and `resources/read`. `None`: it is not for the panels.
    /// `Some(None)`: there is no such page.
    pub(crate) fn resources(
        &self,
        method: &str,
        uri: Option<&str>,
        read_only: bool,
    ) -> Option<Option<Value>> {
        if self.panels.is_empty() {
            return None;
        }
        let about = |p: &Panel| json!({"uri": self.address(p), "name": p.shown, "mimeType": PAGE_TYPE, "_meta": {"ui": {"prefersBorder": p.border}}});
        match method {
            "resources/list" => {
                let l: Vec<Value> = self.panels.iter().map(about).collect();
                Some(Some(json!({"resources": l})))
            }
            "resources/templates/list" => Some(Some(json!({"resourceTemplates": []}))),
            "resources/read" => Some(
                self.panels
                    .iter()
                    .find(|p| uri == Some(&self.address(p)))
                    .map(|p| {
                        let mut v = about(p);
                        v["text"] = self.page(p, read_only).into();
                        json!({"contents": [v]})
                    }),
            ),
            _ => None,
        }
    }
    /// The page of the app, with `panel.js` before anything of its own runs.
    fn page(&self, p: &Panel, read_only: bool) -> String {
        let can: Map<String, Value> = self
            .page_actions()
            .iter()
            .filter(|a| p.uses().any(|n| n == a.base.name))
            .map(|a| (a.base.name.clone(), a.changes().into()))
            .collect();
        let revision = (self.options.revision != crate::RevisionCheck::Off)
            .then(|| self.options.word("revision"));
        let setup = json!({
            "name": self.name, "version": self.version, "shown": p.shown, "can": can,
            "revision": revision, "readOnly": read_only, "asks": self.page_asks(read_only),
            "chat": self.options.yes_in_chat && !S::in_memory(),
            "parts": p.described, "words": p.words,
        });
        // So that no name can close the script.
        let setup = setup.to_string().replace('<', "\\u003c");
        let script = SCRIPT.replacen("/*SETUP*/null", &setup, 1);
        let at = after_head(&p.html);
        format!(
            "{}<script>\n{script}</script>{}",
            &p.html[..at],
            &p.html[at..]
        )
    }

    /// What a page asked for, or `None` if it is not one of its tools.
    ///
    /// The name of the way in is `panel`, and there is no chat: with one, a page could answer the question
    /// that the port sends to the person.
    pub(crate) fn from_page(
        port: &Port<S>,
        app: &mut S,
        client: Option<&str>,
        read_only: bool,
        clicks: &mut Clicks,
        (name, args): &(&str, Map<String, Value>),
    ) -> Option<Value> {
        let i = &*port.inner;
        let name = name.strip_prefix(TWIN).filter(|_| !i.panels.is_empty())?;
        let who = Caller::new(client, PANEL).read_only(read_only);
        let mut args = args.clone();
        // A page can do no more than the assistant of the same conversation. Otherwise a limit for `mcp` would be
        // worth nothing with a chat's program that offers the twins to the assistant.
        let mcp = Caller::new(client, "mcp").read_only(read_only);
        let mut call = |a: &Action<S>, args| {
            if i.allowed(&mcp, a) {
                return port.call(app, &who, &a.base.name, args);
            }
            Err(Fail::new("not_allowed", NOT_ALLOWED))
        };
        if name == ASKED && i.page_asks(read_only) {
            let own = |a: &&Action<S>| matches!(a.run, Run::Builtin(Builtin::Requests));
            let r = match i.actions.iter().find(own) {
                Some(a) => call(a, Map::new()).map(|d| i.asked(d)),
                // An app that has its own in the place of the included one.
                None => Err(Fail::new("unknown_action", "This app has its own list.")),
            };
            return Some(Done::json(&r));
        }
        let a = *i.page_actions().iter().find(|a| a.base.name == name)?;
        let click = if a.changes() {
            args.remove(CLICK)
        } else {
            None
        };
        let Some(click) = click else {
            return Some(Done::json(&call(a, args)));
        };
        let Some(click) = click.as_str().filter(|c| (1..=64).contains(&c.len())) else {
            let e = Fail::new(
                "invalid_argument",
                format!("`{CLICK}` has to be a short text."),
            );
            return Some(Done::json(&Err(e)));
        };
        let what = json!([name, args]);
        if let Some((_, old, answer)) = clicks.0.iter().find(|c| c.0 == click) {
            // It arrived the first time, and what got lost was the answer.
            if *old == what {
                return Some(answer.clone());
            }
            let e = Fail::new(
                "invalid_argument",
                format!("That `{CLICK}` was for something else."),
            );
            return Some(Done::json(&Err(e)));
        }
        let answer = Done::json(&call(a, args));
        clicks.0.push_back((click.to_owned(), what, answer.clone()));
        if clicks.0.len() > CLICKS {
            clicks.0.pop_front();
        }
        Some(answer)
    }

    /// What the included `requests` said, with the port's own words whatever the app calls them.
    fn asked(&self, done: Done) -> Done {
        let word = |w| self.options.word(w);
        let one = |r: &Value| json!({"id": r[word("id")], "action": r[word("action")], "answer": r[word("answer")]});
        let l = done.data[word("requests")].as_array();
        let l: Vec<Value> = l.into_iter().flatten().map(one).collect();
        let data = json!({"window_open": done.data[word("window_open")], "requests": l});
        Done { data, ..done }
    }

    /// Whether a message can be answered while the assistant waits: it comes from a page, or is about one.
    pub(crate) fn for_page(&self, message: &Value) -> bool {
        match message["method"].as_str().unwrap_or_default() {
            "ping" | "resources/list" | "resources/templates/list" | "resources/read" => true,
            "tools/call" => message["params"]["name"]
                .as_str()
                .and_then(|n| n.strip_prefix(TWIN))
                .is_some_and(|n| {
                    n == ASKED || self.page_actions().iter().any(|a| a.base.name == n)
                }),
            _ => false,
        }
    }
}

/// Where the head of a page starts, or after its `doctype`, or the beginning. A page can be only a piece: the
/// browser puts the rest.
fn after_head(html: &str) -> usize {
    let low = html.to_ascii_lowercase();
    let end_of = |tag: &str| {
        let at = low.match_indices(tag).map(|(i, _)| i).find(|i| {
            let next = low[i + tag.len()..].chars().next();
            next.is_some_and(|c| c == '>' || c.is_whitespace())
        })?;
        low[at..].find('>').map(|n| at + n + 1)
    };
    end_of("<head")
        .or_else(|| end_of("<html"))
        .or_else(|| end_of("<!doctype"))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::after_head;

    #[test]
    fn the_script_goes_first() {
        for (html, before) in [
            (
                "<!doctype html><html><HEAD lang=en><title>",
                "<!doctype html><html><HEAD lang=en>",
            ),
            ("<!doctype html>\n<header>á</header>", "<!doctype html>"),
            ("<html lang=\"es\"><body>", "<html lang=\"es\">"),
            ("<p>á</p>", ""),
            ("", ""),
        ] {
            assert_eq!(&html[..after_head(html)], before);
        }
    }
}
