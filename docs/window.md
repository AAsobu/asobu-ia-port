# The person's side

`port.desk()` gives it. Keep it while your window is open. If another window of the app is open, it fails with `window_open`. Its type is `Desk<App>`, if you pass it around. In code for any state, write `S: State + 'static`.

## In a terminal

`port.desk()?.console().run(&mut app)?` has it all made. The person sees the requests in the terminal and types `yes` or `no`, or with its number, `yes 1`, if several wait. There are also `never 1` (no to everything that action asks), `allow 2` (takes that back), `undo`, which says what it undid, and `quit`. When a request comes and after a yes or a no, only what still waits and what was just answered is shown. Enter alone shows everything, and who is connected if that changed. After a yes, a line says that it is not done yet: the assistant has to call again, and the person may have to go and tell it. A request shows itself as soon as it comes, and what was half typed is still there. An answer without a number is for the only request on the screen when they press Enter, if it has been there for 0.8 seconds, so they should look before pressing it. If another came or that one went, it is not used, and they see what there is now. After that, nothing new shows itself for 20 seconds: an assistant that asks all the time cannot keep them from answering. Show your state with `.show(...)`, add commands with `.command(...)` and change the texts with `.words(...)`: [`examples/todo.rs`](../examples/todo.rs) is a complete app. Your commands get the whole desk, which can also accept, so what they do with it is up to you. `run` fails with `no_person` outside a terminal, so nobody accepts through a pipe; an assistant that can use a whole terminal could still type there. `run_with`, for tests or a terminal of your own, does not check who is there.

## In your own window

| For | Use |
|---|---|
| Saving what the person does | `desk.change(&mut app, "add", \|app\| { ...; Ok(()) })`. The text is only a label for the history |
| Showing the state | `desk.reload(&mut app)` first: an assistant may have changed it. What `app` had and was not saved is lost |
| What is waiting | `desk.requests()`: show `r.action` and `r.text()` in full, and `r.reason` as the assistant's own words. `r.asked_by()` has the names of all who asked for exactly the same: one yes is good for one call, by any of them |
| Answering | `desk.accept(&r.id)` or `desk.reject(&r.id)`. Accepting runs nothing: the assistant has to call again. After a no, asking exactly the same gives it `rejected_by_person` until the desk closes, and the person is not asked |
| Undo | `desk.undo(&mut app, None)` undoes the last change, by anyone. It returns the names of the secret fields that it had to leave as they are, almost always none. `desk.undo_list()` gives the ids for `Some(id)` |
| What to draw | `desk.connections()`, `desk.activity()`, `desk.history(50)` |
| When to draw again | `desk.changed_since(&mut mark)`, with `mark` starting as `Mark::default()` |

All of these but `changed_since` return a `Result`, and nothing fails quietly: an id that is gone or having nothing to undo is an `Err`. In a loop, print it (`println!("{e}")`) and go on. A request stays on the list until it is used, runs out or the desk closes; `r.answer` says how it is. Only `Answer::Accepted` is a yes: treat any other, also one that a later version adds, as no yes.

`desk.change` reads the file again before running your code. Your code gets `&mut App`, runs once, and can fail: then nothing changes. If it changes nothing, there is nothing to undo.

Text from an assistant can carry characters that hide or reorder what is around it, or that a console obeys. `r.text()`, `r.reason` and `r.by` are already safe; `r.reason` is empty if it gave none. Pass anything else through `asobu_ia_port::visible(...)` before showing it.

- **Say how an assistant comes in.** Before opening your window, answer `--help`, and any word you do not know, with a line in the terminal such as `An assistant starts this app with "ai" or "mcp".` An assistant may try `--help` first, and otherwise that opens another window.
- **Double clicks.** A yes counts only when `desk.requests()` has given the same requests for 0.8 seconds, so a second click cannot accept the next one, unread. Before that, `accept` fails with `too_soon` and nothing changes. In a window, enable the button with `desk.can_accept(&r.id)`.
- **While you draw.**
  - Call `requests()` only while you draw it, not while it is hidden: `changed_since`, a few times a second, says that something changed, but not that it is a request, so tell the person only that there may be something to see. `desk.waiting()` says how many wait for an answer, and does not count as showing them. The port cannot know that another window covers yours.
  - If your window can be minimized or has other pages, call `desk.hidden()` when the requests stop being on the screen. No yes counts until `requests()` gives them again, and then the 0.8 seconds start again. It is optional, and calling it many times is fine.
  - While a request is waiting, draw again a few times a second. If your window sleeps until something happens, the button would never turn on.
  - Show the whole text with the buttons under it, and let the list scroll as one. In a small box that scrolls by itself, somebody can accept without having seen the end.
  - Put names and reasons in quotes, also in the history. The assistant chooses both, and it can call itself `you`.
- **Enough of that.** A no is for one exact request. `desk.block(&r.action, None)` says no to everything that action asks, until the window closes. `desk.blocked()` lists it and `desk.unblock(&b.id)` takes it back: then it can be asked again, and it never becomes a yes.
