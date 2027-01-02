# 15 分钟接入你的应用

[English](start.md) · [Español](start-es.md)

适用于 Rust。简单的应用所需的一切都在这里。[首页](zh.md)介绍了本库的功能。如有出入，以[英文版](start.md)为准。

**1. 添加依赖。** 在 Windows 上，Rust 还需要 Microsoft 的 C++ 生成工具，否则构建可能会因 `link: extra operand` 而中止。如果是新应用，请先在终端运行 `cargo new notes`，再用 `cd notes` 进入它的文件夹。然后在应用的文件夹中运行：

```sh
cargo add asobu-ia-port
cargo add serde --features derive
```

**2. 交出数据并声明操作。** 你的类型需要 serde 和 `Clone`。`Saved` 负责读取、安全保存、出错时恢复，并支持撤销和修订号。`.guide(...)` 是助手应当了解的信息：简单的应用一句话就够了，其他应用请参考[这一页](app-guide-zh.md)。以下是 `notes/src/main.rs` 的全部内容，请用它替换原有内容：

```rust,no_run
use asobu_ia_port::{Arg, Fail, Port, Saved, ask, change, person_only, read, serde_json::json};
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize)]
struct Notes {
    notes: Vec<String>,
}
type App = Saved<Notes>;

fn port() -> Result<Port<App>, Fail> {
    Port::new("notes", env!("CARGO_PKG_VERSION"), "notes.ia-port")
        .guide("Short notes, in order.")
        .action(read("list", "All the notes.").run(|app: &App, _| Ok(json!({ "notes": app.notes }))))
        .action(change("add", "Adds a note.").arg(Arg::text("text").required().max(500)).run(|app: &mut App, call| {
            app.notes.push(call.text("text")?.to_owned());
            Ok(json!({}))
        }))
        .action(ask("clear", "Removes every note.").run(|app: &mut App, _| {
            app.notes.clear();
            Ok(json!({}))
        }))
        .action(person_only("print", "Prints the notes. In the File menu."))
        .build()
}

fn main() -> Result<std::process::ExitCode, Fail> {
    let mut app = Saved::open("notes.json", Notes::default())?;
    let port = port()?;
    // 由助手启动：`notes ai ...` 或 `notes mcp`。
    if let Some(code) = port.run_from_args(&mut app) {
        return Ok(code);
    }
    // 由用户启动：你的窗口放在这里。没有窗口时，这样就够了。
    port.desk()?.console().run(&mut app)?;
    Ok(std::process::ExitCode::SUCCESS)
}
```

- **你的文件。** `notes.json` 会在第一次修改时创建，格式为带缩进的 JSON。如果文件已存在但无法解析，`open` 会失败，文件保持原样。
- **IA-Port 的文件夹。** `notes.ia-port` 存放 IA-Port 自己的文件。它会自动创建该文件夹及其上级文件夹。
- **两者都请使用完整路径。** 助手可能从任何文件夹启动你的应用，使用相对路径时，它看到的会是另一份空数据。在 Windows 上，请在路径前加 `r`：`r"C:\Users\you\Documents\notes.json"`。**在 Windows 上，请不要把数据放在 `AppData` 中**：Windows 会为某些助手的程序提供另一个 `AppData`，用户和助手看到的数据就会不同，请求也永远到不了用户那里。

**3. 试一试**，在 `notes` 文件夹中运行：

```sh
cargo run -- ai
cargo run -- ai --name me add text="Buy milk"
cargo run -- ai list
```

要查看权限的效果，请在另一个终端运行 `cargo run`，那是用户的一侧。执行 `cargo run -- ai clear`，在用户一侧回答 `yes`，然后再执行一次。

也可以写成 `--text "Buy milk"`。除 cargo 自身的输出外，每个回答都是一行 JSON：`{"ok":true,"data":...,"revision":...}` 或 `{"ok":false,"error":{"code":...,"message":...}}`。如果应用在 `run_from_args` 之前就失败，则只有应用自己输出的内容。`help` 会把这些以及下文的内容告诉助手。Windows PowerShell 5 会去掉参数内部的引号，因此带引号的文本要通过标准输入传递，非 ASCII 字符写成 `\u00e9` 这样的形式：

```powershell
'{"text": "Read \"Dune\""}' | cargo run -- ai add --json -
```

