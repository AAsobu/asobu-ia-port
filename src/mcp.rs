//! The local MCP server: reads JSON-RPC messages and writes their answers. It speaks the revision of
//! 2026-07-28, and also the older ones, which start with a greeting. It only carries calls: the rules are in
//! `port.rs`, and are the same as for the command line.

use crate::{
    Caller, Connection, Fail, Port, State,
    action::{ASKED, Builtin, Run},
    chat::{self, Chat},
    files::Presence,
    util,
};
use serde_json::{Map, Value, json};
use std::io::{self, BufRead, Read, Write};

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
                "capabilities": {"tools": {}},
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
            _ => return Err(wrong(-32601, "Unknown method.")),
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
        json!({"protocolVersion": version, "capabilities": {"tools": {}}, "serverInfo": self.about(), "instructions": self.instructions()})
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
        i.actions.iter().filter(offered).map(one).collect()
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
            let r = self
                .port
                .call_from(app, &who, name, args.clone(), Some(&asking));
            if let Some(question) = self.chat.ask(asking, name, args, r.as_ref().err()) {
                return Ok(question);
            }
            r
        } else {
            self.port.call(app, &who, name, args)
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
        Ok(
            json!({"content": [{"type": "text", "text": v.to_string()}], "structuredContent": v, "isError": r.is_err()}),
        )
    }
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
    /// that output.
    pub fn mcp(
        &self,
        app: &mut S,
        read_only: bool,
        mut input: impl BufRead,
        mut output: impl Write,
    ) -> io::Result<()> {
        let mut session = self.session(read_only).can_wait(true);
        let max = self.inner.options.max_message as u64;
        let mut line = Vec::new();
        loop {
            line.clear();
            if input
                .by_ref()
                .take(max.saturating_add(1))
                .read_until(b'\n', &mut line)?
                == 0
            {
                return Ok(());
            }
            let answer = if line.len() as u64 > max && !line.ends_with(b"\n") {
                skip_line(&mut input)?;
                Some(util::ascii(&reply(
                    &Value::Null,
                    Err(wrong(
                        -32600,
                        format!("A message takes at most {max} bytes."),
                    )),
                )))
            } else {
                match std::str::from_utf8(&line) {
                    Ok(t) if t.trim().is_empty() => None,
                    Ok(t) => session.handle(app, t),
                    Err(_) => Some(util::ascii(&reply(
                        &Value::Null,
                        Err(wrong(-32700, "This is not UTF-8.")),
                    ))),
                }
            };
            if let Some(a) = answer {
                writeln!(output, "{a}")?;
                output.flush()?;
            }
        }
    }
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
