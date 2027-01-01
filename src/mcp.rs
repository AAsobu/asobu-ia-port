//! The local MCP server: reads JSON-RPC messages and writes their answers. It speaks the revision of
//! 2026-07-28, and also the older ones, which start with a greeting. It only carries calls: the rules are in
//! `port.rs`, and are the same as for the command line.

use crate::{
    Caller, Connection, Fail, Port, State,
    action::{ASKED, Builtin, Run},
    chat::{self, Chat},
    files::Presence,
    panel::Clicks,
    port::Inner,
    util,
};
use serde_json::{Map, Value, json};
use std::{
    collections::VecDeque,
    io::{self, BufRead, BufReader, Read, Write},
    sync::{
        Mutex, PoisonError,
        mpsc::{Receiver, RecvTimeoutError, sync_channel},
    },
    thread::{self, sleep},
    time::{Duration, Instant},
};

/// No greeting: every message says its version and what the client can do.
const MODERN: &str = "2026-07-28";
/// With a greeting, newest first.
const LEGACY: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
const META_CLIENT: &str = "io.modelcontextprotocol/clientInfo";
const META_SERVER: &str = "io.modelcontextprotocol/serverInfo";
const TTL_MS: u64 = 60_000;

/// One MCP conversation, without caring how the messages travel. It understands clients of revision
/// 2026-07-28 and those from 2024-11-05 to 2025-11-25. Use one for each conversation: what the person
/// answers in the chat counts for the session that asked.
pub struct Session<S> {
    port: Port<S>,
    read_only: bool,
    can_wait: bool,
    /// The name given in the greeting, once there has been one.
    greeted: Option<Option<String>>,
    since: u64,
    presence: Option<Presence>,
    chat: Chat,
    /// How things were when the last change was refused, until the next `wait`.
    refused: Option<String>,
    clicks: Clicks,
    /// Only where clicks can be answered while the assistant waits. In a `Mutex` only so that a session can
    /// still be shared between threads.
    inbox: Option<Mutex<Inbox>>,
}
struct Wrong(i64, String, Option<Value>);
fn wrong(code: i64, message: impl Into<String>) -> Wrong {
    Wrong(code, message.into(), None)
}

