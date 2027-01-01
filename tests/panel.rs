//! The page of an app inside the chat. The test is the program of the chat, and also the page.

use asobu_ia_port::serde_json::{self, Value, json};
use asobu_ia_port::{
    Access, Arg, Fail, Options, Panel, Port, Request, Saved, Session, State, ask, change,
    person_only, read,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Default, Serialize, Deserialize)]
struct Data {
    items: Vec<String>,
    token: String,
}
type App = Saved<Data>;
const SECRET: &str = "invented-secret";
const PAGE: &str =
    "<!doctype html><html><head><title>x</title></head><script>own()</script></html>";

fn dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("panel_{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}
fn declare(dir: &Path, o: Options) -> asobu_ia_port::Builder<App> {
    Port::new("My </script> app", "1", dir.join("port"))
        .options(o)
        .action(read("show", "").run(|a: &App, _| Ok(json!({"items": a.items}))))
        .action(
            change("add", "")
                .arg(Arg::text("item").required())
                .destructive(false)
                .run(|a: &mut App, c| {
                    a.items.push(c.text("item")?.into());
                    Ok(json!({"now": a.items.len()}))
                }),
        )
        .action(change("other", "").run(|_: &mut App, _| Ok(json!({}))))
        .action(
            ask("clear", "")
                .request(|a: &App, _| Request::new(format!("Remove {} items", a.items.len())))
                .run(|a: &mut App, _| {
                    a.items.clear();
                    Ok(json!({}))
                }),
        )
        .action(person_only("pay", ""))
}
fn panel() -> Panel {
    Panel::new("show", PAGE).can("add").can("clear").can("undo")
}
struct Chat {
    session: Session<App>,
    app: App,
    port: Port<App>,
}
impl Chat {
    fn new(dir: &Path, o: Options, read_only: bool) -> Self {
        let app = Saved::open(dir.join("data.json"), Data::default())
            .unwrap()
            .secret("token");
        let port = declare(dir, o).panel(panel()).build().unwrap();
        Self {
            session: port.session(read_only),
            app,
            port,
        }
    }
    fn send(&mut self, method: &str, mut params: Value) -> Value {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": {"elicitation": {}},
            "io.modelcontextprotocol/clientInfo": {"name": "chat", "version": "1"},
        });
        let m = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let a = self.session.handle(&mut self.app, &m.to_string()).unwrap();
        serde_json::from_str(&a).unwrap()
    }
    fn call(&mut self, name: &str, args: Value) -> Value {
        let v = self.send("tools/call", json!({"name": name, "arguments": args}));
        v["result"]["structuredContent"].clone()
    }
    fn items(&mut self) -> usize {
        self.app.reload().unwrap();
        self.app.items.len()
    }
}
fn code(v: &Value) -> &str {
    v["error"]["code"].as_str().unwrap_or("ok")
}