**4. 连接助手。** 在助手的 MCP 设置中，命令填写可执行文件的完整路径，唯一的参数是 `mcp`。Cargo 会把它放在 `target/debug/notes`，Windows 上带有 `.exe`，重新构建前需要先关闭正在使用它的程序。GitHub Copilot 桌面应用要等你信任某个文件夹之后，才会加载其中的 `.mcp.json`。如果某个连接绝不应修改任何内容，请加上 `--read-only`。如果你的应用已经把 `ai` 或 `mcp` 用于其他用途，请看[设置](settings.md)（英文）中的 `start_words`。

**5. 提供用户的一侧。** 调用一次 `port.desk()`，并在窗口打开期间一直保留它。助手提出请求时和再次调用时，它都必须处于打开状态：如果程序打开它、回答后就退出，那是没有用的，因为请求和同意会随之失效，助手会收到 `window_closed`。没有它，`ask` 操作永远无法执行，除非你允许用户[在聊天中回答](chat.md)（英文）。后一种方式较弱：它不能防范显示聊天的程序本身。

- **没有窗口**：Notes 的控制台就够了。[`examples/todo.rs`](../examples/todo.rs) 还会显示自己的数据，并有自己的命令：在本仓库的副本中运行 `cargo run --example todo`。
- **有窗口：** 显示 `desk.requests()`，只在绘制时获取，并为 `desk.accept(&r.id)` 和 `desk.reject(&r.id)` 各放一个按钮。接受请求并不会执行任何操作：助手必须再次调用。请完整显示 `r.text()`，把按钮放在它下面，并给 `r.reason` 和名称加上引号，因为这些内容由助手决定。请求在屏幕上显示 0.8 秒之后，同意才有效，这样连点的第二下就不会接受还没读过的内容。其余说明见[用户的一侧](window.md)（英文）。

遵守两条规则，窗口和助手就不会互相覆盖：

- **只通过 `desk.change(&mut app, "add", |app| { ...; Ok(()) })` 保存**，并在其中进行修改：`app` 中尚未保存的内容会丢失。
- **显示数据之前先调用 `desk.reload(&mut app)?`。** 助手可能已经修改了数据。

## 四种操作

| | 效果 |
|---|---|
| `read` | 直接执行。你的代码不会意外修改数据 |
| `change` | 执行并保存，可以撤销 |
| `ask` | 用户接受之前什么都不做。接受后，助手再次调用，操作执行一次。同意只对该操作、这些参数和当时显示的内容有效 |
| `person_only` | 永远不会执行，因此没有参数。IA-Port 会让助手转告用户，所以请在说明中写清在哪里操作、该选什么 |

用户看到的内容可以用 [`.request(...)`](actions.md#asking)（英文）写得更准确。不要在它的文本和详情中放入机密：这些内容会显示出来，并保存在文件中。机密参数请用 `.secret()` 标记。对于不属于应用数据的操作，例如打开某个程序，请加上 `.outside_state()`：这类操作无法撤销，因此请考虑使用 `ask`。IA-Port 会添加 `help`、`status`、`requests`、`changes`、`undo` 和 `wait`。

## 编写操作

| 参数 | 在你的代码中 |
|---|---|
| `Arg::text("a")`、`Arg::choice("a", &["x", "y"])` | `call.text("a")?` 返回 `&str` |
| `Arg::integer("a")`、`Arg::number("a")` | `call.integer("a")?` 返回 `i64`，`call.number("a")?` 返回 `f64` |
| `Arg::flag("a")`、`Arg::texts("a")` | `call.flag("a")` 和 `call.texts("a")`：未传入时分别为 false 和空 |

- 可以加上 `.required()`、`.secret()`、`.help("...")`、`.min(1)` 和 `.max(200)`。上下限包含边界值；如果参数不是数字，则按字符数或项数计算。它们接受最多 32 位的整数，或 `f64`。
- 对于可选参数，缺少时 `call.get("a")` 返回 `None`；`text`、`integer` 和 `number` 则会失败，并返回 `missing_argument`。
- 要拒绝调用，请返回 `Err(Fail::new("no_such_note", "There is no note 7."))`。助手会看到这两项；错误代码由你自行决定。不会保存任何内容。

把应用交给别人之前，请先阅读[它不能防范什么](zh.md#它不能防范什么)。