impl<S: State + 'static> Session<S> {
    pub(crate) fn new(port: Port<S>, read_only: bool) -> Self {
        let read_only = read_only || port.inner.options.read_only;
        let mut s = Self {
            port,
            read_only,
            can_wait: false,
            greeted: None,
            since: util::now(),
            presence: None,
            chat: Chat::default(),
            refused: None,
            clicks: Clicks::default(),
            inbox: None,
        };
        // Being on the list is only for show.
        s.presence = s.port.inner.files.connect(s.info(None)).ok();
        s
    }
    /// Whether `wait` can stop this thread until something happens. [`Port::mcp`] says yes. If you
    /// carry the messages into your window, leave it as it is: `wait` answers at once.
    pub fn can_wait(mut self, yes: bool) -> Self {
        self.can_wait = yes;
        self
    }
    fn info(&self, name: Option<String>) -> Connection {
        Connection {
            name,
            read_only: self.read_only,
            since: self.since,
        }
    }

    /// Answers one JSON-RPC message, or `None` if it does not take an answer. What it returns is one
    /// line of ASCII.
    pub fn handle(&mut self, app: &mut S, message: &str) -> Option<String> {
        let answer = match serde_json::from_str(message) {
            // Several in one message: 2025-03-26 has it, and nobody after.
            Ok(Value::Array(l)) if self.greeted.is_some() && !l.is_empty() => {
                let l: Vec<Value> = l.iter().filter_map(|v| self.one(app, v)).collect();
                (!l.is_empty()).then(|| l.into())
            }
            Ok(v) => self.one(app, &v),
            Err(_) => Some(reply(&Value::Null, Err(wrong(-32700, "This is not JSON.")))),
        };
        answer.as_ref().map(util::ascii)
    }

    fn one(&mut self, app: &mut S, v: &Value) -> Option<Value> {
        let Some(m) = v.as_object() else {
            return Some(reply(
                &Value::Null,
                Err(wrong(-32600, "One object for each message.")),
            ));
        };
        let Some(method) = m.get("method").and_then(Value::as_str) else {
            // An answer to something never asked is ignored; the rest is a mistake.
            let answer = m.contains_key("result") || m.contains_key("error");
            return (!answer).then(|| reply(&Value::Null, Err(wrong(-32600, "It has no method."))));
        };
        // Notifications take no answer, and everything is over by the time a cancellation arrives.
        let id = m.get("id")?;
        if !(id.is_string() || id.is_i64() || id.is_u64())
            || m.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
        {
            return Some(reply(
                &Value::Null,
                Err(wrong(-32600, "It is not a JSON-RPC 2.0 request.")),
            ));
        }
        let none = Map::new();
        let r = match m.get("params") {
            None => self.answer(app, method, &none),
            Some(Value::Object(p)) => self.answer(app, method, p),
            Some(_) => Err(wrong(-32602, "`params` has to be an object.")),
        };
        Some(reply(id, r))
    }

    fn answer(
        &mut self,
        app: &mut S,
        method: &str,
        p: &Map<String, Value>,
    ) -> Result<Value, Wrong> {
        if method == "initialize" {
            return Ok(self.greet(p));
        }
        let meta = p.get("_meta").and_then(Value::as_object);
        let (modern, name) = match (meta.and_then(|m| m.get(META_VERSION)), &self.greeted) {
            (Some(version), _) => (true, client(version, meta)?),
            (None, Some(name)) => (false, name.clone()),
            (None, None) => {
                return Err(wrong(
                    -32602,
                    format!("`_meta` has to carry `{META_VERSION}` and `{META_CAPABILITIES}`."),
                ));
            }
        };
        // Each message stands on its own: this is only for the list of who is connected.
        let info = self.info(Caller::new(name.as_deref(), "mcp").name);
        if let Some(p) = &mut self.presence {
            p.update(info);
        }
        let mut result = match method {
            "server/discover" if modern => json!({
                "supportedVersions": [MODERN],
                "capabilities": self.port.inner.capabilities(),
                "instructions": self.instructions(),
                "_meta": {META_SERVER: self.about()},
            }),
            "ping" if !modern => json!({}),
            "tools/list" if p.get("cursor").is_none_or(Value::is_null) => {
                json!({"tools": self.tools()})
            }
            "tools/list" => return Err(wrong(-32602, "There is only one page.")),
            "tools/call" => {
                let able = meta.and_then(|m| m.get(META_CAPABILITIES));
                self.tool(app, p, name.as_deref(), modern && chat::able(able))?
            }
            _ => {
                let uri = p.get("uri").and_then(Value::as_str);
                match self.port.inner.resources(method, uri, self.read_only) {
                    Some(Some(v)) => v,
                    Some(None) => return Err(wrong(-32602, "There is no such page.")),
                    None => return Err(wrong(-32601, "Unknown method.")),
                }
            }
        };
        if modern {
            if result.get("resultType").is_none() {
                result["resultType"] = "complete".into();
            }
            if method != "tools/call" {
                result["ttlMs"] = TTL_MS.into();
                result["cacheScope"] = "private".into();
            }
        }
        Ok(result)
    }

    fn greet(&mut self, p: &Map<String, Value>) -> Value {
        let name = p
            .get("clientInfo")
            .and_then(|c| c.get("name"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let info = self.info(Caller::new(name.as_deref(), "mcp").name);
        if let Some(p) = &mut self.presence {
            p.update(info);
        }
        self.greeted = Some(name);
        let asked = p.get("protocolVersion").and_then(Value::as_str);
        let version = LEGACY
            .into_iter()
            .find(|v| Some(*v) == asked)
            .unwrap_or(LEGACY[0]);
        json!({"protocolVersion": version, "capabilities": self.port.inner.capabilities(), "serverInfo": self.about(), "instructions": self.instructions()})
    }
    fn about(&self) -> Value {
        json!({"name": self.port.inner.name, "version": self.port.inner.version})
    }
    fn instructions(&self) -> String {
        let word = |w| self.port.inner.options.word(w);
        format!(
            "Controls {} on this computer, under the limits its owner set. Call `{}` first; `{}` has the guide. \
             If something answers `{}`, tell the person what to accept and where: in the app's own window or console, not in the chat. Then do what that answer says.",
            self.port.inner.name,
            word("status"),
            word("help"),
            word("needs_person")
        )
    }

    /// The same list for the whole life of the process. Limits by name are applied when calling.
    fn tools(&self) -> Vec<Value> {
        let i = &self.port.inner;
        let offered = |a: &&crate::Action<S>| {
            !matches!(a.run, Run::PersonOnly) && !(self.read_only && a.changes())
        };
        let one = |a: &crate::Action<S>| {
            let mut hints = json!({"readOnlyHint": !a.changes()});
            if let (Some(d), true) = (a.base.destructive, a.changes()) {
                hints["destructiveHint"] = d.into();
            }
            let help = match a.class() {
                "ask" => format!("{} The person has to accept it first.", a.base.help),
                _ => a.base.help.clone(),
            };
            json!({"name": a.base.name, "description": help, "inputSchema": a.schema(&i.options), "annotations": hints})
        };
        let mut l = i.actions.iter().filter(offered).map(one).collect();
        i.announce(&mut l, self.read_only);
        l
    }

    fn tool(
        &mut self,
        app: &mut S,
        p: &Map<String, Value>,
        client: Option<&str>,
        able: bool,
    ) -> Result<Value, Wrong> {
        let name = p
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| wrong(-32602, "`name` is missing."))?;
        let args = match p.get("arguments") {
            None | Some(Value::Null) => Map::new(),
            Some(Value::Object(a)) => a.clone(),
            Some(_) => return Err(wrong(-32602, "`arguments` has to be an object.")),
        };
        let call = (name, args);
        let clicks = &mut self.clicks;
        if let Some(v) = Inner::from_page(&self.port, app, client, self.read_only, clicks, &call) {
            return Ok(told(&v, v["ok"] != true));
        }
        let (_, args) = call;
        let mut who = Caller::new(client, "mcp")
            .read_only(self.read_only)
            .can_wait(self.can_wait);
        let i = self.port.inner.clone();
        let is_wait = |a: &crate::Action<S>| matches!(a.run, Run::Builtin(Builtin::Wait));
        let action = i.actions.iter().find(|a| a.base.name == name);
        let changes = action.is_some_and(|a| a.changes());
        let waits = action.is_some_and(is_wait);
        let o = &i.options;
        // After a refused change, the person may answer a request of the app before `wait` is called. Looked
        // at before: at worst something is told twice, and never lost.
        let (had, reads) = (self.refused.is_some(), name == o.word("status"));
        let before = if had && (changes || reads) {
            i.mark(app, &who)
        } else {
            None
        };
        if waits {
            who.refused = self.refused.take();
        }
        let r = if o.yes_in_chat && !self.read_only {
            let lasts = o.permission_lasts;
            let asking = self.chat.call(able, lasts, name, &args, p);
            let r = self.call(app, &who, name, args.clone(), Some(&asking));
            if let Some(question) = self.chat.ask(asking, name, args, r.as_ref().err()) {
                return Ok(question);
            }
            r
        } else {
            self.call(app, &who, name, args, None)
        };
        match &r {
            // It asked for it wrongly, and did not wait.
            Err(_) if waits => self.refused = who.refused,
            // It has just read how things are.
            Ok(_) if reads && before.is_some() => self.refused = before,
            _ if !changes || !self.can_wait || !i.actions.iter().any(is_wait) => {}
            // There is an answer already, and nobody has told it.
            _ if had && before != self.refused => {}
            Err(e) if asks_nobody(e) => {}
            // The port knows the answers to its own requests.
            Err(e) if !had && e.code == "needs_person" && e.message.starts_with(ASKED) => {}
            Ok(_) if !had => {}
            // The request, if there is one, is already noted: from here on, its answer is news. What this
            // call changed is not.
            _ => self.refused = i.mark(app, &who),
        }
        // Not when it is what an action of the app says.
        if let Err(e) = &r
            && e.code == "unknown_action"
            && !self.port.inner.actions.iter().any(|a| a.base.name == name)
        {
            return Err(wrong(-32602, e.message.clone()));
        }
        let v = self.port.inner.options.answer(&r);
        Ok(told(&v, r.is_err()))
    }

    /// While `wait` waits, what comes from the page is answered.
    fn call(
        &mut self,
        app: &mut S,
        who: &Caller,
        name: &str,
        args: Map<String, Value>,
        chat: Option<&chat::Asking>,
    ) -> Result<crate::Done, Fail> {
        let port = self.port.clone();
        let mut pause = |app: &mut S, time| self.meanwhile(app, time);
        port.call_from(app, who, name, args, chat, Some(&mut pause))
    }
    /// Lets `time` go by, or less if a page asked for something: that may be what the assistant waits for.
    /// Returns whether the client is still there.
    fn meanwhile(&mut self, app: &mut S, time: Duration) -> bool {
        // Taken out, so that what is answered here cannot come here again.
        let Some(mut inbox) = self.inbox.take() else {
            sleep(time);
            return true;
        };
        let there = self.attend(app, time, &mut inbox);
        self.inbox = Some(inbox);
        there
    }
    fn attend(&mut self, app: &mut S, time: Duration, inbox: &mut Mutex<Inbox>) -> bool {
        let inbox = inbox.get_mut().unwrap_or_else(PoisonError::into_inner);
        let end = Instant::now() + time;
        while inbox.held.len() < HELD {
            let left = end.saturating_duration_since(Instant::now());
            match inbox.lines.recv_timeout(left) {
                Ok(Ok(Ok(text))) if self.for_page(&text) => {
                    let answer = self.handle(app, &text);
                    return match inbox.write(answer) {
                        Ok(()) => true,
                        Err(e) => {
                            inbox.held.push_back(Err(e));
                            false
                        }
                    };
                }
                // The assistant's turn comes when `wait` is over.
                Ok(l) => inbox.held.push_back(l),
                Err(RecvTimeoutError::Timeout) => return true,
                Err(RecvTimeoutError::Disconnected) => return false,
            }
        }
        sleep(end.saturating_duration_since(Instant::now()));
        true
    }
    fn inbox(&mut self) -> Option<&mut Inbox> {
        let i = self.inbox.as_mut()?;
        Some(i.get_mut().unwrap_or_else(PoisonError::into_inner))
    }
    fn for_page(&self, text: &str) -> bool {
        serde_json::from_str(text).is_ok_and(|v| self.port.inner.for_page(&v))
    }
    fn take(&mut self, app: &mut S, l: Line) -> Option<String> {
        match l {
            Ok(t) if t.trim().is_empty() => None,
            Ok(t) => self.handle(app, &t),
            Err(w) => Some(util::ascii(&reply(&Value::Null, Err(w)))),
        }
    }
}

