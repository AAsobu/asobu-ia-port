# Asobu IA-Port Python 版简体中文指南

[English](../python/README.md) · [Español](python-es.md)

让用户自己的 AI 助手使用你的桌面应用，并由你的应用来执行规则。

它适用于用户在自己电脑上打开的程序：窗口程序、终端工具、打包好的 `.exe`。**它不适用于网页或服务器**：给予许可的，是坐在程序前面的那个人。

你来决定助手可以做什么。IA-Port 会为应用加上命令行和本地 MCP 服务器，并负责：

- **权限**：每个操作要么可以直接使用，要么需要用户同意，要么只能由用户本人执行。
- **避免覆盖**用户在此期间所做的修改。
- **撤销**：逐个字段撤销，不影响更新的修改。
- **历史记录**和**活动列表**，可以显示在你的窗口中。

它完全用 Python 编写，不会安装其他任何东西。它不含网络代码：助手会再启动一次你自己的程序。任何能运行命令或支持 MCP 的助手都可以使用。需要 Python 3.11 或更高版本。

本指南足够入门。其余内容大多为英文；如有出入，以[英文版](../python/README.md)为准。另有 [Rust 版](zh.md)。

## 10 分钟接入你的应用

**1. 安装。** 在终端中进入应用的文件夹，运行：

```powershell
py -m venv .venv
.venv\Scripts\python -m pip install asobu-ia-port
```

在 Linux 和 macOS 上，请使用 `python3 -m venv .venv` 和 `.venv/bin/python`。

**2. 编写应用。** 以下是一个完整的应用 `notes.py`：

```python
"""Short notes. You use it in this console, and an assistant can use it too."""

from dataclasses import dataclass, field
from typing import Annotated

from asobu_ia_port import Arg, Port, Saved, data_folder


@dataclass
class Notes:
    notes: list[str] = field(default_factory=list)


port = Port("notes", "1.0", Saved(data_folder("notes") / "notes.json", Notes), guide="Short notes, in order.")


@port.read("list")
def all_notes(app: Notes):
    """All the notes."""
    return {"notes": app.notes}


@port.change
def add(app: Notes, text: Annotated[str, Arg(max=500)]):
    """Adds a note at the end."""
    app.notes.append(text)


@port.ask
def clear(app: Notes):
    """Removes every note."""
    app.notes.clear()


port.person_only("print", "Prints the notes. In the File menu.")

if __name__ == "__main__":
    port.run(show=lambda app: app.notes)
```

- **你的数据**可以是 dataclass，也可以是由普通 JSON 构成的 `dict` 或 `list`。请写明其中的类型，例如 `list[str]` 或 `list[Task]`。`Saved` 把数据保存在一个 JSON 文件中，该文件会在第一次修改时创建。如果文件已存在但无法解析，所有操作都会失败并返回 `bad_file`，文件保持原样。
- **`data_folder("notes")`** 是用户个人目录中专供这个应用使用的文件夹，在 Windows 上为 `C:\Users\you\.notes`。请使用它或其他完整路径，因为助手可能从任何文件夹启动你的应用。**在 Windows 上，请不要把数据放在 `AppData` 中**：Windows 会为某些助手的程序提供另一个 `AppData`，用户和助手看到的数据就会不同。IA-Port 把自己的文件放在你的文件旁边的 `notes.ia-port` 中。
- **每个操作**都是一个普通函数。助手会读取它的 docstring，而类型注解决定了助手可以发送什么。
- **`guide`** 是助手应当了解的应用信息。简单的应用一句话就够了；其他应用请看[如何编写](app-guide-zh.md)。

**3. 试一试。**

```powershell
.venv\Scripts\python notes.py ai add text="Buy milk"
.venv\Scripts\python notes.py ai list
```

要查看权限的效果，请在另一个终端运行 `.venv\Scripts\python notes.py`，那是用户的一侧。执行 `ai clear`，在用户一侧回答 `yes`，然后再执行一次。

每个回答都是一行 JSON：`{"ok": true, "data": ..., "revision": ...}` 或 `{"ok": false, "error": {"code": ..., "message": ...}}`。`ai help` 会告诉助手它需要的一切。Windows PowerShell 5 会去掉参数内部的引号，因此带引号的文本要这样传递：

```powershell
'{"text": "Read \"Dune\""}' | .venv\Scripts\python notes.py ai add --json -
```

