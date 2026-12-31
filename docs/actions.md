# More about actions

## Rules

- `.outside_state()` is for things that do not live in your state, such as opening a program. There is no undo for them, so consider `ask`. They can ask the person only once.
- To ask only sometimes, call `call.need_yes(Request::new("..."))?` inside a `change`, before doing anything.
- Actions that change something run with a lock held. Keep them short: other changes wait up to 5 seconds and then get `busy`.
- Undo goes field by field. A list is one field: if somebody changed it later, an older change to it cannot be undone.
- An assistant can undo only what assistants did. If it touches anything that was ever changed with the person's yes, undoing asks them too, after checking your rules.
- `call.args()` has all the arguments at once, already checked, for code that you already have.
- Included: `help`, `status`, `requests`, `changes`, `undo` and `wait`. Declare one with the same name to replace it, or give the included one another name with `Options::words` and keep both. The same goes for `follow` on the command line. Apps that keep data only in memory also have `result`, which cannot be replaced.

## Asking

- **Say exactly what it will do.** Put `.request(|app: &App, call| Request::new("Remove 3 notes").details(json!(app.notes)))` before `.run(...)`. `r.text()` shows both. If either changes before the assistant calls again, the person is asked again.
- **Refuse the impossible first.** `.request(...)` can also return a `Result`: with `Err(Fail::new("no_such_profile", "..."))` the assistant gets that and the person is not asked. In a `change` that asks, check before `call.need_yes(...)`.
- **Only about one thing.** With `Request::new("...").topic("night")`, `desk.block(&r.action, r.topic.as_deref())` refuses only that topic. Take it from your own data, after checking the arguments: if it is a text that the assistant can write in several ways, it gets around the no.
- **What undoing means.** The person reads what comes back, what goes away and what changes. If a value says little by itself, such as the name of a profile, add what it holds with `.undo_details(|now, then| json!(...))` on `Saved` or `Memory`. It is kept in a file, so leave secrets out.
- `call.reason()` is why the assistant wants it, in its own words. Nobody checked them.

## Following the app

An assistant does not have to ask again and again to know what is going on or whether the person has answered.

- **`wait`, for everybody.** It answers as soon as something changes, or after `seconds` (20 if it is not sent, 50 at most). The answer carries a `mark`: sent back as `since`, nothing that happened in between is missed. What this assistant asked is no news for it until there is an answer. `answered` has what the person said to the requests of this assistant. Without `since`, a yes that is there and was not used is told at once, if nothing else of this assistant waits. If your app keeps requests of its own, show them in `status`: the first `wait` after a refused change also tells an answer that came before it. That is only within one MCP conversation. On the command line each call is a new process, so send `since`. `needs_person` itself tells the assistant to wait, and from which `mark`, twice at most, and then to stop and ask the person to tell it. Not every assistant may do so. If one has no answer yet, `message` says where the person gives it. An MCP connection does nothing else while it waits. It waits in the assistant's process, never in your window. If you use `Port::session` or `Port::call` yourself, it answers at once unless you say `can_wait(true)`.
- **`ai follow`, on the command line.** It writes one line of JSON for each thing that happens, for one hour or `seconds=N`:

| `event` | When |
|---|---|
| `start` | At once, with what `status` answers |
| `change` | The state, the status or a request to the person changed, whoever did it |
| `data` | Only the quiet data changed, at most every 10 seconds |
| `alive` | Nothing to tell for a minute |
| `error` | The state cannot be read now. It keeps trying, and what comes next is a `change`. If the assistant may not follow, or asked for it wrongly, this is the only line |
| `end` | The time is over. Call it again to go on |

Both look at `status` once a second and hold no lock. What moves all the time, such as a clock or a percentage, goes in `Status::live().quiet(json!(...))`: it is told, but it does not count as a change. If that value is a field of your state, say `.unwatched("percent")` too, or `.unwatched("jobs.*.percent")` inside a list: otherwise each tick is a change, and an assistant could never send a `revision` that is still good. Both use your own `status` if it is a `read` without required arguments, and the included one if not. The times are in `Options::follow`, and `Follow::off()` removes both.
