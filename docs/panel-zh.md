# 聊天中的应用页面（实验性）

[English](panel.md) · [Español](panel-es.md)

有些聊天程序可以显示你应用的一个小页面，例如编辑器，或可以勾选的列表。在哪些聊天程序中测试过，见[测试过的助手](assistants.md)（英文）。你只需说明页面包含什么，或者自己编写页面，其余由本库完成。这是可选功能：没有页面的应用不受影响；不能显示页面的聊天程序会以文本形式给出同样的数据。这项功能在以后的版本中仍可能改变。

<picture><source media="(prefers-color-scheme: dark)" srcset="panel-sales-dark.png"><img src="panel-sales-light.png" width="480" alt="名为 Shop sales（商店销售）的面板。可以选择 7 天或 30 天；有三个大号数字、一张显示每天订单数的折线图，以及一个商品表格，用条形显示每种商品的库存。Mug（马克杯）的条形为橙色，并标有 Low（偏低）。"></picture>

示例 [`sales`](../examples/sales.rs)，完全由组件构成。数据是虚构的。

如有出入，以[英文版](panel.md)为准。

本页的代码使用 Rust。在 Python 中，面板相同，只是写法不同，见[聊天中的面板](python-zh.md#聊天中的面板)。

## 使用组件，无需 HTML

需要本库的 1.1 或更高版本：`cargo add asobu-ia-port@1.1`。面板也是在 `Port` 上声明的，写在各个操作之后、`.build()` 之前。以下是一个完整的 `src/main.rs`，这个 Notes 的操作比[入门指南中的版本](start-zh.md)少：

```rust,no_run
use asobu_ia_port::{Arg, Fail, Panel, Part, Port, Saved, change, read, serde_json::json};
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize)]
struct Notes {
    notes: Vec<String>,
}
type App = Saved<Notes>;

fn port() -> Result<Port<App>, Fail> {
    Port::new("notes", env!("CARGO_PKG_VERSION"), "notes.ia-port")
        .guide("Short notes, in order.")
        .action(read("list", "All the notes.").run(|app: &App, _| {
            let rows: Vec<_> = app.notes.iter().map(|text| json!({ "text": text })).collect();
            Ok(json!({ "notes": rows }))
        }))
        .action(change("add", "Adds a note.").arg(Arg::text("text").required().max(500)).run(|app: &mut App, call| {
            app.notes.push(call.text("text")?.to_owned());
            Ok(json!({}))
        }))
        .action(change("remove", "Removes the note with this text.").arg(Arg::text("text").required()).run(|app: &mut App, call| {
            let text = call.text("text")?;
            let at = app.notes.iter().position(|n| n == text);
            app.notes.remove(at.ok_or_else(|| Fail::new("no_such_note", "There is no note with that text."))?);
            Ok(json!({}))
        }))
        .panel(Panel::parts("list", [
            Part::list("notes", [Part::row([Part::text("{text}"), Part::button("remove", "Remove")])]),
            Part::field("add", "text").label("New note"),
        ]))
        .build()
}

fn main() -> Result<std::process::ExitCode, Fail> {
    let mut app = Saved::open("notes.json", Notes::default())?;
    let port = port()?;
    if let Some(code) = port.run_from_args(&mut app) {
        return Ok(code);
    }
    port.desk()?.console().run(&mut app)?;
    Ok(std::process::ExitCode::SUCCESS)
}
```

`list` 是一个 `read` 操作：助手使用它时，聊天中会显示面板，内容就是它返回的数据。`remove` 和 `add` 是另外两个操作，`text` 是 `add` 的参数。`main` 仍使用 `run_from_args`，无需改动。

### 在聊天中查看

示例中的文字是英文，屏幕上也会显示英文。

1. **构建并连接应用**，方法与[其他应用](start-zh.md)相同，见入门指南的第 4 步。如果之前已经连接，请先关闭正在使用它的程序再构建，然后重新连接，或重新启动聊天程序：它只在连接时查询你的应用有什么。
2. **在新对话中输入：** “显示我的笔记。”助手会使用 `list`，面板会出现在它的回答中：你的各条笔记，每条都带有 `Remove`（删除）按钮；还有一个用来写新笔记的输入框 `New note`（新笔记），旁边是 `Send`（发送）。没有笔记时，会显示 `Nothing here.`（这里什么都没有）。
3. **在那里添加一条笔记。** 它应当出现在列表中。

如果只显示文本：

- **助手使用 `list` 了吗？** 如果没有，请直接说出这个操作的名称，让助手使用它。
- **你的应用有面板吗？** 在应用的文件夹中运行 `cargo run -- ai help`，其中的 `rules` 应当包含 “came through the app's page”（通过应用的页面传来）。如果没有，说明缺少 `.panel(...)`。如果有，请确认聊天程序启动的是同一个可执行文件，然后重新连接。
- **如果以上两点都没有问题，可能是这个聊天程序不显示页面。** [有些聊天程序不显示](assistants.md)，终端则无法显示。这不是故障：请用文字提出要求，或换一个聊天程序。

### 组件

- **带花括号的文本会显示数据：**`"{done} of {total}"`。用点号可以取得某项内部的数据：`"{owner.name}"`。在列表、表格或看板中，使用的是每一行自己的字段名。
- **一个控件对应一个操作和它的一个参数。** 控件的限制和选项就是该参数的限制和选项，不必写两遍。其他必需参数（这里是 `remove` 的 `text`）取自同名的数据，或由 `.with("number", 1)` 指定。
- **请用不会改变的内容来标识一行，** 例如它自己的编号，绝不要用它在列表中的位置。删除一行后，位置会改变，已经发出的第二次点击就会落到另一行上。示例中使用的是文本：文本相同的两条笔记视为同一条。
- **面板只能使用其组件中写明的操作，不能使用其他操作。** 标记为机密的参数不能用在组件中。

| 用于显示 | |
|---|---|
| `Part::heading(text)`、`Part::text(text)` | 标题；一行文字。`.dim()` 使文字颜色变淡 |
| `Part::figure(text, label)` | 一个大号数字 |
| `Part::bar(name)` | 显示数量所占的比例，满值为 100，也可用 `.max(50)` 或 `.max_from("total")` 指定。`.low(30, "Low")` 会在低于 30 时给出提示 |
| `Part::chart(list, x, y)` | 折线图，或用 `.bars()` 改为柱形图。点按图表可查看各个值 |
| `Part::table(list)` | 用 `.column(title, part)` 添加列。点击列标题可以排序 |
| `Part::list(list, parts)` | 每一行都使用相同的组件 |
| `Part::board(list, column, parts)` | 分列显示的卡片。`.option("todo", "To do")` 为每一列命名，`.moves("move_card")` 允许用户移动卡片 |
| `Part::row(parts)`、`Part::section(title, parts)` | 并排显示；放在一个标题之下 |

| 用于修改 | |
|---|---|
| `Part::button(action, label)` | 也可用于 `undo` |
| `Part::check(action, argument)` | 用于真假值 |
| `Part::choice(action, argument)` | 用于带选项的参数。`.option("week", "A week")` 为选项命名 |
| `Part::slider(action, argument)` | 用于带 `min` 和 `max` 的数字 |
| `Part::field(action, argument)` | 用于文本。初始为空；要修改已有的文本，请用 `.value_from("name")` |

每个控件都可以加上 `.label(text)`，并显示与其参数同名的数据，或 `.value_from(name)` 指定的数据。如果控件使用的正是为面板提供数据的那个操作，它会用另一个参数值重新读取，例如换一个时间段：请让这个操作也返回该参数的值。

等待同意的提示、点击未送达的提示以及 `Refresh`（刷新）都已内置。示例：[`panel`](../examples/panel/main.rs)，任务列表；[`sales`](../examples/sales.rs)，数字、图表和表格；[`cards`](../examples/cards.rs)，看板。

<picture><source media="(prefers-color-scheme: dark)" srcset="panel-cards-dark.png"><img src="panel-cards-light.png" width="600" alt="名为 Launch（发布）的看板，6 张卡片中已完成 1 张，分为三列：To do（待办）、In progress（进行中）和 Done（已完成）。每张卡片都写有负责人，并带有箭头。下方是用来添加新卡片的输入框，以及 Send（发送）和 Undo（撤销）按钮。"></picture>

`cards` 的看板。箭头可以把卡片移到另一列。

**如果名称写错了。** 操作或参数的名称有误时，`build` 会失败并指出是哪一个。数据的名称有误，则只有在有数据时才能发现：请在应用的测试中加入 `port.check_panels(&app)?`。在面板中，出错的组件会说明缺少什么，其余部分照常工作。`null` 或空列表不算错误。

**须知**

- 从 10,000 起，数字会带有分隔符。编号，或需要以其他形式书写的数字（例如价格），请以文本形式提供。
- 大于 9007199254740991 的 `integer` 不能用在控件中：页面会对它进行舍入。
- 长列表先显示 100 行，用户要求时再显示更多。
- `.words([("send", "Enviar")])` 可以把面板自带的文字换成另一种语言：`send`、`refresh`、`again`、`saving`、`reading`、`waits`、`read_only`、`empty`、`more`、`other`、`move_to`、`no_data`、`bad_data` 和 `revision_changed`。以下消息也可以按错误代码替换：`no_answer`、`window_closed`、`rejected_by_person`、`stale_request` 和 `not_known`。还有 `chat_answered`，用于聊天程序代替应用作出回答的情况，后面会接上聊天程序的说明（如果有）；如果不设置，就使用 `no_answer` 的文字。

## 使用你自己的页面

组件做不到的，可以自己编写页面：HTML，加上你的样式和代码。其余都一样。假设一个应用有任务列表和 `mark` 操作：

```rust,ignore
.panel(Panel::new("list", include_str!("tasks.html")).can("mark"))
```

`can` 用来写明页面可以使用的其他操作，每个操作各写一个 `.can(...)`。

```html
<ul id="list"></ul>
<p id="note"></p>
<script>
iaPort.start({
  data(d) {
    list.replaceChildren(...d.tasks.map((t) => {
      const li = document.createElement("li");
      li.textContent = t.title; // 作为文本，绝不作为 HTML：内容可能由助手写入。
      li.onclick = () => iaPort.call("mark", { number: t.number, done: true });
      return li;
    }));
  },
  state(s) { note.textContent = s.problem ? s.problem.message : s.busy ? "Saving…" : ""; },
});
</script>
```

示例：[`editor`](../examples/editor/main.rs)，包含滑块、可拖动的片段，以及需要用户同意的导出。

<picture><source media="(prefers-color-scheme: dark)" srcset="panel-editor-dark.png"><img src="panel-editor-light.png" width="520" alt="视频编辑面板，视频名为 A trip to the coast（海岸之旅）。上方是片段 Sunrise（日出）的预览画面。下方是排成一行的四个片段、调整时长和音量的滑块，以及 Move earlier（前移）、Move later（后移）、Undo（撤销）和 Export（导出）按钮。"></picture>

滑块调整的是带边框的片段。

## 页面可以使用什么

| | |
|---|---|
| `iaPort.start({data, state})` | 只调用一次。`data` 在开始时和每次重新读取时收到你的操作返回的内容。`state` 收到当前的状态 |
| `iaPort.call(action, args)` | 使用一个操作。返回一个 Promise，结果为 `{ok, data}` 或 `{ok: false, code, message}`。`revision` 会自动附带 |
| `iaPort.later(key, action, args)` | 用于连续变化的控件，例如滑块。对每个 `key`，只在值停止变化 0.3 秒后发送最后一个值 |
| `iaPort.show(args)` | 用其他参数重新读取，例如换一个时间段。没有写出的参数保持不变 |
| `iaPort.refresh()` | 重新读取 |
| `iaPort.every(seconds)` | 每隔指定的秒数自动读取一次，直到某次读取失败。`0` 表示停止。默认关闭：有些聊天程序每次读取都会询问用户 |
| `iaPort.readOnly` | 此连接是否只能读取 |

`state` 收到的内容：

- `busy` 和 `reading`：正在执行操作，或正在读取。
- `waiting`：等待用户同意的操作，形式为 `{action, where: "app"}`。用户在你的窗口或控制台中回答。
- `problem`：最近一次出错的情况，形式为 `{code, action, message, repeat}`；当其他操作成功，或页面用 `refresh` 重新读取后，变为 `null`。如果重试同一操作有意义，`repeat` 就是一个函数，请为它显示一个按钮。错误代码为 `window_closed` 时还有 `where`：`"chat"` 表示用户可以在聊天中提出要求，`"closed"` 表示用户必须打开你的应用。错误代码为 `no_answer` 时还可能有 `from`：`"chat"` 表示作出回答的是聊天程序，而不是你的应用，这时 `says` 是它的原话。这些内容来自外部，请只当作文本显示。

如果聊天程序提供了主题颜色等名称，例如 `--color-text-primary`，它们会被设为 CSS 变量。使用时，请在 `var()` 的逗号后面写上你自己的颜色，并用 `light-dark()` 适配两种主题。

## 当点击没有送达时

点击能否继续传到你的应用，由聊天程序决定；它可能拦下点击而不说明原因。本库无法改变这一点，也不会尝试。它所做的是：

- **能发现点击没有送达。** `problem` 会说明是没有任何回答，还是聊天程序代替应用作出了回答，并附上聊天程序的说明。它绝不会断言操作没有执行：页面无法区分点击被拦下和回答丢失这两种情况。
- **页面恢复为真实状态。** 先用应用最后一次给出的内容再次调用 `data`，然后重新读取应用。因此，请只根据 `data` 绘制页面，绝不要在点击生效之前就当作已经生效。
- **重试是安全的。** 每次点击都有一个编号。如果点击已经送达，只是回答丢失了，应用会给出同样的回答，不会重复执行。点击绝不会自动重复：要再按一次，只能由用户来按。

只要为这次对话启动的应用进程仍在运行，就会记住最近 50 次点击的编号。超出这个范围后，拦住旧点击的是 `revision`，因此有面板的应用请不要关闭 `revision` 检查。

### 当聊天程序请求许可时

有些聊天程序会先询问用户，然后才让页面使用你的应用的操作。2027 年 1 月在 Claude 桌面应用中看到的情况是：

- **在会询问的模式下，页面做的每件事都可能要询问，包括读取。** 面板在打开时和每次更改之后都会读取，因此一次点击可能带来好几次询问。同一件事也可能再次询问：在一次对话中，每次更改它都询问了。
- **在自动模式下没有询问，而有些点击没有传到应用。** 同一个操作可能这次通过，下次却不通过。

如果点击没有通过，用户可以用文字请助手来做，或者改用会询问的模式。允许什么由用户自己决定：不要建议用户关闭保护。

**这个许可属于聊天程序。** 它只是让点击传到你的应用，仅此而已。它不能代替 `ask` 操作所需的同意，你的应用仍然会询问。

`destructive(false)` 告诉聊天程序，这个操作不会删除或覆盖任何内容。只有确实如此时才这样写。它不保证点击能够通过：写了之后，仍有一些点击被拦下。

## 点击不等于同意

来自页面的调用与其他调用走同样的流程：限制、`revision`、权限、撤销和历史记录。`ask` 操作仍会等待用户在你的窗口或控制台中回答。用户同意后，打开着的页面会再次发送同一调用，只发送一次。页面最多会用 10 分钟持续查询用户是否已经回答。超过 10 分钟，或无法查询时，`problem` 会提示用户在回答之后再按一次。

- **历史记录中显示的是 `panel`**，而不是 `mcp`。这仅供参考，不能作为可信依据：它取决于聊天程序。
- **助手会得知。** 即使是点击，`by` 也是聊天程序的名称，因此 `changes` 会为通过页面传来的修改加上 `via`: `panel`；如果历史记录中的最后一次修改是这样来的，`wait` 也会说明。应用自行保存的内容不在历史记录中，因此 `wait` 还会说明，这未必就是刚刚发生的修改。两者都会告诉助手：这很可能是用户本人所为，但不能作为证明。
- **按调用来源设置限制。** 使用 [`access`](settings.md) 时，页面只能做 `panel` 和 `mcp` 都允许的事。
- **一个应用中的多个面板。** 每个页面只使用自己的 `can` 中写明的操作，但这一限制要靠页面自己遵守。IA-Port 只检查是否有某个面板包含该操作。
- **在聊天中同意：** 绝不会因为一次点击而在聊天中请求同意。没有打开的窗口时，用户可以在聊天中要求执行该操作。这样做的前提是，聊天程序按照 MCP Apps 的规定，把你的页面限制在获准使用的操作之内：如果聊天程序允许页面使用专供助手使用的操作，页面也就能自行回答征求同意的问题。页面是你自己的，但如果你担心这一点，请不要开启 [`yes_in_chat`](chat.md)。

## 编写页面须知

- **以下内容针对你自己编写的页面。** 组件已经做到了这些，只有[用什么来标识一行](#组件)需要你来选择。
- 请使用每一项自己固定不变的名称或编号，绝不要使用它在列表中的位置。
- 删除一项后，下一项可能正好移到双击的第二次点击之下。请忽略这次点击。
- 页面不能从互联网加载任何内容。请把样式、代码和图片都放在文件中。
- 你的操作返回的内容，聊天程序和助手也能看到。不要返回机密信息，也不要在页面中要求用户输入机密信息。
- `iaPort.call` 会先发送 `iaPort.later` 中尚未发送的内容。
- 助手用 `wait` 等待期间，点击仍会得到回答。如果由你自己用 `Port::mcp` 或 `Port::session` 传递消息，`wait` 则会立即返回。点击一个耗时较长的操作，也会使 `wait` 持续得更久。

继续阅读中文页面：[首页](zh.md)、[15 分钟接入你的应用](start-zh.md)、[应用指南](app-guide-zh.md)和 [Python 指南](python-zh.md)。链接到的其他页面均为英文。
