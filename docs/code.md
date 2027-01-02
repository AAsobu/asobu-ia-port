# How this library is arranged

For whoever wants to read or change the code of the port. To use it in an app you do not need this page.

Each file of `src/` starts by saying what it is for. This page follows one call from beginning to end, because that is what is hard to see file by file.

## Where things are

| For | Files in `src/` |
|---|---|
| What an app writes | `action.rs`, `options.rs`, `state.rs`, `port/builder.rs` |
| How calls come in | `cli.rs`, `mcp.rs`, and `mailbox.rs` from another process to a window |
| The path of a call | `port.rs`, `port/change.rs`, `port/undo.rs`, and `port/included.rs` for the actions that every port has |
| Asking the person | `requests.rs`, `chat.rs`, `desk.rs`, `console.rs` |
| Keeping the state of an app | `saved.rs`, `memory.rs` |
| What the port itself keeps | `files.rs`, `diff.rs`, and `store.rs` to keep it in another place |
| Waiting for news | `follow.rs` |
| A page in the chat | `panel.rs`, and `panel.js`, which goes inside the page |
| A panel made of parts | `part.rs` describes them and `pieces.html` draws them |
| Small pieces that the others use | `fail.rs`, `words.rs`, `util.rs` |

## The path of a call

1. **It comes in.** An assistant starts the app's program, and `Port::run_from_args` in `cli.rs` looks at how it was started. With `ai`, the same file reads one call from the command line. With `mcp`, `mcp.rs` reads messages, and `Session::tool` takes the call out of each one. Both end in `Port::call_from`. What comes from a page of the app goes first through `Inner::from_page`, in `panel.rs`, which never gives it a way to answer in the chat.
2. **It finds its action** (`Port::call_from`, in `port.rs`). If the data is only in the memory of a window, and this process is not that window, `Inner::relay` in `mailbox.rs` hands the call over through a file. In the window, `Desk::serve` picks it up and starts step 2 again, now with the data at hand.
3. **It is let in or refused** (`Inner::dispatch`, which first calls `Inner::admit`). Here are the refusals that do not depend on the state: an action that is only for the person, the limits for each assistant, a connection that can only read, and wrong arguments. Actions of the kind `read` run right here and go on to step 6.
4. **It takes its turn** (`Inner::change`, in `port/change.rs`). It takes a lock, so that two changes never run at once, reads the state again, and compares the `revision`. An `ask` action needs the person's yes now. Without it, the call ends here, and the assistant has to repeat it once the person has answered.
5. **It is done and saved** (`Inner::apply`, in the same file). The action's own code runs. Then, in this order, the new state is checked, the yes is used up, the note for undo is written (`Inner::note_undo`), and `State::save` saves it (for a file, in `saved.rs`). If anything fails, saving included, the state goes back to what it was. An action with `outside_state` is different: its yes is used up as soon as the port finds it, before anything is done outside, and there is no state to save.
6. **It is answered.** The call goes on the activity list, and a change also in the history. `words.rs` puts the words that this app has chosen, and the answer goes out as JSON.

## Where a yes is decided

In one place: **`Gate::request`, in `requests.rs`**. Every action that asks gets there through `Call::need_yes` or `Call::request`, in `action.rs`. `need_yes` is what stops the call if the answer is not a yes. `Gate::request` looks at one of two things:

- **A window or console is open** (`Gate::ask_in_window`). It looks at the list of requests. If the person has said no to everything of this kind, that comes first. If not, the answer of the request with exactly the same content decides. If there is no such request, it is added to the list, and the assistant gets `needs_person`.
- **None is open** (`Gate::ask_in_chat`). If the call came by MCP, the app has turned on `yes_in_chat` and the request is not `only_in_app`, `Asking::request` in `chat.rs` looks at what the person answered in that chat. In any other case the call is refused with `window_closed`.

An assistant cannot reach the code that writes the answer. In a window and in the console, it is `Desk::answer` and `Desk::block`, in `desk.rs`. In the chat, it is `Chat::call`, which reads what the chat program sent.

If you change any of this, four things have to stay true:

- A yes is only for what was shown. If the action, an argument or the text is different, it is another request.
- A yes is good once. It is taken away **before** the change is saved, by `Gate::spend` or, in the chat, by `Chat::call`. If the program is cut in between, the person is asked again and nothing runs twice.
- What cannot be read is not a yes. A damaged list counts as empty.
- Accepting runs nothing. The call has to arrive again.

## In what order to read it

1. `action.rs` and `options.rs`: what the author of an app writes.
2. `port.rs`, and then `port/change.rs`: the path of a call. Start with `call_from`, then `dispatch`, `change` and `apply`.
3. `requests.rs`, and then `desk.rs`: the question and the answer.
4. `state.rs`, and then `saved.rs`: what the port asks from the state of an app, and how it is done with a file.
5. The rest, when you need it: `files.rs` for what is written to disk, `port/undo.rs` and `diff.rs` for undo, `mailbox.rs` and `memory.rs` for data in memory, `chat.rs` for a yes in the chat, `follow.rs` for waiting, and `console.rs` for the terminal.

The tests are in `tests/`: `port.rs` for the rules, `memory.rs` for data in memory, `chat.rs` for the chat, `panel.rs` for a page in it, `parts.rs` for one made of parts, and `conformance.rs`, only in the repository, which runs the cases that every language has to pass.
