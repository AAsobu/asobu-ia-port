# How this library is arranged

For whoever wants to read or change the code of the port. To use it in an app you do not need this page.

Each file of `src/` starts by saying what it is for. This page follows one call from beginning to end, because that is what is hard to see file by file.

## The way of a call

1. **It comes in.** An assistant starts the app's program, and `Port::run_from_args` in `cli.rs` looks at how it was started. With `ai`, the same file reads one call from the command line. With `mcp`, `mcp.rs` reads messages, and `Session::tool` takes the call out of each one. Both end in `Port::call_from`.
2. **It finds its action** (`Port::call_from`, in `port.rs`). If the data is only in the memory of a window, and this process is not that window, `Inner::relay` in `mailbox.rs` hands the call over through a file. In the window, `Desk::serve` picks it up and starts step 2 again, now with the data at hand.
3. **It is let in or refused** (`Inner::dispatch`, which first calls `Inner::admit`). Here are the refusals that do not depend on the state: an action that is only for the person, the limits for each assistant, a connection that can only read, and wrong arguments. Actions of the kind `read` run right here, and that is the end for them.
4. **It takes its turn** (`Inner::change`). It takes a lock, so that two changes never run at once, reads the state again, and compares the `revision`. If the action is of the kind `ask`, this is where the person's yes is needed.
5. **It is done and saved** (`Inner::apply`). The action's own code runs. Then the new state is checked, the yes is used up, the note for undo is written and the state is saved, in that order. If anything fails before it is saved, the state goes back to what it was.
6. **It is answered.** The call goes on the activity list, and a change also in the history. `words.rs` puts the words that this app has chosen, and the answer goes out as JSON.

## Where a yes is decided

In one place: **`Gate::request`, in `requests.rs`**. An `ask` action gets there from `Inner::change`, and any other action that asks gets there when its code calls `need_yes` or `request`. It looks at one of two things:

- **A window or console is open.** It looks on the list of requests for one with exactly the same content. If there is none, it adds it, and the assistant gets `needs_person`. If there is one, its answer decides.
- **None is open.** If the app has turned on `yes_in_chat`, `Asking::request` in `chat.rs` looks at what was answered in that conversation. If not, the call is refused with `window_closed`.

The person's answer arrives by another way, which assistants cannot call: `Desk::accept` and `Desk::reject` in `desk.rs`, also when it is given in the console. A yes in the chat arrives at `Chat::call`, in `chat.rs`.

If you change any of this, four things have to stay true:

- A yes is only for what was shown. If the action, an argument or the text is different, it is another request.
- A yes is good once. `Gate::spend` takes it away **before** the change is saved: if the program is cut in between, the person is asked again and nothing runs twice.
- What cannot be read is not a yes. A damaged list counts as empty.
- Accepting runs nothing. The assistant has to call again.

## In what order to read it

1. `action.rs` and `options.rs`: what the author of an app writes.
2. `port.rs`: the way of a call. Start with `call_from`, then `dispatch`, `change` and `apply`.
3. `requests.rs`, and then `desk.rs`: the question and the answer.
4. `state.rs`, and then `saved.rs`: what the port asks from the state of an app, and how it is done with a file.
5. The rest, when you need it: `files.rs` for what is written to disk, `diff.rs` for undo, `mailbox.rs` and `memory.rs` for data in memory, `chat.rs` for a yes in the chat, `follow.rs` for waiting, and `console.rs` for the terminal.

The tests are in `tests/`: `port.rs` for the rules, `memory.rs` for data in memory, `chat.rs` for the chat, and `conformance.rs`, which runs the cases that every language has to pass.
