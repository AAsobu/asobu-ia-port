# The guide of your app: the quick one

[Español](app-guide-es.md) · [简体中文](app-guide-zh.md)

An assistant understands what the person says, but it does not know your app. The guide is a text of yours that tells it. `help` returns it, together with your actions.

If your app is simple, one sentence is enough, such as "Short notes, in order." Then only [the five checks](#3-check-five-things) matter.

If an assistant that reads your actions could still choose wrong, follow these steps. [The detailed guide](app-guide-detailed.md) has an example and the reasons.

## 1. Fill in this template

With MCP, an assistant gets the descriptions of your actions at once, but it has to ask for the guide. So put what one action needs in its description, and use the guide for what is true for the whole app or joins several actions. Keep it short: it is read, and paid for, in each new conversation.

Keep the parts that help and delete the rest.

```text
WHAT IT IS: [one or two sentences: what the person does with this app]

WORDS
- [word of your app]: [what it means here, and what it is easily confused with]

HOW TO
- [a common request, as a person would say it]: [action], then [action]

BEFORE CHANGING ANYTHING
- Read [action], because [reason].
- It can be changed only when [moment]. At other times, [what to do].

EFFECTS THAT ARE NOT OBVIOUS
- Changing [this] also [that]. Tell the person before doing it.

IF THE REQUEST IS NOT CLEAR
- "[vague request]" can mean [A] or [B]: ask which one.
- If they do not say [value], use [default] and tell them.

NOT FROM HERE
- [what this app cannot do at all]
```

What only the person can do is not written here: declare it as a `person_only` action.

## 2. Put it in your app

It is plain text. In Rust, a long one can have its own file. The path starts at the file that has this line: from `src/main.rs`, it is `guide.txt` beside `Cargo.toml`.

```rust,ignore
.guide(include_str!("../guide.txt"))
```

In Python, `saved` is your data, such as `Saved(...)`. The text is sent as you write it, so start its lines at the left edge.

```python
port = Port("editor", "1.0", saved, guide="""WHAT IT IS: Edits videos. ...""")
```

To see what an assistant gets, run `cargo run -- ai help`, or `python notes.py ai help` with the name of your file. After changing the guide, build again in Rust, and restart the connection of the assistant: a program that is already running keeps the old text.

## 3. Check five things

- **It does not stop anything.** An assistant can skip it or get it wrong. Whatever must never happen goes in the kind of action, in the limits of its arguments, or in code that refuses inside the action, before it does anything. If the person has to agree first, "tell the person" is not enough: make it an `ask` action. If it is only sometimes, call [`need_yes`](actions.md#rules) inside a `change`, before doing anything.
- **It is not private.** Every assistant that connects can read it, and so can anyone who has your app. Leave out keys, personal data and anything you would not publish. The same goes for descriptions and errors.
- **It never says how to accept a request.** Do not declare an action for that either. Only the person accepts.
- **It gives a default only for what is easy to undo.** For what to remove, replace or send, and to whom, the assistant has to ask.
- **You wrote all of it, or checked it.** Do not put in it text that came from the person's data or from other people: assistants read it as the word of whoever made the app.

## 4. Try it

Use a copy of your app with made-up data, its own port folder, and anything that sends or opens things turned off. Ask for something vague in a new conversation. Look at what it did, not at what it says it did. [How to try it well](app-guide-detailed.md#trying-it).
