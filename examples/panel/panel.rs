//! What the panel adds, around the library: it announces a page (MCP Apps, `io.modelcontextprotocol/ui`),
//! hands it over, and says which actions the page may use. Every call goes to the port as it came, and so do
//! the question of a permission and its answer: nothing here can give a yes.

use asobu_ia_port::{
    Port, State,
    serde_json::{self, Value, json},
};
use std::io::{self, BufRead, Read, Write};

const PAGE: &str = include_str!("panel.html");
const PAGE_URI: &str = "ui://panel-example/tasks.html";
const PAGE_TYPE: &str = "text/html;profile=mcp-app";
const EXTENSION: &str = "io.modelcontextprotocol/ui";
/// The revision that says its version in each message, and wants some more fields in the answers.
const MODERN: &str = "2026-07-28";
/// The action that is shown as a panel.
const SHOWN: &str = "list";
/// What the page may use. Never an action that needs the person: a click is not a yes.
const FOR_PAGE: [&str; 2] = [SHOWN, "mark"];
/// In bytes, for each message.
const MAX: u64 = 1 << 20;

/// Like [`Port::mcp`], with the panel. A message that is too long, or is not UTF-8, ends it. Several messages
/// in one line, as revision 2025-03-26 allows, are answered without the panel.
pub fn serve<S: State + 'static>(port: &Port<S>, app: &mut S) -> io::Result<()> {
    // Without `can_wait`: a click would have to wait for what the assistant is waiting for.
    let mut session = port.session(false);
    let (mut input, mut output) = (io::stdin().lock(), io::stdout().lock());
    let mut line = String::new();
    loop {
        line.clear();
        if input.by_ref().take(MAX + 1).read_line(&mut line)? == 0 {
            return Ok(());
        }
        if line.len() as u64 > MAX {
            return Err(io::Error::other("A message is too long."));
        }
        if line.trim().is_empty() {
            continue;
        }
        // What is not understood here goes to the port, which says what is wrong with it.
        let message: Value = serde_json::from_str(&line).unwrap_or_default();
        let method = message["method"].as_str().unwrap_or_default();
        let answer = match page(method, &message) {
            Some(own) => Some(own.to_string()),
            None => session.handle(app, &line).map(|a| announce(method, a)),
        };
        if let Some(a) = answer {
            writeln!(output, "{a}")?;
            output.flush()?;
        }
    }
}

/// Answers what is asked about the page, which the port knows nothing about.
fn page(method: &str, message: &Value) -> Option<Value> {
    let id = &message["id"];
    let version = &message["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"];
    let right = (id.is_string() || id.is_i64() || id.is_u64())
        && message["jsonrpc"] == "2.0"
        && (version.is_null() || *version == MODERN);
    if !right {
        return None;
    }
    let mut result = match method {
        "resources/list" => {
            json!({"resources": [{"uri": PAGE_URI, "name": "tasks", "mimeType": PAGE_TYPE}]})
        }
        "resources/templates/list" => json!({"resourceTemplates": []}),
        "resources/read" if message["params"]["uri"] == PAGE_URI => {
            json!({"contents": [{"uri": PAGE_URI, "mimeType": PAGE_TYPE, "text": PAGE, "_meta": {"ui": {"prefersBorder": true}}}]})
        }
        "resources/read" => {
            let error = json!({"code": -32602, "message": "There is no such resource."});
            return Some(json!({"jsonrpc": "2.0", "id": id, "error": error}));
        }
        _ => return None,
    };
    if !version.is_null() {
        result["resultType"] = "complete".into();
        result["ttlMs"] = 0.into();
        result["cacheScope"] = "private".into();
    }
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// Adds the page to what the port says it has. Any other answer stays as it is, letter by letter.
fn announce(method: &str, answer: String) -> String {
    if !["initialize", "server/discover", "tools/list"].contains(&method) {
        return answer;
    }
    let mut a: Value = serde_json::from_str(&answer).unwrap_or_default();
    let Some(result) = a.get_mut("result") else {
        return answer;
    };
    if method == "tools/list" {
        for tool in result["tools"].as_array_mut().into_iter().flatten() {
            let name = tool["name"].as_str().unwrap_or_default();
            let shown = name == SHOWN;
            // Without this, a page may use every action.
            let mut ui = if FOR_PAGE.contains(&name) {
                json!({"visibility": ["model", "app"]})
            } else {
                json!({"visibility": ["model"]})
            };
            if shown {
                ui["resourceUri"] = PAGE_URI.into();
            }
            tool["_meta"]["ui"] = ui;
        }
    } else {
        result["capabilities"]["resources"] = json!({});
        result["capabilities"]["extensions"] = json!({EXTENSION: {}});
    }
    a.to_string()
}
