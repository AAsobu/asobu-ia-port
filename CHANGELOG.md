# Changes

## 1.1.1 - 2027-01-02

- When the chat answers in place of your app, for example because it did not let a click through, the panel says so, and that the person can ask the assistant in writing. `chat_answered` in `words` says it in another language, and a page of your own has `from` and `says` in `problem`.
- [When the chat asks for permission](docs/panel.md#when-the-chat-asks-for-permission) explains what the person may see.

## 1.1.0 - 2027-01-02

- Experimental: a panel, [a page of your app](docs/panel.md) that some chats show. Make it of parts, without HTML, with `Part`: lists, tables, charts, boards, buttons and other controls. Or write the page yourself, with `Panel`. The library announces it, gives it the data, uses your actions and says what waits for a yes.
- The page about panels is also in [Spanish](docs/panel-es.md) and [Chinese](docs/panel-zh.md).
- If a click on a panel gets no answer, the page says so, and trying again does nothing twice.
- `Port::check_panels`, for a test of your app, says whether the data has what the parts show.
- New examples: `sales` and `cards`, made of parts, and `editor`, with a page of its own. The example `panel` is now made of parts too.
- With a panel, `wait` waits, and clicks are answered meanwhile. `changes` and `wait` tell the assistant what came through the page.
- A no in the chat that comes late counts also if something else was called in between.

## 1.0.1 - 2026-12-31

- `wait` with an older `since` no longer ends because of the request that this assistant made itself. The person's answer, a change by others and a window that was opened again still end it.
- `needs_person` says from which `mark` to wait, so an answer that comes first is not missed.
- When an assistant asks to undo something, the person reads sentences: what comes back, what goes away and what changes. Before, it was JSON with internal names. It also says which secret fields stay as they are.
- The guide says not to keep data in `AppData` on Windows: some assistants' programs get another one.

## 1.0.0 - 2026-12-30

The first version.

- Actions of four kinds: `read`, `change`, `ask`, which needs the person's yes, and `person_only`.
- Two ways in for an assistant: a command line and a local MCP server, from your own executable. No network code.
- The person's side, in your window or in a terminal: requests, saying no for good, undo, history and who is connected. For a terminal, the console is ready to use.
- An assistant is told where the person answers, and to wait for it where it can.
- `Saved` for data in a file, `Memory` for data that lives in a window, and `State` for your own way.
- Optional: a yes in the chat, a store of your own, limits for each assistant, other words, and following the app.
- For apps that already have their own rules, [a page](docs/own-rules.md) about what to turn off, `Call::args` with all the arguments, and the name `revision` free if the port does not check it.
- Over MCP, `wait` also tells an answer to a request of the app that came before it was called.
- An empty `revision` (`null`) is refused: before, the change was done without checking it.
- Where `wait` cannot wait, as with the panel, it says so instead of only answering at once.
- Short guides in Spanish and Chinese.
- Experimental, only as an example: a panel in the chat, `examples/panel`. It may change or go away. A chat may not pass a click on to the app.

Good to know:

- Needs Rust 1.89. On Windows, Rust also needs the C++ build tools of Microsoft.
- A later version may add words of its own. If your app already uses one of them with `Options::words`, it will not start until you choose another. New words will be listed here.
- Folders written by the test copies before this one, without a version in `key`, give `other_version`. Delete them with the app closed: undo and history are lost, not your data.
