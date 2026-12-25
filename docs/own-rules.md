# Your app already has its rules

For an app that already saves by itself, checks that nobody overwrites anybody, keeps copies to go back and maybe asks the person. The port can do all that, but two that do it get in each other's way: there would be two undo lists, and your window would show only one. So leave to your app what it already does, and use the port for the rest: the command line, MCP, the list of actions and their arguments, the limits for each assistant, who is connected and what they did.

If your app does only part of this, turn off only that part. But the parts of the port need each other: its `undo` works only if the port saves, with `State::save`, `snapshot` and `restore`, and its check needs `State::revision` or `snapshot`.

## What to turn off

| Your app already | Then |
|---|---|
| Saves, and goes back if something fails | `.outside_state()` in each action that changes something. The port saves nothing and `undo` does not see it |
| Checks that the data is the one that was read | `.revision(RevisionCheck::Off)`. The port checks it with its own lock, which your window does not take: the person could save between that check and your change. Answers do not carry a `revision` any more, so give yours in what your actions read. The name is then free for an argument of yours. The port only refuses an empty one (`null`), so that no change is done without the check that was asked for: with `missing_argument` if you made it `.required()`, and with `invalid_argument` if not |
| Undoes | `.undo(0)`, and an action of yours called `undo` |
| Keeps a history | `.history(History::Off)` |
| Asks the person | No `ask` actions, and an action of yours called `requests`. Without it, the included one says that nothing waits. Accepting and rejecting are never actions. See [below](#your-own-requests) |

The lock of the port cannot be turned off. It is taken before your code runs and does no harm, unless your app calls the port while it holds its own lock.

## An example

```rust,no_run
use asobu_ia_port::serde_json::{Map, Value, json};
use asobu_ia_port::{Arg, Fail, History, Options, Port, Revision, RevisionCheck, State, change, read};

/// What your app already has.
struct Shop { price: i64, revision: u64, busy: bool, requests: Vec<String> }
impl Shop {
    fn load() -> Result<Self, String> { Ok(Self { price: 1, revision: 1, busy: false, requests: Vec::new() }) }
    /// Takes its lock, compares the revision, asks the person if it has to, saves, and can undo it.
    fn order(&mut self, _order: &str, _args: &Map<String, Value>) -> Result<Value, String> { Ok(json!({})) }
    /// The yes or no of the person. No action calls it.
    fn answer(&mut self, _number: &str, _yes: bool) -> Result<(), String> { Ok(()) }
}

impl State for Shop {
    type Before = ();
    fn before(&self) {}
    // Also called after an action with `outside_state` that went well. So read again what is
    // saved: with a copy from before, your app would go on with old data and no error.
    fn rollback(&mut self, _: ()) { let _ = self.reload(); }
    fn reload(&mut self) -> Result<(), Fail> {
        *self = Self::load().map_err(|e| Fail::new("cannot_read", e))?;
        Ok(())
    }
    // Not used: every change is `outside_state`. If something comes here by mistake, it has to be seen.
    fn save(&mut self) -> Result<(), Fail> { Err(Fail::new("not_saved", "The shop saves by itself.")) }
    // So that `wait` ends with every change, also those of the window.
    fn revision(&self) -> Option<Revision> { Some(Revision::Number(self.revision)) }
}

fn port() -> Result<Port<Shop>, Fail> {
    let own = Options::new().revision(RevisionCheck::Off).undo(0).history(History::Off);
    Port::new("shop", "1.0", "shop.ia-port")
        .options(own)
        .action(read("status", "What the shop is doing.").run(|shop: &Shop, _| {
            Ok(json!({"price": shop.price, "revision": shop.revision, "can_change": !shop.busy, "requests": shop.requests}))
        }))
        .action(read("requests", "What the person was asked, and what they said.").run(|shop: &Shop, _| Ok(json!(shop.requests))))
        .action(
            change("set_price", "Changes the price.")
                .arg(Arg::integer("price").required())
                .arg(Arg::text("revision").required().help("The one you last read."))
                .outside_state()
                // All the arguments at once, for the function that your window already uses.
                .run(|shop: &mut Shop, call| shop.order("set_price", call.args()).map_err(|e| Fail::new("refused", e))),
        )
        .build()
}

fn main() -> Result<std::process::ExitCode, Fail> {
    let refused = |e: String| Fail::new("refused", e);
    let mut shop = Shop::load().map_err(refused)?;
    let port = port()?;
    if let Some(code) = port.run_from_args(&mut shop) {
        return Ok(code);
    }
    // The person's side, if there is no window. It stays open, and the answers are given only here.
    port.desk()?.console()
        .show(|shop: &Shop| shop.requests.clone())
        .command("accept", "NUMBER", |_, shop, number| shop.answer(number, true).map_err(refused))
        .command("reject", "NUMBER", |_, shop, number| shop.answer(number, false).map_err(refused))
        .run(&mut shop)?;
    Ok(std::process::ExitCode::SUCCESS)
}
```

`undo` would be one more like `set_price`. If you already have a list of your orders, declare the actions in a loop over it.

## Your own `status`

The port does not see what your app saves by itself. `wait` and `ai follow` end only when what `status` says, or `State::revision`, is different: without either, `wait` always takes all its time.

The included `status` says that things can be changed whenever `State::can_change` says so. If your app decides it for each order, declare your own, as above: a `read` without required arguments. `wait` and `ai follow` use it. With `Access::Only`, put it in the list too, because `wait` needs it. Put what moves all the time under a key called `quiet`, so that it does not wake them.

Show only what is saved. If your app adds something in memory when it starts, such as a default profile, save it first or say that it is not saved yet. The next change reads the file again, and the assistant would see it disappear and take it for a loss.

## Your own requests

- **Only the person answers, and never through the port.** Do not declare accepting or rejecting as actions: the assistant could say yes to itself. A command of your program, such as `shop accept 1`, is not enough either: an assistant with a terminal can run it. The person answers in your window, or in the included console with `run`, as in the example. If you write a console of your own, or use `run_with`, refuse to start when the input or the output is not a terminal: otherwise an assistant can send `accept 1` through a pipe.
- **In the included console**, `yes` and `no` are only for the port's requests. Yours need `.show(...)` and commands of your own, and have less help: they are not shown until the person presses Enter, and it is your code that has to check that the answer is for what was on the screen. An assistant that can use a whole terminal, or your window, could still answer: see [what the port does not protect from](../README.md#what-it-does-not-protect-from).
- An action that has to ask notes it down, shows it in your window and returns `Err(Fail::new("needs_person", "..."))`, saying where the person answers, that `wait` tells when they have, and that the answer is in `status`: `answered` has only those of the port, so here it is always empty.
- Show in your `status` what waits **and what was answered**. If the person answers before the assistant calls `wait`, over MCP it is told all the same. On the command line, it has to send `since`: see [following the app](actions.md#following-the-app).
- A yes in your window is only as good as your check of it. The port's own requests are good once, and only for what was shown.

`reason` comes with everything that changes something, and cannot be turned off. It is not in `call.args()`: pass `call.reason()` to your code, so that the person reads it. An argument of yours cannot have that name, unless you give the port's another with `.words([("reason", "why")])`. If yours has a different name, use `call.reason()` when it is empty.

## The `Desk`

You still need `port.desk()` for `connections()` and `activity()`. Your window goes on saving in its own way: do not use `desk.change` or `desk.undo`, which are for what the port saves.

Opening it waits up to 5 seconds if an assistant is changing something just then, so do it in another thread and not while you draw. It fails with `busy` after that time, and with `window_open` if another window of your app has it. Both can end later, so try again every few seconds.

## Your own `main`

`run_from_args` is the short way, but it reads the arguments of the process by itself. If your program already looks at them, call these instead:

- `port.cli(&mut app, args, std::io::stdout().lock())`, with what comes after `ai`. It returns whether the action worked. If your words are not `ai` and `mcp`, say them with `Options::start_words`: it changes what `help` and some messages tell assistants.
- `port.mcp(&mut app, read_only, std::io::stdin().lock(), std::io::stdout().lock())`.

With `mcp`, it is your program that reads the options. **If there is one that you do not know, stop with an error and do not open the connection**: somebody who mistypes `--read-only` would get one that can change things.
