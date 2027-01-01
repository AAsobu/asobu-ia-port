# A page of your app in the chat, experimental

Some chats can show a small page of your app, such as a list to tick or an editor. You write the page, and the library does the rest. It is optional: an app without one does not change, and a chat that cannot show pages gives the same data as text. It may still change in a later version.

## The shortest one

```rust
.panel(Panel::new("list", include_str!("tasks.html")).can("mark"))
```

`list` is one of your `read` actions: when an assistant uses it, the chat shows the page. `mark` is another action that the page may use. Your `main` stays as it is, with `run_from_args`.

```html
<ul id="list"></ul>
<p id="note"></p>
<script>
iaPort.start({
  data(d) {
    list.replaceChildren(...d.tasks.map((t) => {
      const li = document.createElement("li");
      li.textContent = t.title; // As text, never as HTML: an assistant can write it.
      li.onclick = () => iaPort.call("mark", { number: t.number, done: true });
      return li;
    }));
  },
  state(s) { note.textContent = s.problem ? s.problem.message : s.busy ? "Saving…" : ""; },
});
</script>
```

Two examples: [`panel`](../examples/panel/main.rs), a list of tasks, and [`editor`](../examples/editor/main.rs), with sliders, clips to drag and an export that needs a yes.

## What the page has

| | |
|---|---|
| `iaPort.start({data, state})` | Call it once. `data` gets what your action returned, at the start and each time it is read again. `state` gets what is going on |
| `iaPort.call(action, args)` | Uses an action. It gives a promise with `{ok, data}` or `{ok: false, code, message}`. The `revision` goes by itself |
| `iaPort.later(key, action, args)` | For what moves, such as a slider. Only the last value of each `key` is sent, once it has been still for 0.3 seconds |
| `iaPort.refresh()` | Reads again |
| `iaPort.every(seconds)` | Reads by itself every so often, until a reading fails. `0` stops it. Off at first: some chats ask the person about each reading |
| `iaPort.readOnly` | Whether this connection can only read |

What `state` gets:

- `busy` and `reading`: something is being done, or read.
- `waiting`: the actions that wait for the person's yes, as `{action, where: "app"}`. They answer in your window or console.
- `problem`: what went wrong last, or `null` once something else works or the page is read again with `refresh`, as `{code, action, message, repeat}`. `repeat` is a function if it makes sense to try the same again. Show a button for it. With `window_closed` there is also `where`: `"chat"` if the person can ask for it in the chat, or `"closed"` if they have to open your app.

Names of the chat's theme, such as `--color-text-primary`, are set as CSS variables if the chat gives them. Use your own colours after the comma, and `light-dark()` for both themes.

## When a click does not arrive

The chat's program decides whether a click goes on to your app, and may stop it without saying why. The library cannot change that, and does not try. What it does:

- **It is noticed.** `problem` says that the app did not answer, and what the chat said, if anything.
- **The page goes back to the truth.** `data` is called again with what the app said last, and then the app is read again. So draw only from `data`, and never as if a click had already worked.
- **Trying again is safe.** Each click has a number. If it did arrive and only the answer was lost, your app gives the same answer and does nothing twice. It is never repeated by itself: the person presses.

The numbers are remembered while the conversation's process lives, for the last 50 clicks. After that, it is the `revision` that stops an old click, so do not turn it off in an app with a panel.

## A click is not a yes

What comes from a page goes the same way as any call: limits, `revision`, permissions, undo and history. An `ask` action still waits for the person in your window or console. Once they say yes, the open page sends the same call again, once. It looks for that answer for 10 minutes. After that, or if it cannot look, `problem` says to press again once they have answered.

- **The history says `panel`** instead of `mcp`. That is for reading it, not for trusting it: it depends on the chat's program.
- **The assistant is told.** `by` is the name of the chat's program for a click too, so `changes` adds `via`: `panel` to what came through a page, and `wait` says so if the last change in the history came that way. What your app saves by itself is not in the history, so `wait` also says that it may not be what changed just now. Both tell the assistant that it was probably the person, but that it is not proof.
- **Limits by way in.** With [`access`](settings.md), a page can do only what both `panel` and `mcp` can.
- **Several panels in one app.** Each page uses only the actions of its own `can`, but it is the page that keeps to that. What the port checks is that some panel has the action.
- **A yes in the chat** is never asked for a click. With no window open, the person can ask for it in the chat. This needs a chat that keeps your page to the actions it was given, as MCP Apps says: one that let a page use the assistant's own actions would also let it answer that question. Your page is yours, but if that worries you, leave [`yes_in_chat`](chat.md) off.

## Good to know

- The page can load nothing from the internet. Put your styles, code and pictures in the file.
- What your action returns is seen by the chat and the assistant too. Do not return secrets, and do not ask for them in a page.
- Use names or numbers that stay with each thing. With a place in a list, a click just after the list moved can be meant for another one.
- `iaPort.call` sends first what `iaPort.later` still had.
- While the assistant waits with `wait`, clicks are answered. If you carry the messages yourself, with `Port::mcp` or `Port::session`, `wait` answers at once instead. A click on an action that takes long makes `wait` last longer too.