/// One message as it came, or what is wrong with it.
type Line = Result<String, Wrong>;
/// How many messages are kept for after a `wait`. With more, it stops reading.
const HELD: usize = 64;
/// What another thread reads, so that a click does not have to wait until `wait` is over.
struct Inbox {
    lines: Receiver<io::Result<Line>>,
    /// Came while the assistant waited, and is not from a page.
    held: VecDeque<io::Result<Line>>,
    output: Box<dyn Write + Send>,
}
impl Inbox {
    fn next(&mut self) -> Option<io::Result<Line>> {
        self.held.pop_front().or_else(|| self.lines.recv().ok())
    }
    fn write(&mut self, answer: Option<String>) -> io::Result<()> {
        send(&mut self.output, answer)
    }
}

/// The answer of a tool.
fn told(v: &Value, error: bool) -> Value {
    json!({"content": [{"type": "text", "text": v.to_string()}], "structuredContent": v, "isError": error})
}

/// Refused before the app's own code could ask the person, or by a window that would be busy again.
fn asks_nobody(e: &Fail) -> bool {
    [
        "unknown_argument",
        "missing_argument",
        "invalid_argument",
        "revision_needed",
        "not_allowed",
        "read_only_connection",
        "secret_not_carried",
        "window_closed",
        "window_not_answering",
        "window_cut",
        "still_running",
        "not_known",
    ]
    .contains(&&*e.code)
}

