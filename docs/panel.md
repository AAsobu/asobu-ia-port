# A page of your app in the chat, experimental

[Español](panel-es.md) · [简体中文](panel-zh.md)

Some chats can show a small page of your app, such as a list to tick or an editor. [Where it was tried](assistants.md). You say what it has, or write the page yourself, and the library does the rest. It is optional: an app without one does not change, and a chat that cannot show pages gives the same data as text. It may still change in a later version.

<picture><source media="(prefers-color-scheme: dark)" srcset="panel-sales-dark.png"><img src="panel-sales-light.png" width="480" alt="A panel called Shop sales. It has a choice of 7 or 30 days, three big numbers, a chart with the orders of each day, and a table of products with a bar for the stock of each one. The bar of the mug is orange and says Low."></picture>

The example [`sales`](../examples/sales.rs), made only of parts. The data is invented.

The code on this page is in Rust. In Python the panel is the same and is written in another way: [A panel in the chat](../python/README.md#a-panel-in-the-chat).

## With parts, without HTML

It needs version 1.1 of this library, or a later one: `cargo add asobu-ia-port@1.1`. The panel is one more thing that you say of your `Port`, after the actions and before `.build()`. This is a whole `src/main.rs`, a Notes with fewer actions than [the one of the first page](../README.md#your-app-in-15-minutes):

```rust,no_run
use asobu_ia_port::{Arg, Fail, Panel, Part, Port, Saved, change, read, serde_json::json};
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize)]
struct Notes {
    notes: Vec<String>,
}
type App = Saved<Notes>;

fn port() -> Result<Port<App>, Fail> {
    Port::new("notes", env!("CARGO_PKG_VERSION"), "notes.ia-port")
        .guide("Short notes, in order.")
        .action(read("list", "All the notes.").run(|app: &App, _| {
            let rows: Vec<_> = app.notes.iter().map(|text| json!({ "text": text })).collect();
            Ok(json!({ "notes": rows }))
        }))
        .action(change("add", "Adds a note.").arg(Arg::text("text").required().max(500)).run(|app: &mut App, call| {
            app.notes.push(call.text("text")?.to_owned());
            Ok(json!({}))
        }))
        .action(change("remove", "Removes the note with this text.").arg(Arg::text("text").required()).run(|app: &mut App, call| {
            let text = call.text("text")?;
            let at = app.notes.iter().position(|n| n == text);
            app.notes.remove(at.ok_or_else(|| Fail::new("no_such_note", "There is no note with that text."))?);
            Ok(json!({}))
        }))
        .panel(Panel::parts("list", [
            Part::list("notes", [Part::row([Part::text("{text}"), Part::button("remove", "Remove")])]),
            Part::field("add", "text").label("New note"),
        ]))
        .build()
}

fn main() -> Result<std::process::ExitCode, Fail> {
    let mut app = Saved::open("notes.json", Notes::default())?;
    let port = port()?;
    if let Some(code) = port.run_from_args(&mut app) {
        return Ok(code);
    }
    port.desk()?.console().run(&mut app)?;
    Ok(std::process::ExitCode::SUCCESS)
}
```

`list` is a `read` action: when an assistant uses it, the chat shows the panel, with what it returned. `remove` and `add` are other actions, and `text` is an argument of `add`. Your `main` does not change, with `run_from_args`.

### See it in the chat

1. **Build it, and connect it** as [any app](../README.md#your-app-in-15-minutes), in its step 4. If it was already connected, close what is using it before building, and then connect it again or start the chat's program again: it asks what your app has only when it connects.
2. **Write in a new conversation:** "Show me my notes." The assistant uses `list`, and the panel comes out in its answer: your notes, each with Remove, and a box to write another one, with Send. Without notes, it says "Nothing here."
3. **Add a note there.** It has to appear in the list.

If there is only text:

- **Did the assistant use `list`?** If not, ask for it by its name.
- **Does your app have the panel?** In the folder of your app, `cargo run -- ai help` has to say "came through the app's page" in its `rules`. If it does not, `.panel(...)` is missing. If it does, look at whether the chat starts that same executable, and connect it again.
- **If both are right, that chat may not show pages.** [Some do not](assistants.md), and a terminal cannot. Nothing is broken: ask by writing, or use another chat.

### The parts

- **A text with braces shows data:** `"{done} of {total}"`. With a dot, what is inside something: `"{owner.name}"`. In a list, a table or a board, the names are those of each row.
- **A control is an action and one of its arguments.** Its limits and options are those of the argument, so you do not write them twice. The other required arguments, here the `text` of `remove`, come from the data with the same name, or from `.with("number", 1)`.
- **Say which row by something that stays with it,** such as a number of its own, and never by its place in the list. After one is removed, the places change, and a second click that was already on its way would be for another row. In the example it is the text: two notes with the same one are the same.
- **The panel can use the actions that its parts name, and no others.** An argument marked as secret cannot be in one.

| To show | |
|---|---|
| `Part::heading(text)`, `Part::text(text)` | A title, a line. `.dim()` makes a line softer |
| `Part::figure(text, label)` | A big number |
| `Part::bar(name)` | How much there is, of 100, `.max(50)` or `.max_from("total")`. `.low(30, "Low")` says so under 30 |
| `Part::chart(list, x, y)` | A line, or `.bars()`. Touching it says each value |
| `Part::table(list)` | With `.column(title, part)`. The titles sort it |
| `Part::list(list, parts)` | The same parts for each row |
| `Part::board(list, column, parts)` | Cards in columns. `.option("todo", "To do")` names each column, and `.moves("move_card")` lets the person move them |
| `Part::row(parts)`, `Part::section(title, parts)` | Side by side, or under a title |

| To change something | |
|---|---|
| `Part::button(action, label)` | Also `undo` |
| `Part::check(action, argument)` | For true or false |
| `Part::choice(action, argument)` | For an argument with options. `.option("week", "A week")` names them |
| `Part::slider(action, argument)` | For a number with `min` and `max` |
| `Part::field(action, argument)` | For a text. It starts empty: to change one that is there, `.value_from("name")` |

Each one takes `.label(text)`, and shows the data called like its argument, or the one in `.value_from(name)`. A control of the action that the panel shows reads it again with another argument, such as another period: have your action return that argument too.

The notice of what waits for a yes, the one of a click that did not arrive, and Refresh come with it. Examples: [`panel`](../examples/panel/main.rs), a list of tasks; [`sales`](../examples/sales.rs), figures, a chart and a table; and [`cards`](../examples/cards.rs), a board.

<picture><source media="(prefers-color-scheme: dark)" srcset="panel-cards-dark.png"><img src="panel-cards-light.png" width="600" alt="A board called Launch, with 1 of 6 done and three columns of cards: To do, In progress and Done. Each card says whose it is and has arrows. Below, a box for a new card, with the buttons Send and Undo."></picture>

The board of `cards`. The arrows move a card to another column.

**If a name is wrong.** One of an action or an argument stops `build`, which says which. One of the data can only be seen when there is data: put `port.check_panels(&app)?` in a test of your app. In the panel, that part says what is missing and the rest works. A `null` or an empty list is not a mistake.

**Good to know**

- From 10,000, numbers are written with separators. A code or another way of writing it, such as a price, give it as text.
- An `integer` over 9007199254740991 cannot be in a control: a page would round it.
- Long lists show 100 rows, and more when asked.
- `.words([("send", "Enviar")])` says in another language what the panel says by itself: `send`, `refresh`, `again`, `saving`, `reading`, `waits`, `read_only`, `empty`, `more`, `other`, `move_to`, `no_data`, `bad_data` and `revision_changed`. Also, by their code, the messages of `no_answer`, `window_closed`, `rejected_by_person`, `stale_request` and `not_known`. And `chat_answered`, for when the chat answers in place of your app: what the chat said, if anything, goes after it. Without it, the one of `no_answer` is used.

## With a page of your own

For what the parts do not do, write the page: HTML, with your styles and your code. The rest is the same. For an app with a list of tasks and an action `mark`:

```rust,ignore
.panel(Panel::new("list", include_str!("tasks.html")).can("mark"))
```

`can` names each other action that the page may use.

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

An example: [`editor`](../examples/editor/main.rs), with sliders, clips to drag and an export that needs a yes.

<picture><source media="(prefers-color-scheme: dark)" srcset="panel-editor-dark.png"><img src="panel-editor-light.png" width="520" alt="A video editor, with a video called A trip to the coast. Above, the picture of the clip Sunrise. Below, the four clips in a row, sliders for length and volume, and the buttons Move earlier, Move later, Undo and Export."></picture>

The sliders change the clip that has the border.

## What the page has

| | |
|---|---|
| `iaPort.start({data, state})` | Call it once. `data` gets what your action returned, at the start and each time it is read again. `state` gets what is going on |
| `iaPort.call(action, args)` | Uses an action. It gives a promise with `{ok, data}` or `{ok: false, code, message}`. The `revision` goes by itself |
| `iaPort.later(key, action, args)` | For what moves, such as a slider. Only the last value of each `key` is sent, once it has been still for 0.3 seconds |
| `iaPort.show(args)` | Reads again with other arguments, such as another period. Those you do not name stay |
| `iaPort.refresh()` | Reads again |
| `iaPort.every(seconds)` | Reads by itself every so often, until a reading fails. `0` stops it. Off at first: some chats ask the person about each reading |
| `iaPort.readOnly` | Whether this connection can only read |

What `state` gets:

- `busy` and `reading`: something is being done, or read.
- `waiting`: the actions that wait for the person's yes, as `{action, where: "app"}`. They answer in your window or console.
- `problem`: what went wrong last, or `null` once something else works or the page is read again with `refresh`, as `{code, action, message, repeat}`. `repeat` is a function if it makes sense to try the same again. Show a button for it. With `window_closed` there is also `where`: `"chat"` if the person can ask for it in the chat, or `"closed"` if they have to open your app. With `no_answer` there can also be `from`: `"chat"` if it was the chat that answered in place of your app, and then `says` has its words. They come from outside: show them as text.

Names of the chat's theme, such as `--color-text-primary`, are set as CSS variables if the chat gives them. Use your own colours after the comma, and `light-dark()` for both themes.

## When a click does not arrive

The chat's program decides whether a click goes on to your app, and may stop it without saying why. The library cannot change that, and does not try. What it does:

- **It is noticed.** `problem` says whether nobody answered or the chat did in place of the app, and what the chat said. It never says for certain that nothing was done: the page cannot tell a click that was stopped from an answer that was lost.
- **The page goes back to the truth.** `data` is called again with what the app said last, and then the app is read again. So draw only from `data`, and never as if a click had already worked.
- **Trying again is safe.** Each click has a number. If it did arrive and only the answer was lost, your app gives the same answer and does nothing twice. It is never repeated by itself: the person presses.

The numbers are remembered while the conversation's process lives, for the last 50 clicks. After that, it is the `revision` that stops an old click, so do not turn it off in an app with a panel.

### When the chat asks for permission

Some chats ask the person before the page uses an action of your app. It was seen in the Claude desktop app, in January 2027:

- **In the mode that asks, it can ask for each thing that the page does, reading included.** A panel reads when it opens and after each change, so there can be several questions for one click. It can also ask again for the same thing: in one conversation, it asked for every change.
- **In automatic mode it did not ask, and some clicks did not reach the app.** The same action could go through once and not the next time.

If a click does not get through, the person can ask the assistant for it in writing, or use the mode that asks. What to allow is up to them: do not tell them to take protection away.

**That permission is the chat's.** It lets the click reach your app, and nothing more. It does not replace the yes of an `ask`, which your app still asks for.

`destructive(false)` tells the chat that an action does not delete or write over anything. Say it only when it is true. It does not make sure that clicks go through: with it, some were stopped too.

## A click is not a yes

What comes from a page goes the same way as any call: limits, `revision`, permissions, undo and history. An `ask` action still waits for the person in your window or console. Once they say yes, the open page sends the same call again, once. It looks for that answer for 10 minutes. After that, or if it cannot look, `problem` says to press again once they have answered.

- **The history says `panel`** instead of `mcp`. That is for reading it, not for trusting it: it depends on the chat's program.
- **The assistant is told.** `by` is the name of the chat's program for a click too, so `changes` adds `via`: `panel` to what came through a page, and `wait` says so if the last change in the history came that way. What your app saves by itself is not in the history, so `wait` also says that it may not be what changed just now. Both tell the assistant that it was probably the person, but that it is not proof.
- **Limits by way in.** With [`access`](settings.md), a page can do only what both `panel` and `mcp` can.
- **Several panels in one app.** Each page uses only the actions of its own `can`, but it is the page that keeps to that. What the port checks is that some panel has the action.
- **A yes in the chat** is never asked for a click. With no window open, the person can ask for it in the chat. This needs a chat that keeps your page to the actions it was given, as MCP Apps says: one that let a page use the assistant's own actions would also let it answer that question. Your page is yours, but if that worries you, leave [`yes_in_chat`](chat.md) off.

## Good to know

- **These are for a page of your own.** The parts already do them, except choosing what [says which row it is](#the-parts).
- Use names or numbers that stay with each thing, never their place in a list.
- When something is removed, the next one can come under the second click of a double click. Do not count that one.
- The page can load nothing from the internet. Put your styles, code and pictures in the file.
- What your action returns is seen by the chat and the assistant too. Do not return secrets, and do not ask for them in a page.
- `iaPort.call` sends first what `iaPort.later` still had.
- While the assistant waits with `wait`, clicks are answered. If you carry the messages yourself, with `Port::mcp` or `Port::session`, `wait` answers at once instead. A click on an action that takes long makes `wait` last longer too.
