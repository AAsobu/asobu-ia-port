# The same tests for every language

Cases in JSON for [what every version does](../docs/other-languages/protocol.md). Each version writes a small runner and the app below, and passes the ones for what it has. In Rust: [`tests/conformance.rs`](../tests/conformance.rs).

## A case

`needs`, in a file or in a case, are the optional parts that it is about. Without it, it is for everybody. A runner says what its version has, skips the rest and tells which it skipped. The parts: `command_line`, `mcp` (one of the two is always there), `undo`, `requests`, `wait`, `never`, `chat` and `old_mcp`.

Each case starts with an empty folder, no window open and the app as `app` says. Its `steps` go in order:

| Step | |
|---|---|
| `{"ai": [...], "gets": ...}` | A new process with `ai` and those arguments. `gets` is its line. It ends with 0 only if `ok` is true |
| `{"tool": "add", "arguments": {}, "gets": ...}` | `tools/call`. `gets` is the `result`. `with` goes beside `arguments` |
| `{"mcp": {"method": ...}, "gets": ...}` | Any other message. `gets` is the whole answer. The runner adds `jsonrpc` and `id`, and checks them |
| `{"line": "...", "gets": ...}` | That line as it is, by MCP. With `"gets": null` there is no answer |
| `{"person": "opens"}`, `"closes"` | Their window |
| `{"person": "looks", "sees": [...]}` | The requests in the window, oldest first: `action`, `text` with all that is shown, `reason` and `answer` |
| `{"person": "yes", "about": "clear"}`, `"no"` | To the request of that action that is waiting. With `at_once`, without the time to read it. `gets` is the code if it has to fail |
| `{"person": "never", "about": "clear"}`, `"allows"` | No to all of that action, and taking it back |
| `{"person": "adds", "text": "x"}`, `"undoes"` | They add a note or undo the last change |
| `{"wait": 2}` | Seconds |
| `{"outside": 1}` | How many times `send` has really sent |
| `{"written_nowhere": "x"}` | No file in the port's folder has that text |

For `tool`, `mcp` and `line`: `in` names a conversation, and another name is another process. `"read_only": true` starts it with `--read-only`. `_meta` is added for 2026-07-28, with forms if `"can_ask": true`; with `"greeted": true` there is none.

An unknown step or key is a mistake of the runner or of the case. It is never skipped.

## What is expected

- An object: each key that is written has to be there and match. Others can be there too.
- A list: the same length, and each one matches.
- `{"$any": "text"}`: anything of that type: `text`, `number`, `bool`, `list` or `object`.
- `{"$save": "a"}`: a text or a number, kept with that name. After that, `"${a}"` is that value, also inside another text, and in what is sent.
- `{"$not": x}`: it is there and does not match `x`.
- `{"$absent": true}`: it is not there.
- `{"$has": ["x", "y"]}`: a text with all of those inside. `{"$includes": [...]}`: a list with something that matches each one.

## The app

Its state is a list of texts, `notes`, and a text, `token`, which is a secret field. Its `status` is `standby`, with the number of notes as `data.notes`. If the action takes `revision` or `reason`, that is of the port.

| Action | Class | Arguments | What it does |
|---|---|---|---|
| `list` | `read` | | Gives `notes` |
| `add` | `change` | `text`: text, needed, at most 20 letters. `times`: whole number, 1 to 3. `end`: flag. `place`: `first` or `last`. `tags`: list of texts | Adds the note, `times` times. Gives `args`: the arguments that came, without the port's |
| `set_token` | `change` | `token`: text, needed, secret | Keeps it |
| `broken` | `change` | | Adds a note and fails with `on_purpose` |
| `keep` | `change` | `n`: whole number, needed | Leaves the first `n`. If that takes away more than one, it needs the person: "Remove M notes" |
| `clear` | `ask` | `note`: text | Removes all. The person sees "Remove N notes", and each one. Without notes, `nothing_there` and nobody is asked |
| `log_in` | `ask` | `token`: text, needed, secret | Keeps it |
| `private` | `ask` | | Removes all, and can only be asked in the app |
| `send` | `ask`, outside the state | `fail`: flag | Sends something that cannot be taken back. With `fail`, it fails after that with `on_purpose` |
| `print` | `person_only` | | |

`app` can have: `notes`, the ones it starts with; `read_only`; `revision_needed`; `working`, which refuses all changes by assistants with `job_running`; `max_requests`; `permission_lasts` and `time_to_read`, in seconds (if it is not there, the person has always had the time); `yes_in_chat`.

## `panel.json`

It has no steps. It is for a language whose panels can be made of parts, and it is experimental, as they are. Declare its `actions`, make with your own functions the panel that gives `parts`, and compare it with what the page gets: `resources/read` gives the page, and its `setup` has them. Numbers are equal if they are worth the same. Then, for each one in `data`, the check of the data has to accept it, or to name what is in `missing`.

The page that draws them, `src/pieces.html`, and what goes inside it, `src/panel.js`, are the same for every language: copy them as they are.