/// Checks what every modern message has to carry, and gives the client's name if it says one.
fn client(version: &Value, meta: Option<&Map<String, Value>>) -> Result<Option<String>, Wrong> {
    let version = version
        .as_str()
        .ok_or_else(|| wrong(-32602, format!("`{META_VERSION}` has to be a text.")))?;
    if version != MODERN {
        return Err(Wrong(
            -32022,
            "Unsupported protocol version.".into(),
            Some(json!({"supported": [MODERN], "requested": version})),
        ));
    }
    if !meta
        .and_then(|m| m.get(META_CAPABILITIES))
        .is_some_and(Value::is_object)
    {
        return Err(wrong(
            -32602,
            format!("`_meta` has to carry `{META_CAPABILITIES}`."),
        ));
    }
    Ok(meta
        .and_then(|m| m.get(META_CLIENT))
        .and_then(|c| c.get("name"))
        .and_then(Value::as_str)
        .map(str::to_owned))
}

fn reply(id: &Value, r: Result<Value, Wrong>) -> Value {
    match r {
        Ok(v) => json!({"jsonrpc": "2.0", "id": id, "result": v}),
        Err(Wrong(code, message, data)) => {
            let mut e = json!({"code": code, "message": message});
            if let Some(d) = data {
                e["data"] = d;
            }
            json!({"jsonrpc": "2.0", "id": id, "error": e})
        }
    }
}

