# What every version of the port does

An assistant must not notice in which language an app is written. This page is what it can count on, for whoever writes the port in another language or without a library. The same rules, as cases that a program can check, are in [`conformance/`](../../conformance/README.md), in the repository.

**Must** is the least that makes an app safe and understandable. **May** is optional: a small version without it is complete. What is not here is up to each language: how actions are declared, how the data is kept, what the window looks like, and the port's own files.

## Must: calls and answers

An assistant starts the app's own program again. A version has one of these two ways, or both:

- **Command line:** `yourapp ai [--name NAME] [--read-only] ACTION [arguments]`. Arguments are `name=value` or `--name value`, always converted to the declared type, or `--json '{...}'` alone. `--json -` reads the object from the standard input. A list is repeated: `tag=a tag=b`. Without an action, it is `help`. It writes one line of JSON and ends with 0 if the action worked, and with another number if not.
- **MCP:** `yourapp mcp [--read-only]`, over the standard input and output, one message for each line. Revision 2026-07-28. Only tools: each action is one, except the `person_only` ones, and with `--read-only` also except the ones that change something. The answer goes in `structuredContent`, and the same as text in `content`; `isError` says if it failed. An unknown tool is the error -32602 of MCP.

The answer is the same by both ways:

```json
{"ok": true, "data": {}, "revision": "of the state, if it has one", "warning": "only if something around it failed"}
{"ok": false, "error": {"code": "needs_person", "message": "For reading. It can change."}}
```

The assistant decides by `code`. Keys that it does not know are ignored, so a version can add others. All text is JSON in UTF-8, or in ASCII with `\u` escapes. Nothing else goes to that output.

In Rust, to carry calls in a way of your own, `port.answer(&port.call(...))` is this same JSON.

- **`help`** gives `app`, `guide`, `classes`, `rules` and `actions`, each with `name`, `class`, `help` and `arguments` (a JSON Schema).
- **`status`** gives `app`, `phase` (`standby`, `live` or `unknown`, and `closed` if the data is only in memory and there is no window), `can_now.change`, `window_open`, `waiting_for_person` and `data`. If this assistant can change nothing now, `cannot_change_because` has the `code` and the `message`.

## Must: the four classes

| Class | |
|---|---|
| `read` | Runs, and changes nothing |
| `change` | Runs, and is saved whole or not at all |
| `ask` | Does nothing until the person says yes |
| `person_only` | Never runs: `person_only` |

In this order, and before the code of the action runs:

1. `unknown_action`, `person_only`.
2. For what changes something, `read_only_connection` if the connection or the app only reads.
3. The arguments: `unknown_argument`, then `missing_argument` or `invalid_argument`, and `revision_needed` if the app needs a `revision` and there is none. Nothing is guessed: a text is not a number, except on the command line. A `null` is as if it was not sent, except in `revision`: that is `invalid_argument`, because the change would be done without the check that was asked for. If the app needs a `revision`, it is `revision_needed`.
4. The app's own refusal for now, with a code of the app.
5. `revision_changed`, if a `revision` came and it is not that of the state now. Anything that changes something takes `revision`, always optional unless the app needs it. The number or text means nothing to the assistant. It is another one when the state is another one.

Two changes never run at once. If the turn does not come in a few seconds, `busy`. If the code of the action fails, the state goes back to what it was, and its code gets to the assistant as it is.

## Must: permissions

