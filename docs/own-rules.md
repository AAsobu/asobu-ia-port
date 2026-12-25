# Your app already has its rules

For an app that already saves by itself, checks that nobody overwrites anybody, keeps copies to go back and maybe asks the person. The port can do all that, but two that do it get in each other's way: there would be two undo lists, and your window would show only one. So leave to your app what it already does, and use the port for the rest: the command line, MCP, the list of actions and their arguments, the limits for each assistant, who is connected and what they did.

If your app does only part of this, turn off only that part.

## What to turn off

| Your app already | Then |
|---|---|
| Saves, and goes back if something fails | `.outside_state()` in each action that changes something. The port saves nothing and `undo` does not see it |
| Checks that the data is the one that was read | `.revision(RevisionCheck::Off)`. The port checks it with its own lock, which your window does not take: the person could save between that check and your change. The name `revision` is then free for an argument of yours. The port only refuses an empty one (`null`), so that no change is done without the check that was asked for |
| Undoes | `.undo(0)`, and an action of yours called `undo` |
| Keeps a history | `.history(History::Off)` |
| Asks the person | No `ask` actions, and an action of yours called `requests`. See below |

The lock of the port cannot be turned off. It is taken before your code runs and does no harm, unless your app calls the port while it holds its own lock.

## An example

```rust,no_run
use asobu_ia_port::serde_json::{Map, Value, json};
use asobu_ia_port::{Arg, Fail, History, Options, Port, RevisionCheck, State, change, read};

/// What your app already has.
struct Shop { price: i64, busy: bool, waiting: Vec<String> }
impl Shop {
    fn load() -> Result<Self, String> { Ok(Self { price: 1, busy: false, waiting: Vec::new() }) }
    /// Takes its lock, compares the revision, asks the person if it has to, saves, and can undo it.
    fn order(&mut self, _order: &str, _args: &Map<String, Value>) -> Result<Value, String> { Ok(json!({})) }
}

/// The least that `State` needs.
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
    // Never called here: every change is `outside_state`.
    fn save(&mut self) -> Result<(), Fail> { Ok(()) }
}

fn port() -> Result<Port<Shop>, Fail> {
    let own = Options::new().revision(RevisionCheck::Off).undo(0).history(History::Off);
    Port::new("shop", "1.0", "shop.ia-port")
        .options(own)
        .action(read("status", "What the shop is doing.").run(|shop: &Shop, _| {
            Ok(json!({"price": shop.price, "can_change": !shop.busy, "requests": shop.waiting}))
        }))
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
# fn main() { let _ = port(); }
```

If you already have a list of your orders, declare the actions in a loop over it.

## Your own `status`

The included one says that things can be changed whenever `State::can_change` says so. If your app decides it for each order, declare your own `status`, as above: a `read` without required arguments. `wait` and `ai follow` use it, and tell every change in what it returns. Put what moves all the time under a key called `quiet`, so that it does not wake them.

## Your own requests

- An action that has to ask notes it down, shows it in your window and returns `Err(Fail::new("needs_person", "..."))`, saying where the person answers and that `wait` tells when they have.
- Show in your `status` what waits **and what was answered**. The port does not know your requests: `wait` ends because your `status` is different. If the person answers before the assistant calls `wait`, over MCP it is told all the same. On the command line, it has to send `since`: see [following the app](actions.md#following-the-app).
- A yes in your window is only as good as your check of it. The port's own requests are good once, and only for what was shown.

`reason` comes with everything that changes something, and cannot be turned off. If your orders already have an argument for the motive, use `call.reason()` when that one is empty, so that the person reads it either way.

## The `Desk`

You still need `port.desk()` for `connections()` and `activity()`. It waits up to 5 seconds if an assistant is changing something just then, so do not open it while you draw: open it in another thread. It fails with `window_open` if another window of your app has it. That one may close later, so try again every few seconds.

## Your own `main`

`run_from_args` is the short way, but it reads the arguments of the process by itself. If your program already looks at them, call these instead:

- `port.cli(&mut app, args, std::io::stdout().lock())`, with what comes after `ai`. It returns whether the action worked.
- `port.mcp(&mut app, read_only, std::io::stdin().lock(), std::io::stdout().lock())`.

With `mcp`, it is your program that reads the options. **If there is one that you do not know, stop with an error and do not open the connection**: somebody who mistypes `--read-only` would get one that can change things.