impl<S: State + 'static> Port<S> {
    /// Serves MCP, one message for each line, until the input ends. Nothing else may be written to
    /// that output. With a [`Panel`](crate::Panel), `wait` answers at once here, because a click could not be
    /// answered meanwhile; [`run_from_args`](Port::run_from_args) does both.
    pub fn mcp(
        &self,
        app: &mut S,
        read_only: bool,
        mut input: impl BufRead,
        mut output: impl Write,
    ) -> io::Result<()> {
        let alone = self.inner.panels.is_empty();
        let mut session = self.session(read_only).can_wait(alone);
        while let Some(l) = next_line(&mut input, self.inner.options.max_message)? {
            send(&mut output, session.take(app, l))?;
        }
        Ok(())
    }
    /// Over the standard input and output of this process.
    pub(crate) fn mcp_here(&self, app: &mut S, read_only: bool) -> io::Result<()> {
        if self.inner.panels.is_empty() {
            return self.mcp(app, read_only, io::stdin().lock(), io::stdout().lock());
        }
        self.mcp_with_clicks(app, read_only, BufReader::new(io::stdin()), io::stdout())
    }
    /// Like [`mcp`](Port::mcp), but another thread reads. It ends with the input, or with the process.
    fn mcp_with_clicks(
        &self,
        app: &mut S,
        read_only: bool,
        mut input: impl BufRead + Send + 'static,
        output: impl Write + Send + 'static,
    ) -> io::Result<()> {
        let max = self.inner.options.max_message;
        let (to, lines) = sync_channel(HELD);
        thread::Builder::new().spawn(move || {
            while let Some(l) = next_line(&mut input, max).transpose() {
                let over = l.is_err();
                if to.send(l).is_err() || over {
                    return;
                }
            }
        })?;
        let mut session = self.session(read_only).can_wait(true);
        session.inbox = Some(Mutex::new(Inbox {
            lines,
            held: VecDeque::new(),
            output: Box::new(output),
        }));
        loop {
            let Some(l) = session.inbox().and_then(Inbox::next) else {
                return Ok(());
            };
            let answer = session.take(app, l?);
            if let Some(i) = session.inbox() {
                i.write(answer)?;
            }
        }
    }
}
fn send(output: &mut impl Write, answer: Option<String>) -> io::Result<()> {
    if let Some(a) = answer {
        writeln!(output, "{a}")?;
        output.flush()?;
    }
    Ok(())
}
/// `None` when the input ends.
fn next_line(input: &mut impl BufRead, max: usize) -> io::Result<Option<Line>> {
    let (max, mut line) = (max as u64, Vec::new());
    let limit = max.saturating_add(1);
    if input.by_ref().take(limit).read_until(b'\n', &mut line)? == 0 {
        return Ok(None);
    }
    if line.len() as u64 > max && !line.ends_with(b"\n") {
        skip_line(input)?;
        let text = format!("A message takes at most {max} bytes.");
        return Ok(Some(Err(wrong(-32600, text))));
    }
    Ok(Some(
        String::from_utf8(line).map_err(|_| wrong(-32700, "This is not UTF-8.")),
    ))
}
fn skip_line(input: &mut impl BufRead) -> io::Result<()> {
    loop {
        let b = input.fill_buf()?;
        let (n, end) = match b.iter().position(|c| *c == b'\n') {
            Some(i) => (i + 1, true),
            None => (b.len(), b.is_empty()),
        };
        input.consume(n);
        if end {
            return Ok(());
        }
    }
}