- A call that needs the person and has no answer does nothing and says `needs_person`. The person sees it. **A yes runs nothing**: the assistant calls again.
- **What a yes is for:** one call, with that action, those arguments and exactly what was shown. If anything of that is different, it is asked again. `reason`, a text that everything that changes something takes, is shown to the person as the assistant's words, and does not count as an argument here. In a window, neither does `revision`.
- **Once.** It is spent before or together with the change, never after. If the state is saved, that yes is gone. If the action may have done something outside the state, it is gone even when it fails. After any other failure, a version can keep it or not.
- **It runs out**, in minutes, and when the window closes. Opening a window starts without any.
- **No** is `rejected_by_person`, for exactly the same, until the window closes.
- With no window open, `window_closed`, and nothing is left asked.
- **The person sees all of it**: what will happen, and every argument, with secrets hidden. What an assistant wrote is quoted, on its own line, and with the characters that hide or reorder text written out.
- **A yes counts only if there was time to read it.** A second click, or a request that takes the place of another, is not a yes.
- **Nothing that an assistant sends in its arguments is an answer**, whatever it is called.
- **Secrets are never written** in the port's own files, nor shown. For the person, the argument is there and its value is not.
- Only so many can wait at once: then, `too_many_requests`.
- The person can do everything without asking anybody. What the person does counts as a change like any other.

## May

A version says which of these it has. If it has one, this is how it works. What it does not have, it refuses: it never lets it through.

| | |
|---|---|
| Undo | `undo` takes back the last change by an assistant, or the one with that `id`, and answers `undone`. `changes` lists them. It never touches a field that changed later (`changed_since`) nor what the person did (`nothing_to_undo`). If the person allowed that change, undoing it asks them again |
| `requests` | `window_open` and the list of `requests`, with `action` and `answer`: `pending`, `accepted` or `rejected`. No arguments, because they could be of another assistant |
| `wait` | Answers when something changes or after `seconds`: `changed`, `mark`, `status` and `answered`, what the person said to the requests of this assistant. `mark` goes back as `since`, so that nothing is missed. A request of this assistant is no news for it until it has an answer or is gone; those of others are. If a request of this assistant has no answer yet, `message` says that the person gives it in the window, not in the chat |
| `ai follow` | A line for each thing that happens: `start`, `change`, `data`, `alive`, `error` and `end`, in `event` |
| Never again | The person says no to all that one action asks, until the window closes or they take it back. It wins over a yes that is there already, and taking it back gives no yes. It is kept as a no, so that a version that does not know it does not find a yes |
| Asking in the chat | See below |
| Data only in memory | [The mailbox](mailbox.md). `result`, with the `id` of a `still_running`, gives that answer later |
| Older MCP | The greeting of 2024-11-05 to 2025-11-25 |
| History, activity, limits for each name, other words | What they are is up to each version. None of them can give a permission |

### Asking in the chat

Off unless the app turns it on, and only with MCP 2026-07-28. It is weaker than a window: the yes is whatever the program that started the app says ([the guide](../chat.md) has more).

- If a window is open, it is asked there and only there. A request that is only for the app says `window_closed`, as always.
- If not, the result of `tools/call` is `input_required`, with one question called `permission`, a form with the field `answer` (a boolean, without a default), and a `requestState`. The question says the app, the action, all that a window would show and, last and quoted, the `reason`.
- The yes is `accept` with `answer` being exactly `true`, in the `inputResponses` of a call with the same name and arguments and with that `requestState`. It is good once, in this conversation and in time.
- `accept` with anything else, or without `answer`, does nothing and says `not_answered`. It is not a no, because the person may not know that they left the box as it was: the next call asks again. Some programs send `false` for a box that nobody touched.
- `decline`: `rejected_by_person`. `cancel`: `not_answered`. What is not one of these is asked again. A program that cannot show forms, or a text that it could cut (more than 3000 letters): `cannot_ask`.
- With `--read-only`, or on the command line, never.

## Up to each version

The port's own files are not shared between versions in different languages: the processes of one app are the same program. Give each version its own folder. What has to be true, whatever they are like: requests and the turn to change things are the same for every process, a window that dies leaves no yes behind, and what cannot be read, or not understood, is never taken as a yes. So the folder says its version, and a program that does not know it stops there: it finds no permission, changes nothing and says `other_version`.

Codes for the person's side, times, sizes and messages are not part of this page either.
