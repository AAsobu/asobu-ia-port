<h1><picture><source media="(prefers-color-scheme: dark)" srcset="img/banner-dark.png"><img src="img/banner-light.png" alt="Asobu IA-Port。AI 助手使用你的应用，规则由你的应用决定。图中是一个插头和一个有四个孔的插座：read 和 change 敞开，ask 有盖子，person only 是封闭的。"></picture></h1>

[English](../README.md) · [Español](es.md)

这是一个库，让用户自己的 AI 助手使用你的应用，并由你的应用来执行规则。（“IA”是西班牙语中的“AI”。）免费，采用 MIT 许可证，适用于 Windows、Linux 和 macOS。

**Rust：**[crates.io](https://crates.io/crates/asobu-ia-port)、[指南](start-zh.md)、[API](https://docs.rs/asobu-ia-port)<br>
**Python：**[PyPI](https://pypi.org/project/asobu-ia-port/)、[指南](python-zh.md)

图片中的文字为英文，标有“（英文）”的页面也是英文。如有出入，以[英文版](../README.md)为准。

## 重要的事，先征得同意

<picture><source media="(prefers-color-scheme: dark)" srcset="img/demo-dark.webp"><img src="img/demo-light.webp" alt="示意图：助手自行在应用中添加了一条笔记。要删除所有笔记，它必须等用户在应用中接受。"></picture>

你来决定助手可以做什么，每个操作都属于以下四种之一：

| | 效果 |
|---|---|
| `read` | 直接执行。你的代码不会意外修改数据 |
| `change` | 执行并保存，可以撤销 |
| `ask` | 用户接受之前什么都不做。接受后，助手再次调用，操作执行一次，而且仅限这一项 |
| `person_only` | 永远不会执行。IA-Port 会让助手转告用户 |

## 双方可以同时工作

<picture><source media="(prefers-color-scheme: dark)" srcset="img/demo-editor-dark.webp"><img src="img/demo-editor-light.webp" alt="示意图：在视频编辑器中，助手根据一个请求分多步制作预告片。用户在此期间修改了标题，因此下一步被拒绝，直到助手重新读取项目；新标题得以保留。导出视频之前，助手会等待用户接受。"></picture>

如果用户在此期间做了修改，助手必须重新查看，才能继续。助手按照 `help` 的要求说明自己看到的是哪个版本时，才会进行这项检查；可以通过[一项设置](settings.md)（英文）把它设为必需。

## 你的应用，就在聊天中

<picture><source media="(prefers-color-scheme: dark)" srcset="img/panels-dark.webp"><img src="img/panels-light.webp" alt="聊天中的三个真实面板。在商店销售面板中，用户选择 30 天，图表随之变化。在看板中，用户把一张卡片移到 Done，助手又添加了一张。在视频编辑器中，用户把一个片段拖到别处，并调高音量。"></picture>

说明面板包含什么，例如列表、表格、图表或看板，页面由本库生成。此功能是实验性的，并非所有聊天程序都能显示面板；在不能显示的程序中，助手会以文本形式收到同样的数据。[如何制作面板](panel-zh.md)。

## 它负责什么

<p>
<a href="window.md"><picture><source media="(prefers-color-scheme: dark)" srcset="img/card-ask-dark.png"><img width="270" src="img/card-ask-light.png" alt="用户的同意。等到用户接受，然后执行一次。"></picture></a>
<a href="actions.md"><picture><source media="(prefers-color-scheme: dark)" srcset="img/card-undo-dark.png"><img width="270" src="img/card-undo-light.png" alt="逐个字段撤销。只恢复它修改过的内容，更新的修改会保留。"></picture></a>
<a href="settings.md"><picture><source media="(prefers-color-scheme: dark)" srcset="img/card-keep-dark.png"><img width="270" src="img/card-keep-light.png" alt="避免覆盖。如果期间有内容发生变化，必须先重新查看。"></picture></a>
<a href="panel-zh.md"><picture><source media="(prefers-color-scheme: dark)" srcset="img/card-panel-dark.png"><img width="270" src="img/card-panel-light.png" alt="聊天中的面板。你的应用的一个小页面。实验性。"></picture></a>
<a href="window.md"><picture><source media="(prefers-color-scheme: dark)" srcset="img/card-history-dark.png"><img width="270" src="img/card-history-light.png" alt="历史记录和活动。谁在何时做了什么，可直接显示在你的窗口中。"></picture></a>
<a href="app-guide-zh.md"><picture><source media="(prefers-color-scheme: dark)" srcset="img/card-guide-dark.png"><img width="270" src="img/card-guide-light.png" alt="应用指南。助手要用好应用，应当了解的内容。"></picture></a>
</p>

以上卡片中，只有“面板”和“应用指南”链接到中文页面。

此外还有[在聊天中同意](chat.md)、[为每个助手设置限制](settings.md)，以及[数据仅存于内存的应用](memory.md)（均为英文）。

## 工作原理

<picture><source media="(prefers-color-scheme: dark)" srcset="img/how-dark.png"><img src="img/how-light.png" alt="示意图：助手再启动一次你的应用，其中的 IA-Port 会检查每次调用，然后调用才能到达你的数据。同时打开的应用窗口是用户表示同意的地方。无需托管任何服务，也无需账号。"></picture>

本库会为你的应用加上命令行和本地 MCP 服务器。它不含任何网络代码，也不需要辅助程序：助手启动的就是你自己的可执行文件。任何能运行命令或支持 MCP 的助手都可以使用。如果你的应用已经能自行保存、检查和撤销，[这一页](own-rules.md)说明了应当关闭哪些功能（英文）。

## 开始使用

```sh
cargo add asobu-ia-port
cargo add serde --features derive
```

如果使用 Python，请运行 `python -m pip install asobu-ia-port`，并按照[它的指南](python-zh.md)操作。以下是一个完整的 Rust 应用，四种操作各有一个：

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

在终端中试一试：

```sh
cargo run -- ai add text="Buy milk"
cargo run -- ai list
```

连接助手之前，请把 `notes.json` 和 `notes.ia-port` 改为完整路径，在 Windows 上不要放在 `AppData` 中，否则助手看到的数据可能与用户的不同。然后在它的 MCP 设置中填写程序的完整路径和一个参数 `mcp`。**[15 分钟接入你的应用](start-zh.md)**会逐步说明：文件、用户表示同意的窗口，以及如何编写操作。

## 它不能防范什么

- **以同一用户身份运行的其他程序。** 它们可以读取你的文件，或代替用户回答。
- **谎报名称的助手。** `access` 只是用来保持条理，不是安全措施。
- **你自己的操作所做的事和返回的内容。** IA-Port 只隐藏你标记为机密的内容，而且仅限于它自己的文件和请求。你的数据文件中仍然保存着这些内容，返回它们的操作也会将其泄露。请同时标记参数和存放它的字段。
- **磁盘上的旧值。** 撤销功能会保留旧值，标记为机密的除外。使用 `Memory` 时不会保留。
- **你的操作自行创建或重命名的文件。** 它们不会恢复原状。
- **同一个文件被应用的两个版本使用。** 旧版本会丢掉它不认识的字段。在你的类型上加 `#[serde(deny_unknown_fields)]`，旧版本就会拒绝打开。

## 常见问题

- **它能看到我的账号或 API 密钥吗？** 不能。助手的程序在你的电脑上打开应用，IA-Port 不会索取这两者。但应用返回的内容会发送给该助手所属的公司。
- **它会消耗 token 吗？** IA-Port 不会。助手读取操作说明和回答时会消耗，所以两者都应尽量简短。
- **助手越界时，靠什么阻止？** 它只能使用你声明的操作，每个操作都属于[四种之一](#重要的事先征得同意)。另请阅读[它不能防范什么](#它不能防范什么)。

## 更多内容

- **制作你的应用：**[应用指南](app-guide-zh.md)。英文页面：[用户的一侧](window.md)、[操作详解](actions.md)、[设置](settings.md)。
- **助手：**[测试过哪些助手，以及各自的表现](assistants.md)（英文）。
- **关于本库：**[代码结构](code.md)、[用其他语言编写 IA-Port](other-languages/README.md)（均为英文）。

## 当前状态

Rust 版从 1.0 起，在 2.0 之前，名称和错误代码的含义保持不变。Python 版较新：在 0.x 阶段，名称可能改变，而且[还缺少一些功能](../python/README.md#what-it-does-not-have-yet)（英文）。后续版本可能增加内容，也可能调整消息的措辞。面板是实验性功能。需要 Rust 1.89 或 Python 3.11。MCP 修订版 2026-07-28，并支持 2024-11-05 至 2025-11-25 的客户端；仅支持工具和面板页面，不支持其他资源、提示词、进度或订阅。Windows 上没有控制台的程序也能使用。适用于 Windows、Linux 和 macOS，自动化测试在三个系统上均通过。只有 Windows 还经过手动测试，使用了真实的控制台、图形窗口和[三个助手](assistants.md)（英文）；Python 版只用其中一个测试过。

## 许可证与支持

MIT 许可证，见 [LICENSE](../LICENSE)。免费，并将一直免费。如果它对你有用，可以[请我喝杯咖啡](https://ko-fi.com/aasobu)。