/// A page and an assistant that use the same conversation at once.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Options, Panel, Request, Saved, ask, change, read};
    use std::sync::{Arc, mpsc};

    type App = Saved<Vec<String>>;
    fn port(name: &str, o: Options) -> (Port<App>, App) {
        let (port, app, _) = port_in(name, o);
        (port, app)
    }
    fn port_in(name: &str, o: Options) -> (Port<App>, App, std::path::PathBuf) {
        let here = std::env::current_exe().unwrap();
        let dir = here.with_file_name(format!("clicks-{name}-{}", util::random_id()));
        std::fs::create_dir(&dir).unwrap();
        let app = Saved::open(dir.join("data.json"), Vec::new()).unwrap();
        let port = Port::new("test", "1", dir.join("port"))
            .options(o)
            .action(read("show", "").run(|a: &App, _| Ok(json!(**a))))
            .action(change("add", "").run(|a: &mut App, _| {
                a.push("x".into());
                Ok(json!({}))
            }))
            .action(
                ask("clear", "")
                    .request(|_: &App, _| Request::new("Remove all"))
                    .run(|a: &mut App, _| {
                        a.clear();
                        Ok(json!({}))
                    }),
            )
            .panel(Panel::new("show", "").can("add"))
            .build()
            .unwrap();
        (port, app, dir)
    }
    /// What the client writes, as it comes. The end of the channel is the end of the input.
    struct Typed(mpsc::Receiver<String>, Vec<u8>);
    impl Read for Typed {
        fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
            if self.1.is_empty() {
                self.1 = self.0.recv().unwrap_or_default().into_bytes();
            }
            let n = self.1.len().min(to.len());
            to[..n].copy_from_slice(&self.1[..n]);
            self.1.drain(..n);
            Ok(n)
        }
    }
    struct Written(mpsc::Sender<String>);
    impl Write for Written {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            let _ = self.0.send(String::from_utf8(b.to_vec()).unwrap());
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    struct Client {
        say: Option<mpsc::Sender<String>>,
        hear: mpsc::Receiver<String>,
        text: String,
        over: mpsc::Receiver<bool>,
    }
    impl Client {
        fn new(name: &str, o: Options) -> Self {
            let (say, typed) = mpsc::channel();
            let (written, hear) = mpsc::channel();
            let (end, over) = mpsc::channel();
            let name = name.to_owned();
            thread::spawn(move || {
                let (port, mut app) = port(&name, o);
                let input = BufReader::new(Typed(typed, Vec::new()));
                let r = port.mcp_with_clicks(&mut app, false, input, Written(written));
                let _ = end.send(r.is_ok());
            });
            let mut c = Self {
                say: Some(say),
                hear,
                text: String::new(),
                over,
            };
            c.send(0, "initialize", json!({"protocolVersion": "2025-11-25"}));
            assert_eq!(c.next()["id"], 0);
            c
        }
        fn raw(&self, text: String) {
            self.say.as_ref().unwrap().send(text + "\n").unwrap();
        }
        fn send(&self, id: u64, method: &str, params: Value) {
            let m = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
            self.raw(m.to_string());
        }
        fn call(&self, id: u64, name: &str, args: Value) {
            self.send(id, "tools/call", json!({"name": name, "arguments": args}));
        }
        fn next(&mut self) -> Value {
            loop {
                if let Some((line, rest)) = self.text.split_once('\n') {
                    let v = serde_json::from_str(line).unwrap();
                    self.text = rest.to_owned();
                    return v;
                }
                let more = self.hear.recv_timeout(Duration::from_secs(20));
                self.text += &more.expect("no answer");
            }
        }
    }

    #[test]
    fn a_click_is_answered_while_the_assistant_waits() {
        let mut c = Client::new("click", Options::new());
        let start = Instant::now();
        c.call(1, "wait", json!({"seconds": 50}));
        c.call(2, "panel_show", json!({}));
        let read = c.next();
        assert_eq!(read["id"], 2, "{read}");
        // What the assistant asks for keeps its order, and comes after `wait`.
        c.call(3, "show", json!({}));
        c.raw("{broken".into());
        c.call(4, "panel_add", json!({"click_id": "a"}));
        let click = c.next();
        assert_eq!(click["id"], 4, "{click}");
        assert_eq!(click["result"]["structuredContent"]["ok"], true);
        // The change is what the assistant was waiting for.
        let wait = c.next();
        assert_eq!(wait["id"], 1, "{wait}");
        let wait = &wait["result"]["structuredContent"]["data"];
        assert_eq!(wait["changed"], true);
        let told = wait["message"].as_str().unwrap();
        assert!(told.starts_with(crate::panel::LAST_BY_PAGE), "{told}");
        let show = c.next();
        assert_eq!(show["id"], 3, "{show}");
        assert_eq!(show["result"]["structuredContent"]["data"], json!(["x"]));
        assert_eq!(c.next()["error"]["code"], -32700);
        assert!(start.elapsed() < Duration::from_secs(40));
    }

    /// What ends the wait may be something else than the last click.
    #[test]
    fn an_old_click_is_not_taken_for_what_changed_now() {
        let (port, mut app, dir) = port_in("old", Options::new());
        let who = Caller::new(Some("chat"), "mcp").can_wait(true);
        let page = Caller::new(Some("chat"), "panel");
        let wait = |app: &mut App, args: Value, meanwhile: &mut dyn FnMut(&mut App)| {
            let mut once = Some(meanwhile);
            let mut pause = |app: &mut App, _: Duration| {
                if let Some(f) = once.take() {
                    f(app);
                }
                true
            };
            let args = args.as_object().unwrap();
            let v = port.inner.wait(app, &who, args, Some(&mut pause));
            let v = v.unwrap().data;
            assert_eq!(v["changed"], true, "{v}");
            v
        };
        let mark = port.inner.mark(&mut app, &who).unwrap();
        let add = |app: &mut App| {
            port.call(app, &page, "add", Map::new()).unwrap();
        };
        let v = wait(&mut app, json!({}), &mut |app| add(app));
        assert!(v["message"].as_str().unwrap().ends_with("See `changes`."));

        // The app saves by itself.
        let v = wait(&mut app, json!({}), &mut |_| {
            let mut own = Saved::open(dir.join("data.json"), Vec::new()).unwrap();
            own.push("its own".to_owned());
            own.save().unwrap();
        });
        assert!(v.get("message").is_none(), "{v}");

        // The person answers.
        let desk = port.desk().unwrap();
        let asked = port.call(&mut app, &who, "clear", Map::new());
        assert_eq!(asked.unwrap_err().code, "needs_person");
        let id = desk.requests().unwrap()[0].id.clone();
        thread::sleep(Duration::from_secs(1));
        let v = wait(&mut app, json!({}), &mut |_| desk.accept(&id).unwrap());
        assert_eq!(v["answered"][0]["answer"], "accepted", "{v}");
        assert!(v.get("message").is_none(), "{v}");

        // With a mark from before all of it, it cannot tell them apart, and says so.
        let v = wait(&mut app, json!({"since": mark}), &mut |_| {});
        let told = v["message"].as_str().unwrap();
        assert!(told.contains("may not be what changed just now"), "{told}");
    }

    #[test]
    fn many_messages_while_it_waits_lose_nothing() {
        let mut c = Client::new("many", Options::new());
        c.call(1, "wait", json!({"seconds": 1}));
        let all = 3 * HELD as u64;
        for id in 2..all {
            c.call(id, "show", json!({}));
        }
        for id in 1..all {
            assert_eq!(c.next()["id"], id);
        }
    }

    #[test]
    fn the_end_of_the_input_ends_the_wait() {
        let mut c = Client::new("end", Options::new());
        c.call(1, "wait", json!({"seconds": 50}));
        c.call(2, "panel_show", json!({}));
        assert_eq!(c.next()["id"], 2);
        c.say = None;
        assert!(c.over.recv_timeout(Duration::from_secs(20)).unwrap());
    }

    #[test]
    fn the_same_limit_for_a_message() {
        let mut c = Client::new("limit", Options::new().max_message(400));
        c.call(1, "show", json!({"x": "a".repeat(500)}));
        assert_eq!(c.next()["error"]["code"], -32600);
        c.call(2, "panel_show", json!({}));
        assert_eq!(c.next()["id"], 2);
    }

    /// A window can carry a session to another thread, or share it.
    #[test]
    fn a_session_can_still_be_shared() {
        fn shared<T: Send + Sync>(_: &T) {}
        let (port, _) = port("shared", Options::new());
        shared(&Arc::new(port.session(false)));
    }

    /// Without the other thread, `wait` does not keep a click waiting.
    #[test]
    fn with_another_way_in_wait_answers_at_once() {
        let (port, mut app) = port("once", Options::new());
        let m = |id: u64, method: &str, params: Value| {
            json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
                + "\n"
        };
        let text = m(0, "initialize", json!({}))
            + &m(
                1,
                "tools/call",
                json!({"name": "wait", "arguments": {"seconds": 50}}),
            );
        let (start, mut out) = (Instant::now(), Vec::new());
        port.mcp(&mut app, false, text.as_bytes(), &mut out)
            .unwrap();
        assert!(start.elapsed() < Duration::from_secs(20));
        assert!(String::from_utf8(out).unwrap().contains("did not wait"));
    }
}