**4. 连接助手。** 助手的 MCP 设置需要一个命令及其参数。请使用完整路径，以及虚拟环境中的 Python：这样就不需要激活虚拟环境。

```json
{
  "command": "C:\\path\\to\\your\\app\\.venv\\Scripts\\python.exe",
  "args": ["C:\\path\\to\\your\\app\\notes.py", "mcp"]
}
```

如果某个连接绝不应修改任何内容，请在末尾加上 `"--read-only"`。

## 四种操作

| | 效果 |
|---|---|
| `@port.read` | 直接执行。它得到的是一份副本，不会意外修改数据 |
| `@port.change` | 执行并保存，可以撤销 |
| `@port.ask` | 用户接受之前什么都不做。接受后，助手再次调用，操作执行一次。同意只对该操作、这些参数和当时显示的内容有效 |
| `port.person_only(name, help)` | 永远不会执行。助手只能告诉用户在哪里操作，所以请写明它在应用中的位置 |

操作的第一个参数是你的数据。请在其中修改数据，并返回助手应当知道的内容，也可以什么都不返回。IA-Port 会加上 `help`、`status`、`requests`、`changes`、`undo` 和 `wait`。

- **要拒绝**，请使用 `raise Fail("no_such_note", "There is no note 7.")`。助手会看到这两项内容，任何修改都不会被保存。
- **要准确说明询问的内容**，请提供一个函数：`@port.ask(request=lambda app: Show(f"Remove {len(app.notes)} notes", app.notes))`。请不要在其中放入机密。
- **只在某些情况下询问**：给 `change` 操作加上参数 `call: Call`，在需要同意的情况下，先调用 `call.need_yes("Remove 12 notes")`，再做其他任何事，也不要在此之前启动线程。如果有一部分无需同意即可完成，请使用 `call.request(...)`，它不会中断你的代码：只有结果为 `"accepted"` 时，才执行需要同意的那部分；如果结果为 `"pending"`，请在返回内容中说明还有什么没有完成。`call.reason` 是助手自己写的理由。
- **对于不属于应用数据的操作**，例如发送内容或打开某个程序，请使用 `outside=True`。这类操作无法撤销，因此请考虑使用 `ask`。
- **机密**：请用 `Arg(secret=True)` 标记参数，并用 `Port(..., secrets=["token"])` 标记保存它的字段。两处都要标记。你自己的文件中仍会保存这项机密。

## 用户的一侧

**在终端中**，`port.run()` 就够了。`show` 决定显示哪些数据。

**有窗口时**，请提供一个函数：`port.run(window)`。它会得到 `desk`，函数结束时程序也随之结束。[`examples/window.py`](../python/examples/window.py) 就是用 tkinter 编写的同一个应用。不需要线程：每秒查看几次即可。

```python
def tick():
    root.after(200, tick)
    if desk.changed():
        draw(desk.read())          # 助手可能已经修改了数据
    for r in desk.requests():      # 只在用户能看到它们时
        ...                        # 完整显示 r.text，然后是按钮：
                                   # desk.accept(r.id)、desk.reject(r.id)、desk.block(r.action)
```

- **只用这种方式保存**，并在其中进行修改。它会先重新读取数据，因此你和助手不会互相覆盖：

  ```python
  with desk.change("add") as app:
      app.notes.append(text)
  ```

- **接受请求并不会执行任何操作**：助手必须再次调用。窗口关闭后，请求和许可随之失效。
- 请求在屏幕上显示 0.8 秒之后，同意才有效，以免第二次点击接受了尚未阅读的内容。
- `r.reason` 和 `r.asked_by` 是助手自己写的内容。显示时请加上引号。
- `desk.connections()` 给出当前通过 MCP 连接的助手，`desk.activity()` 给出最近 20 次调用。其中的名称由助手自己提供，没有经过核实。
- `desk.undo()`、`desk.changes()` 和 `desk.history()` 也是供用户使用的。

## 聊天中的面板

有些聊天程序可以显示你应用的一个小页面，用户可以在其中勾选或移动内容。这是实验性功能，在以后的版本中可能改变。

面板从 X.Y.Z 版开始提供。如果你安装的是更早的版本，请先关闭正在使用你的应用的程序，再运行 `.venv\Scripts\python -m pip install -U asobu-ia-port`。