#[test]
fn without_a_panel_nothing_is_different() {
    let d = dir("without");
    let port = declare(&d, Options::new()).build().unwrap();
    let mut app = Saved::open(d.join("data.json"), Data::default()).unwrap();
    let mut s = port.session(false);
    let mut send = |method: &str, params: Value| {
        let m = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        s.handle(&mut app, &m.to_string()).unwrap()
    };
    let hello = send("initialize", json!({"protocolVersion": "2025-11-25"}));
    assert!(hello.contains(r#""capabilities":{"tools":{}}"#), "{hello}");
    let tools = send("tools/list", json!({}));
    assert!(
        !tools.contains("_meta") && !tools.contains("panel_"),
        "{tools}"
    );
    assert!(send("resources/list", json!({})).contains("-32601"));
    assert!(send("tools/call", json!({"name": "panel_add"})).contains("-32602"));
}

#[test]
fn the_page_is_announced_and_handed_over() {
    let d = dir("announced");
    let mut c = Chat::new(&d, Options::new(), false);
    c.app.token = SECRET.into();
    c.app.save().unwrap();
    let hello = c.send("server/discover", json!({}));
    let able = &hello["result"]["capabilities"];
    assert!(able["resources"].is_object());
    assert!(able["extensions"]["io.modelcontextprotocol/ui"].is_object());

    let tools = c.send("tools/list", json!({}));
    let tools = tools["result"]["tools"].as_array().unwrap().clone();
    let tool = |n: &str| tools.iter().find(|t| t["name"] == n).cloned().unwrap();
    let uri = tool("show")["_meta"]["ui"]["resourceUri"].clone();
    assert_eq!(uri, "ui://my---script--app/show.html");
    for t in &tools {
        let name = t["name"].as_str().unwrap();
        // What the assistant has is not for the page, and the other way round.
        let who = if name.starts_with("panel_") {
            "app"
        } else {
            "model"
        };
        assert_eq!(t["_meta"]["ui"]["visibility"], json!([who]), "{name}");
    }
    let mut twins: Vec<_> = tools
        .iter()
        .filter_map(|t| t["name"].as_str()?.strip_prefix("panel_"))
        .collect();
    twins.sort_unstable();
    assert_eq!(twins, ["add", "asked", "clear", "show", "undo"]);
    // The chat's program has to know what changes something, to stop it if it wants.
    for (name, only_reads) in [
        ("add", false),
        ("clear", false),
        ("undo", false),
        ("show", true),
        ("asked", true),
    ] {
        assert_eq!(
            tool(&format!("panel_{name}"))["annotations"]["readOnlyHint"],
            only_reads,
            "{name}"
        );
    }

    let list = c.send("resources/list", json!({}));
    assert_eq!(list["result"]["resources"][0]["uri"], uri);
    let page = c.send("resources/read", json!({"uri": uri}));
    let page = page["result"]["contents"][0].clone();
    assert_eq!(page["mimeType"], "text/html;profile=mcp-app");
    let html = page["text"].as_str().unwrap();
    assert!(html.find("window.iaPort").unwrap() < html.find("own()").unwrap());
    // The name of the app did not close the script, and nothing of the data is in the page.
    assert_eq!(html.matches("</script>").count(), 2);
    assert!(!html.contains(SECRET) && !html.contains("http://") && !html.contains("https://"));
    let none = c.send("resources/read", json!({"uri": "ui://other"}));
    assert_eq!(none["error"]["code"], -32602);
}

#[test]
fn a_repeated_click_is_done_once() {
    let d = dir("repeated");
    let mut c = Chat::new(&d, Options::new(), false);
    let args = json!({"item": "a", "click_id": "one"});
    let first = c.call("panel_add", args.clone());
    assert_eq!(first["data"]["now"], 1);
    // The answer got lost, and the person pressed again.
    assert_eq!(c.call("panel_add", args), first);
    assert_eq!(c.items(), 1);
    // The same number with something else is a mistake of the page.
    assert_eq!(
        code(&c.call("panel_add", json!({"item": "b", "click_id": "one"}))),
        "invalid_argument"
    );
    assert_eq!(
        code(&c.call("panel_add", json!({"item": "b", "click_id": 1}))),
        "invalid_argument"
    );
    assert_eq!(c.items(), 1);
    // Two clicks are two.
    assert_eq!(
        code(&c.call("panel_add", json!({"item": "a", "click_id": "two"}))),
        "ok"
    );
    assert_eq!(c.items(), 2);
    // After starting again nobody remembers the clicks: the revision is what stops it.
    let mut c = Chat::new(&d, Options::new(), false);
    let old = json!({"item": "a", "click_id": "two", "revision": first["revision"]});
    assert_eq!(code(&c.call("panel_add", old)), "revision_changed");
    assert_eq!(c.items(), 2);
    let l = c.port.desk().unwrap().history(9).unwrap();
    assert!(
        l.iter().all(|h| h.via == "panel" && h.by == "chat"),
        "{l:?}"
    );
}

/// The name is the same for both: without this, an assistant took a click for somebody else's change.
#[test]
fn the_assistant_is_told_what_came_through_the_page() {
    let mut c = Chat::new(&dir("told"), Options::new(), false);
    let rules = c.call("help", json!({}))["data"]["rules"].to_string();
    assert!(rules.contains("`via`: `panel`") && rules.contains("not proof"));
    let mark = c.call("wait", json!({}))["data"]["mark"].clone();
    c.call("add", json!({"item": "a"}));
    let v = c.call("changes", json!({}))["data"].clone();
    assert!(v["changes"][0].get("via").is_none() && v.get("message").is_none());
    let v = c.call("wait", json!({"since": mark}))["data"].clone();
    assert!(v["changed"] == true && v.get("message").is_none(), "{v}");

    c.call("panel_add", json!({"item": "b", "click_id": "one"}));
    let v = c.call("changes", json!({}))["data"].clone();
    let l = v["changes"].as_array().unwrap();
    assert!(l[0].get("via").is_none() && l[1]["via"] == "panel", "{v}");
    assert_eq!(l[0]["by"], l[1]["by"]);
    assert!(v["message"].as_str().unwrap().contains("not proof"));
    let v = c.call("wait", json!({"since": mark}))["data"].clone();
    assert!(v["message"].as_str().unwrap().contains("not proof"), "{v}");
    // A change of the assistant that fails is not the last one; one that is done is.
    c.call("add", json!({"item": "c", "revision": "old"}));
    let v = c.call("wait", json!({"since": mark}))["data"].clone();
    assert!(v["message"].as_str().is_some(), "{v}");
    c.call("add", json!({"item": "c"}));
    let v = c.call("wait", json!({"since": mark}))["data"].clone();
    assert!(v.get("message").is_none(), "{v}");
}

#[test]
fn a_page_uses_only_what_was_named() {
    let d = dir("named");
    let mut c = Chat::new(&d, Options::new(), false);
    for name in [
        "panel_other",
        "panel_pay",
        "panel_status",
        "panel_help",
        "panel_wait",
        "panel_",
    ] {
        let v = c.send("tools/call", json!({"name": name, "arguments": {}}));
        assert_eq!(v["error"]["code"], -32602, "{name}");
    }
}

#[test]
fn a_click_is_not_a_yes() {
    let d = dir("no_yes");
    let mut c = Chat::new(&d, Options::new().yes_in_chat(true), false);
    c.call("panel_add", json!({"item": "a"}));
    // Without a window, the assistant could be asked in the chat; a page is not.
    assert_eq!(code(&c.call("panel_clear", json!({}))), "window_closed");
    // Neither with the answer to a question that the assistant got.
    let asked = c.send("tools/call", json!({"name": "clear", "arguments": {}}));
    let state = asked["result"]["requestState"].clone();
    assert!(state.is_string(), "{asked}");
    let yes = json!({"name": "panel_clear", "arguments": {}, "requestState": state,
        "inputResponses": {"permission": {"action": "accept", "content": {"answer": true}}}});
    let v = c.send("tools/call", yes);
    assert_eq!(code(&v["result"]["structuredContent"]), "window_closed");
    assert_eq!(c.items(), 1);

    let desk = c.port.desk().unwrap();
    assert_eq!(
        code(&c.call("panel_clear", json!({"click_id": "1"}))),
        "needs_person"
    );
    // Pressing again asks nothing more, and is no yes either.
    assert_eq!(
        code(&c.call("panel_clear", json!({"click_id": "2"}))),
        "needs_person"
    );
    let wait = c.call("panel_asked", json!({}))["data"].clone();
    assert_eq!(wait["requests"].as_array().unwrap().len(), 1);
    assert_eq!(wait["requests"][0]["action"], "clear");
    assert_eq!(wait["requests"][0]["answer"], "pending");
    let r = desk.requests().unwrap();
    // A yes counts once the question has been there for a moment.
    std::thread::sleep(std::time::Duration::from_secs(1));
    desk.accept(&r[0].id).unwrap();
    assert_eq!(c.items(), 1);
    assert_eq!(
        c.call("panel_asked", json!({}))["data"]["requests"][0]["answer"],
        "accepted"
    );
    // The call that was refused is not done by repeating that click, but by a new one.
    assert_eq!(
        code(&c.call("panel_clear", json!({"click_id": "2"}))),
        "needs_person"
    );
    assert_eq!(c.items(), 1);
    assert_eq!(code(&c.call("panel_clear", json!({"click_id": "3"}))), "ok");
    assert_eq!(c.items(), 0);
}

#[test]
fn a_connection_that_only_reads() {
    let d = dir("read_only");
    for (o, flag) in [
        (Options::new(), true),
        (Options::new().read_only(true), false),
    ] {
        let mut c = Chat::new(&d, o, flag);
        let tools = c.send("tools/list", json!({})).to_string();
        assert!(tools.contains("panel_show"));
        assert!(
            !tools.contains("panel_add") && !tools.contains("panel_asked"),
            "{tools}"
        );
        assert_eq!(code(&c.call("panel_show", json!({}))), "ok");
        // Also if the page asks for it anyway.
        assert_eq!(
            code(&c.call("panel_add", json!({"item": "a"}))),
            "read_only_connection"
        );
        assert_eq!(c.items(), 0);
        let page = c.send(
            "resources/read",
            json!({"uri": "ui://my---script--app/show.html"}),
        );
        assert!(page.to_string().contains(r#"\"readOnly\":true"#));
    }
}

/// The rule of `docs/settings.md`. The twins go in as `panel`, and must not get more than `mcp`.
#[test]
fn a_page_can_do_no_more_than_its_conversation() {
    let d = dir("access");
    let for_mcp = |who: &asobu_ia_port::Caller| {
        if who.via() == "mcp" {
            Access::ReadOnly
        } else {
            Access::All
        }
    };
    let mut c = Chat::new(&d, Options::new().access(for_mcp), false);
    assert_eq!(
        code(&c.call("panel_add", json!({"item": "a"}))),
        "not_allowed"
    );
    assert_eq!(code(&c.call("panel_undo", json!({}))), "not_allowed");
    assert_eq!(code(&c.call("panel_show", json!({}))), "ok");
    // And a limit only for the page counts too.
    let for_page = |who: &asobu_ia_port::Caller| {
        if who.via() == "panel" {
            Access::ReadOnly
        } else {
            Access::All
        }
    };
    let mut c = Chat::new(&d, Options::new().access(for_page), false);
    assert_eq!(
        code(&c.call("panel_add", json!({"item": "a"}))),
        "not_allowed"
    );
    assert_eq!(code(&c.call("add", json!({"item": "a"}))), "ok");
    assert_eq!(c.items(), 1);
}

#[test]
fn other_words_do_not_reach_the_page() {
    let d = dir("words");
    let o = Options::new().words([
        ("requests", "asked_for"),
        ("revision", "version_of"),
        ("revision_changed", "moved"),
        ("ok", "fine"),
        ("action", "deed"),
    ]);
    let mut c = Chat::new(&d, o, false);
    let page = c.send(
        "resources/read",
        json!({"uri": "ui://my---script--app/show.html"}),
    );
    assert!(page.to_string().contains(r#"\"revision\":\"version_of\""#));
    let old = c.call("panel_show", json!({}))["revision"].clone();
    c.call("panel_add", json!({"item": "a"}));
    let v = c.call("panel_add", json!({"item": "a", "version_of": old}));
    assert_eq!(code(&v), "revision_changed");
    assert_eq!(v["ok"], false);
    let desk = c.port.desk().unwrap();
    c.call("panel_clear", json!({}));
    assert_eq!(
        c.call("panel_asked", json!({}))["data"]["requests"][0]["action"],
        "clear"
    );
    drop(desk);
}

#[test]
fn mistakes_in_a_panel_are_found_at_the_start() {
    let d = dir("mistakes");
    let no = |p: Vec<Panel>| {
        let b = p
            .into_iter()
            .fold(declare(&d, Options::new()), |b, p| b.panel(p));
        let e: Fail = b.build().err().unwrap();
        assert_eq!(e.code, "invalid_setup");
        e.message
    };
    assert!(no(vec![Panel::new("nothing", "")]).contains("`nothing`"));
    assert!(no(vec![Panel::new("add", "")]).contains("`read`"));
    assert!(no(vec![Panel::new("status", "")]).contains("`status`"));
    assert!(no(vec![Panel::new("show", "").can("pay")]).contains("`pay`"));
    assert!(no(vec![Panel::new("show", "").can("wait")]).contains("`wait`"));
    assert!(no(vec![panel(), panel()]).contains("two panels"));
    let b =
        declare(&d, Options::new()).action(read("panel_add", "").run(|_: &App, _| Ok(json!({}))));
    assert!(b.panel(panel()).build().is_err());
}
