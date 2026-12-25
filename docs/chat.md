# Your app inside the chat

An assistant can use your app without any window: its program starts your executable with `mcp`, and that is all there is. This page is for apps that are only that, or that have a window or console which is often closed. If yours is always open, you do not need it.

## Only text

What the [guide](../README.md) says is enough. `todo mcp`, from the example, is already such an app. Some things to keep in mind:

- Keep the data with `Saved`. With `Memory`, the data lives in a window.
- Use full paths, because each program starts your app in another folder.
- Several chats can use it at once. Each one has its own process, and they take turns.
- The person reads what the assistant tells them, not what your app returned. Return short, clear data.
- Actions of the kind `ask` answer `window_closed` while nothing is open. For those, read on.

## Asking the person in the chat

```rust
.options(Options::new().yes_in_chat(true))
```

Your actions stay as they are. When one needs a yes and no window or console of your app is open, the program of the chat shows the question with a box, "Yes, do it once". It comes without a tick, and only sending it ticked is a yes. A yes is good for that one call, and it is never written down.

> **Who gives that yes.** It is whatever the program that started your app says. A normal chat asks the person. But anything that can start programs on this computer, also an assistant with a command line, can start your app, pass for a chat and answer yes. And a chat can be set up to answer by itself: some have hooks for that. Use it to avoid mistakes, not as protection. Your app cannot check it.

So it is off unless you turn it on. What cannot be taken back is better as `person_only`, or with `Request::new("...").only_in_app()`, which is never asked in the chat.

| What happens | The assistant gets |
|---|---|
| Yes | It is done, once. If it fails after that, the next call asks again |
| The person refuses | `rejected_by_person`. In that conversation, exactly the same is not asked again for a while (`permission_lasts`, 10 minutes). Something a bit different is |
| The question is closed, or sent without a tick. Most programs also close it when nobody answers in time | `not_answered`. Nothing was done. It is not a no: the next call asks again |
| The answer is a yes, but too late (`permission_lasts`) | Another question |
| What the question says changed before the answer | Another question, with what there is now. With an old `revision`, `revision_changed` |
| A window or console of your app is open | `needs_person`, and it is asked only there. Also if it opened before the answer |
| The program cannot ask, or the question has more than 3000 letters | `cannot_ask`. Some programs would cut a longer one |
| `--read-only`, or the command line | Never asked. As always |

- **It needs MCP 2026-07-28** and a program that says it can show forms (`elicitation`). With older ones, the answer is `cannot_ask`. Tested with the Claude desktop app.
- **The question** says your app, the action, the same as `r.text()` and, last and quoted, what the assistant says. Some programs show it in one paragraph, so put what matters in the summary. Your summary is shown as your words: what an assistant wrote goes in the `details`, which are quoted.
- **An assistant cannot answer with its arguments.** The answer travels apart, with an identifier that is good once, only in the conversation that asked, and only for the same call.
- **History** says where the yes was given: `yes_in` is `app` or `chat`.
- **Both ways in one app** work: the console of `todo` in a terminal, and `todo mcp` from a chat. The list of requests and `never` belong to the window or console; in the chat there is only the question.
- **`Port::session`.** If you carry the messages yourself, use one session for each conversation.

## A panel, experimental

Some chats can show a small page of the app. The library has nothing for that yet. [`examples/panel`](../examples/panel/main.rs) adds one by itself: a list of tasks to tick, where a click is never a yes. It may change or go away. Some programs may show only text instead of the page: it was seen once, following a Claude Code session from a phone with Remote Control. There, ask for things by writing.

The page decides how often it reads: here with a button, or every 10 seconds if the person turns that on. It is good for simple figures, not for many changes a second.

An app with a panel made like this one cannot wait with `wait`: it answers at once, because a click could not be answered meanwhile. So after a yes in the window or console, the person has to say so in the chat.