在上面的应用中，请在导入的名称里加上 `Part`，把 `list` 操作换成下面的写法，并把面板写在所有操作之后、`if __name__` 之前：

```python
@port.read("list")
def all_notes(app: Notes):
    """All the notes."""
    return {"notes": [{"text": text} for text in app.notes]}

port.panel("list", [
    Part.list("notes", Part.text("{text}")),
    Part.field("add", "text", label="New note"),
])
```

助手使用 `list` 时，聊天中会显示各条笔记和一个用来添加新笔记的输入框。聊天程序只在连接时查询你的应用有什么：修改面板后，请重新连接。不能显示页面的聊天程序会以文本形式给出同样的数据。

**要确认面板是否正常**，请在新对话中输入：“显示我的笔记。”如果只显示文本，请运行 `.venv\Scripts\python notes.py ai help`，其中的 `rules` 应当包含 “came through the app's page”（通过应用的页面传来）。如果不包含，说明缺少面板，或安装的版本较早。如果包含，问题就在聊天程序一侧，请看[需要检查什么](panel-zh.md#在聊天中查看)。

- **带花括号的文本会显示数据**，例如 `"{done} of {total}"`。在列表、表格或看板中，使用的是每一行自己的字段名，因此每一行应当是 `dict` 或 dataclass。
- **一个控件对应一个操作和它的一个参数**，并沿用该参数已有的限制和选项。其他必需参数取自同名的数据，或由 `fixed={"done": True}` 指定。请用不会改变的内容来标识一行，例如它自己的编号，绝不要用它在列表中的位置。
- **聊天程序可能会请求许可**：面板做的每件事，包括读取，它都可能先询问用户；它也可能拦下点击。这个许可属于聊天程序，不是 `ask` 操作所需的同意。[用户可以怎么做](panel-zh.md#当聊天程序请求许可时)。
- **点击永远不等于同意。** `ask` 操作仍会等待用户在你的窗口或控制台中回答。点击能做的事不会超出该对话中的助手所能做的范围，而且仅限于面板写明的操作。

| 用于显示 | 用于修改 |
|---|---|
| `Part.heading(text)`、`Part.text(text, dim=True)` | `Part.button(action, label)`，也可用于 `undo` |
| `Part.figure(text, label)` | `Part.check(action, argument)` |
| `Part.bar(name, max="total", low=(30, "Low"))` | `Part.choice(action, argument, options={"week": "A week"})` |
| `Part.chart(rows, x, y, bars=True)` | `Part.slider(action, argument)`，用于带 `min` 和 `max` 的参数 |
| `Part.table(rows, {"Product": part})`、`Part.list(rows, *parts)` | `Part.field(action, argument)`。要修改已有的文本，请加上 `value="name"` |
| `Part.board(rows, column, *parts, options=...)` | 同一个组件，加上 `moves="move_card"` |
| `Part.row(*parts)`、`Part.section(title, *parts)` | |

如果操作的名称写错了，程序不会启动，并会指出是哪一个。数据的名称写错，则只有在有数据时才能发现：请在应用的测试中调用 `port.check_panels()`。`words={"send": "发送"}` 可以把面板自带的文字换成另一种语言。

组件做不到的，可以自己编写页面：`port.panel("list", html=page, can=["add"])`。页面的内容在各种编程语言中都相同，见[使用你自己的页面](panel-zh.md#使用你自己的页面)。

示例：[`panel.py`](../python/examples/panel.py)，可以勾选的列表；[`cards.py`](../python/examples/cards.py)，看板。

## 它不能防范什么

- **以同一用户身份运行的其他程序。** 它们可以读取和修改你的文件，或代替用户回答。能运行任意命令的助手也属于这一类。
- **谎报名称的助手。**
- **你自己的操作所做的事和返回的内容。** 返回机密的操作会把它泄露出去。
- **磁盘上的旧值。** 撤销功能会保留旧值，标记为机密的除外。

## 继续阅读

中文：[应用指南](app-guide-zh.md)、[聊天中的应用页面](panel-zh.md)（示例为 Rust 代码）。

以下内容见英文的 [Python 指南](../python/README.md)：在聊天中同意、为每个助手设置限制、更换用词、仅存在于窗口中的数据、用 PyInstaller 打包，以及[尚未提供的功能](../python/README.md#what-it-does-not-have-yet)。

MIT 许可证。免费，并将一直免费。
