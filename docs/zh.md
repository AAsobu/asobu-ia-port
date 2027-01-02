# Asobu IA-Port 简体中文指南

[English](../README.md) · [Español](es.md)

让用户自己的 AI 助手使用你的应用，并由你的应用来执行规则。这是第一个版本，用 Rust 编写；另有 [Python 版](python-zh.md)。（“IA”是西班牙语中的“AI”。）

你来决定助手可以做什么。IA-Port 会为应用加上命令行和本地 MCP 服务器，并负责：

- **权限**：每个操作要么可以直接使用，要么需要用户同意，要么只能由用户本人执行。
- **避免覆盖**用户在此期间所做的修改。
- **撤销**：逐个字段撤销，不影响更新的修改。
- **历史记录**和**活动列表**，可以显示在你的窗口中。

它不含任何网络代码，也不需要辅助程序：助手会再启动一次你自己的可执行文件。任何能运行命令或支持 MCP 的助手都可以使用。

本指南足够入门。其余文档大多为英文；如有出入，以[英文版](../README.md)为准。

## 15 分钟接入你的应用

**1. 添加依赖。** 在 Windows 上，Rust 还需要 Microsoft 的 C++ 生成工具，否则构建可能会因 `link: extra operand` 而中止。如果是新应用，请先在终端运行 `cargo new notes`，再用 `cd notes` 进入它的文件夹。然后在应用的文件夹中运行：

```sh
cargo add asobu-ia-port
cargo add serde --features derive
```

**2. 交出数据并声明操作。** 你的类型需要 serde 和 `Clone`。`Saved` 负责读取、安全保存、出错时恢复，并支持撤销。以下是 `notes/src/main.rs` 的全部内容，请用它替换原有内容：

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

- **你的文件。** `notes.json` 会在第一次修改时创建。如果文件已存在但无法解析，`open` 会失败，文件保持原样。
- **IA-Port 的文件夹。** `notes.ia-port` 存放它自己的文件，会自动创建。
- **两者都请使用完整路径。** 助手可能从任何文件夹启动你的应用，使用相对路径时，它看到的会是另一份空数据。在 Windows 上，请在路径前加 `r`：`r"C:\Users\you\Documents\notes.json"`。
- **应用指南。** `.guide(...)` 是助手应当了解的应用信息。简单的应用一句话就够了；其他应用请看[如何编写](app-guide-zh.md)。

**3. 试一试**，在 `notes` 文件夹中运行：

```sh
cargo run -- ai
cargo run -- ai --name me add text="Buy milk"
cargo run -- ai list
```

要查看权限的效果，请在另一个终端运行 `cargo run`，那是用户的一侧。执行 `cargo run -- ai clear`，在用户一侧回答 `yes`，然后再执行一次。

除 cargo 自身的输出外，每个回答都是一行 JSON：`{"ok":true,"data":...,"revision":...}` 或 `{"ok":false,"error":{"code":...,"message":...}}`。Windows PowerShell 5 会去掉参数内部的引号，因此带引号的文本要通过标准输入传递，非 ASCII 字符写成 `\u00e9` 这样的形式：

```powershell
'{"text": "Read \"Dune\""}' | cargo run -- ai add --json -
```

**4. 连接助手。** 在助手的 MCP 设置中，命令填写可执行文件的完整路径，唯一的参数是 `mcp`。Cargo 会把它放在 `target/debug/notes`，Windows 上带有 `.exe`，重新构建前需要先关闭正在使用它的程序。如果某个连接绝不应修改任何内容，请加上 `--read-only`。

**5. 提供用户的一侧。** 调用一次 `port.desk()`，并在窗口打开期间一直保留它。没有它，`ask` 操作永远不会执行，除非你允许用户[在聊天中回答](chat.md)。

- **没有窗口**：示例中的控制台就够了。
- **有窗口**：显示 `desk.requests()`，并为 `desk.accept(&r.id)` 和 `desk.reject(&r.id)` 各放一个按钮。接受请求并不会执行任何操作：助手必须再次调用。请求在屏幕上显示 0.8 秒之后，同意才有效；在此之前，`accept` 会失败并返回 `too_soon`。请完整显示 `r.text()`，并给 `r.reason` 和名称加上引号，因为这些内容由助手决定。其余说明见[用户的一侧](window.md)。

遵守两条规则，窗口和助手就不会互相覆盖：

- **只通过 `desk.change(&mut app, "add", |app| { ...; Ok(()) })` 保存**，并在其中进行修改。
- **显示数据之前先调用 `desk.reload(&mut app)?`。** 助手可能已经修改了数据。

## 四种操作

| | 效果 |
|---|---|
| `read` | 直接执行。不会意外修改数据 |
| `change` | 执行并保存，可以撤销 |
| `ask` | 用户接受之前什么都不做。接受后，助手再次调用，操作执行一次。同意只对该操作、这些参数和当时显示的内容有效 |
| `person_only` | 永远不会执行。助手只能告诉用户在哪里操作 |

对于不属于应用数据的操作，例如打开某个程序，请加上 `.outside_state()`：这类操作无法撤销，因此请考虑使用 `ask`。机密参数请用 `.secret()` 标记。

## 它不能防范什么

- **以同一用户身份运行的其他程序。** 它们可以读取你的文件，或代替用户回答。
- **谎报名称的助手。**
- **你自己的操作所做的事和返回的内容。** IA-Port 只隐藏你标记为机密的内容，而且仅限于它自己的文件和请求。
- **磁盘上的旧值。** 撤销功能会保留旧值，标记为机密的除外。
- **你的操作自行创建或重命名的文件。** 它们不会恢复原状。

完整列表见[英文版](../README.md#what-it-does-not-protect-from)。

## 常见问题

- **它能看到我的账号或 API 密钥吗？** 不能。助手的程序在你的电脑上打开应用，IA-Port 不会索取这两者。但应用返回的内容会发送给该助手所属的公司。
- **它会消耗 token 吗？** IA-Port 不会。助手读取操作说明和回答时会消耗，所以两者都应尽量简短。
- **助手越界时，靠什么阻止？** 它只能使用你声明的操作，每个操作都属于上述四种之一。

## 继续阅读

中文：[应用指南](app-guide-zh.md)、[聊天中的应用页面](panel-zh.md)（实验性）。

以下均为英文：[用户的一侧](window.md)、[操作详解](actions.md)、[设置](settings.md)、[仅存于内存的数据](memory.md)、[在聊天中同意](chat.md)、[已有自己规则的应用](own-rules.md)、[测试过的助手](assistants.md)。

MIT 许可证。免费，并将一直免费。
