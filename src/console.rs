//! The person's side in a terminal, for apps without a window. It is built on [`Desk`] and has no powers of
//! its own. Whatever an assistant wrote goes through `say` before it is printed, so that it cannot pass for a
//! line of the console.

use crate::{Answer, Connection, Desk, Fail, Mark, RequestInfo, State, util::visible};
use std::{
    io::{self, BufRead, IsTerminal, Write, stdin, stdout},
    sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    thread,
    time::{Duration, Instant},
};

/// What the console says, and what [`Console::words`] can change.
const WORDS: &[(&str, &str)] = &[
    // Commands.
    ("yes", "yes"),
    ("no", "no"),
    ("never", "never"),
    ("allow", "allow"),
    ("undo", "undo"),
    ("quit", "quit"),
    // The rest.
    ("number", "NUMBER"),
    ("look", "Enter alone: look again."),
    ("connected", "Connected:"),
    ("nobody", "nobody"),
    ("no_name", "(no name)"),
    ("pending", "WAITING FOR YOU"),
    ("accepted", "accepted"),
    ("rejected", "refused"),
    ("asked_by", "asked by"),
    ("reason", "it says:"),
    ("not_asked", "never asked again:"),
    ("undone", "Undone:"),
    ("by", "by"),
    ("secret", "Not undone, because it is secret:"),
    (
        "new_request",
        "An assistant asks for something. If you were typing, that is still there.",
    ),
    (
        "not_used",
        "What is waiting has just changed, so that was not used. Read it and answer again.",
    ),
    ("answer_with", "Your answer:"),
    (
        "not_done",
        "Not done yet. If the assistant does not go on by itself, go and tell it.",
    ),
    // Failures, by their code. These say more than one thing, so the usual text is the one they bring.
    ("unknown_command", ""),
    ("which_one", ""),
    ("stale_request", ""),
    ("too_soon", ""),
    ("blocked", ""),
    ("no_such_block", ""),
    ("too_many_blocks", ""),
    ("nothing_to_undo", ""),
    ("changed_since", ""),
    ("cannot_undo", ""),
    ("busy", ""),
];
/// The first ones of [`WORDS`] are the commands, and the first four of those take a number: keep that order.
const COMMANDS: usize = 6;
/// After a new request made the person lose an answer, the next ones wait this long to show themselves. If
/// not, an assistant that asks all the time would not let them answer.
const QUIET: Duration = Duration::from_secs(20);
/// Text that an assistant could have chosen, in quotes. The quotes inside are written `\"`.
fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}
/// Less than the usual 80 columns.
const WIDTH: usize = 76;
/// One line, safe to print. If it is long it goes on in others that start with a bar: if the terminal
/// did it, a long text could reach the start of a line and pass for one of the console.
fn say(out: &mut impl Write, before: &str, text: &str) -> io::Result<()> {
    let text = visible(text);
    let (mut rest, mut bar) = (text.as_str(), "");
    loop {
        let (mut wide, mut end, mut space) = (before.len() + bar.len(), rest.len(), 0);
        for (i, c) in rest.char_indices() {
            // Some letters take two columns.
            wide += if c.is_ascii() { 1 } else { 2 };
            if wide > WIDTH {
                end = if space > i / 2 { space } else { i };
                break;
            }
            if c == ' ' {
                space = i + 1;
            }
        }
        writeln!(out, "{before}{bar}{}", &rest[..end])?;
        rest = &rest[end..];
        if rest.is_empty() {
            return Ok(());
        }
        bar = "| ";
    }
}
/// The ids that have no answer yet.
fn pending(list: &[RequestInfo]) -> impl Iterator<Item = &String> {
    let list = list.iter().filter(|r| r.answer == Answer::Pending);
    list.map(|r| &r.id)
}
/// How often it looks for calls and new requests while the person types.
const LOOK: Duration = Duration::from_millis(50);

/// What was read, and when.
type Read = (io::Result<Option<String>>, Instant);
type Show<'a, S> = Box<dyn FnMut(&S) -> Vec<String> + 'a>;
type Run<'a, S> = Box<dyn FnMut(&Desk<S>, &mut S, &str) -> Result<(), Fail> + 'a>;
struct Own<'a, S> {
    name: String,
    takes: String,
    run: Run<'a, S>,
}

/// The person's side for an app without a window, ready to use. Made by [`Desk::console`]; an app with a
/// window does not need it.
///
/// It shows what the assistants ask, as soon as they do, and understands what follows. When a request comes and
/// after a yes or a no, it shows only what still waits and what was just answered. Enter alone shows your state,
/// every request, and who is connected if that changed.
///
/// | | |
/// |---|---|
/// | `yes`, `no` | Answers the request that is waiting, if there is only one |
/// | `yes 3`, `no 3` | Answers request 3 |
/// | `never 3` | No to everything that the action of request 3 asks, until the program ends |
/// | `allow 4` | Takes back a `never`: it can be asked again |
/// | `undo` | Undoes the last change |
/// | `quit` | Ends |
///
/// A number belongs to one request for as long as the console runs, so an answer cannot fall on another
/// one. An answer without a number is for the only request that is on the screen when Enter is pressed, and
/// has been there, whole, for [the pause before a yes](crate::Options::yes_after). So look at the screen
/// before pressing it: what was half typed when the first request came counts too. If another one took its
/// place or came beside it, or it went, the answer is not used, and the person sees what there is now. The
/// rest of the rules are those of [`Desk`].
pub struct Console<'a, S> {
    desk: &'a Desk<S>,
    show: Option<Show<'a, S>>,
    own: Vec<Own<'a, S>>,
    words: Vec<(String, String)>,
    /// The ids shown. The number of each one is its place, from 1.
    seen: Vec<String>,
    /// The ids that are waiting, as they are on the screen.
    waiting: Vec<String>,
    /// The one that the person has just answered.
    just: Option<String>,
    /// Those changed while the person had others in front, so an answer without a number is for nobody.
    mixed: bool,
    /// Who was connected the last time it was said.
    connected: Vec<String>,
    /// Nothing shows itself until then.
    quiet: Option<Instant>,
}

impl<S: State + 'static> Desk<S> {
    /// The person's side in the terminal, for an app without a window:
    /// `port.desk()?.console().run(&mut app)`. See [`Console`].
    pub fn console(&self) -> Console<'_, S> {
        Console {
            desk: self,
            show: None,
            own: Vec::new(),
            words: Vec::new(),
            seen: Vec::new(),
            waiting: Vec::new(),
            just: None,
            mixed: false,
            connected: Vec::new(),
            quiet: None,
        }
    }
}

impl<'a, S: State + 'static> Console<'a, S> {
    /// What to show of your state each time, one text for each line. Characters that hide or reorder
    /// text, or that a terminal obeys, are written out, and a line of more than 76 columns goes on in others.
    pub fn show(mut self, f: impl FnMut(&S) -> Vec<String> + 'a) -> Self {
        self.show = Some(Box::new(f));
        self
    }
    /// A command of yours. `takes` is what follows it, for the help: `"TITLE"`, or nothing. Your code gets
    /// what was typed after the name, and the whole [`Desk`], which can also accept: what it does with it is
    /// yours to answer for. Save through [`Desk::change`]. If it fails, the person sees why. It cannot have
    /// the name of an included one, but you can give that one another with [`words`](Console::words).
    pub fn command(
        mut self,
        name: impl Into<String>,
        takes: impl Into<String>,
        run: impl FnMut(&Desk<S>, &mut S, &str) -> Result<(), Fail> + 'a,
    ) -> Self {
        self.own.push(Own {
            name: name.into(),
            takes: takes.into(),
            run: Box::new(run),
        });
        self
    }
    /// Says it in another way, or in another language: `.words([("yes", "accept"), ("pending", "YOUR TURN")])`.
    ///
    /// The commands are `yes`, `no`, `never`, `allow`, `undo` and `quit`. The rest is `number`, `look`,
    /// `connected`, `nobody`, `no_name`, `pending`, `accepted`, `rejected`, `asked_by`, `reason`, `not_asked`,
    /// `undone`, `by`, `secret`, `new_request`, `not_used`, `answer_with` and `not_done`, and the message of
    /// a failure by its code: `unknown_command`, `which_one`, `stale_request`, `too_soon`, `blocked`, `no_such_block`, `too_many_blocks`, `nothing_to_undo`,
    /// `changed_since`, `cannot_undo` and `busy`.
    pub fn words<A: Into<String>, B: Into<String>>(
        mut self,
        list: impl IntoIterator<Item = (A, B)>,
    ) -> Self {
        let list = list.into_iter().map(|(old, new)| (old.into(), new.into()));
        self.words.extend(list);
        self
    }

    /// Runs until the person quits or closes the input.
    ///
    /// It fails with `no_person`, and reads nothing, if the input or the output is not a terminal: a
    /// program that sends text is not the person. An assistant that can use a whole terminal could still
    /// type here, as in any program without a window.
    pub fn run(self, app: &mut S) -> Result<(), Fail> {
        let [ai, mcp] = &self.desk.port.inner.options.start;
        if !(stdin().is_terminal() && stdout().is_terminal()) {
            return Err(Fail::new(
                "no_person",
                format!(
                    "This side is for a person at a terminal. An assistant starts this program with `{ai}` or `{mcp}`."
                ),
            ));
        }
        // Each time by itself: the lock cannot go to another thread.
        self.talk(app, |line| stdin().read_line(line), stdout())
    }
    /// The same with another input and output, such as a terminal of your own, or a test. It does not
    /// check who is there: with this, you say that it is the person.
    pub fn run_with(
        self,
        app: &mut S,
        mut input: impl BufRead + Send + 'static,
        output: impl Write,
    ) -> Result<(), Fail> {
        self.talk(app, move |line| input.read_line(line), output)
    }

    fn word<'w>(&'w self, word: &'w str) -> &'w str {
        let usual = || WORDS.iter().find(|w| w.0 == word).map_or(word, |w| w.1);
        self.words
            .iter()
            .rev()
            .find(|w| w.0 == word)
            .map_or_else(usual, |w| &w.1)
    }
    fn check(&self) -> Result<(), Fail> {
        let wrong = |m: String| Err(Fail::new("invalid_setup", m));
        if let Some((w, _)) = self
            .words
            .iter()
            .find(|(old, _)| !WORDS.iter().any(|w| w.0 == old))
        {
            return wrong(format!("`{w}` is not a word of the console."));
        }
        let included = WORDS[..COMMANDS].iter().map(|w| self.word(w.0));
        let names: Vec<&str> = included
            .chain(self.own.iter().map(|o| o.name.as_str()))
            .collect();
        for (i, name) in names.iter().enumerate() {
            if name.is_empty() || name.contains(char::is_whitespace) {
                return wrong(format!("`{name}` is not a good command."));
            }
            if names[..i].contains(name) {
                return wrong(format!("`{name}` would be two commands."));
            }
        }
        Ok(())
    }

    fn talk(
        mut self,
        app: &mut S,
        mut read: impl FnMut(&mut String) -> io::Result<usize> + Send + 'static,
        mut out: impl Write,
    ) -> Result<(), Fail> {
        self.check()?;
        let (ask, asked) = mpsc::sync_channel::<()>(1);
        let (send, lines) = mpsc::sync_channel(1);
        // It reads only when told to, so after the end it does not take what is typed for the app.
        thread::Builder::new()
            .name("ia-port console".into())
            .spawn(move || {
                while asked.recv().is_ok() {
                    let mut line = String::new();
                    let r = read(&mut line).map(|n| (n > 0).then_some(line));
                    if send.send((r, Instant::now())).is_err() {
                        return;
                    }
                }
            })?;
        writeln!(out, "{}", self.help())?;
        let (mut unreadable, mut all) = (0, true);
        loop {
            self.mixed = false;
            self.draw(app, all, &mut out)?;
            all = true;
            let (line, at, interrupted) = self.line(app, &ask, &lines, &mut out)?;
            let line = match line {
                Ok(Some(line)) => {
                    unreadable = 0;
                    line
                }
                Ok(None) => return Ok(()),
                // Not text. Nothing of it is used, and it does not go on for ever.
                Err(e) if e.kind() == io::ErrorKind::InvalidData && unreadable < 10 => {
                    unreadable += 1;
                    say(&mut out, "", &e.to_string())?;
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            let Some(line) = line.strip_suffix('\n') else {
                // It was cut there: `yes 1` could be the start of `yes 12`.
                return Ok(());
            };
            let line = line.trim();
            let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
            if word == self.word("quit") {
                return Ok(());
            }
            if word.is_empty() {
                continue;
            }
            all = ![self.word("yes"), self.word("no")].contains(&word);
            match self.obey(app, word, rest.trim(), at) {
                Ok(lines) => {
                    for line in lines {
                        say(&mut out, "", &line)?;
                    }
                }
                Err(e) => {
                    if interrupted && ["not_used", "too_soon"].contains(&&*e.code) {
                        self.quiet = Some(Instant::now() + QUIET);
                    }
                    self.failed(&e, &mut out)?;
                }
            }
        }
    }
    /// Waits for the person. Meanwhile it does what the assistants ask, and shows what is new to answer:
    /// then the last value is true. The terminal keeps what was half typed.
    fn line(
        &mut self,
        app: &mut S,
        ask: &SyncSender<()>,
        lines: &Receiver<Read>,
        out: &mut impl Write,
    ) -> Result<(io::Result<Option<String>>, Instant, bool), Fail> {
        let (mut mark, mut failures) = (Mark::default(), 0);
        let (mut new, mut interrupted) = (false, false);
        // If that thread is gone, the next line says so.
        let _ = ask.send(());
        loop {
            // A failure here is usually for a moment, and nothing is lost. After a second, it is said.
            match self.desk.serve(app) {
                Ok(_) => failures = 0,
                Err(e) => {
                    failures += 1;
                    if failures == 20 {
                        self.failed(&e, out)?;
                    }
                }
            }
            if self.desk.changed_since(&mut mark) {
                match self.desk.list() {
                    Ok(list) => new = pending(&list).any(|id| !self.seen.contains(id)),
                    // Look again the next time.
                    Err(_) => mark = Mark::default(),
                }
            }
            if new && self.quiet.is_none_or(|end| Instant::now() >= end) {
                new = false;
                interrupted = true;
                writeln!(out, "\n{}", self.word("new_request"))?;
                let before = self.waiting.clone();
                self.draw(app, false, out)?;
                self.mixed |= !before.is_empty() && before != self.waiting;
            }
            match lines.recv_timeout(LOOK) {
                Ok((line, at)) => return Ok((line, at, interrupted)),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    return Ok((Ok(None), Instant::now(), false));
                }
            }
        }
    }

    fn help(&self) -> String {
        let n = self.word("number");
        let mut all: Vec<String> = self
            .own
            .iter()
            .map(|o| format!("{} {}", o.name, o.takes).trim().to_owned())
            .collect();
        for (i, (w, _)) in WORDS[..COMMANDS].iter().enumerate() {
            let w = self.word(w);
            all.push(if i < 4 { format!("{w} {n}") } else { w.into() });
        }
        format!("{}. {}", all.join(" | "), self.word("look"))
    }
    /// The number of this id, always the same.
    fn number(&mut self, id: &str) -> usize {
        let at = self.seen.iter().position(|x| x == id);
        at.unwrap_or_else(|| {
            self.seen.push(id.to_owned());
            self.seen.len() - 1
        }) + 1
    }
    /// Without `all`, only the requests that wait and the one just answered. If there is none, all of them.
    fn draw(&mut self, app: &mut S, all: bool, out: &mut impl Write) -> Result<(), Fail> {
        let start = Instant::now();
        // What cannot be read now is said, and the person can try again.
        if let Err(e) = app.reload() {
            self.failed(&e, out)?;
        }
        if all {
            self.draw_around(app, out)?;
        }
        self.draw_requests(all, out)?;
        write!(out, "> ")?;
        out.flush()?;
        // It may have taken a while, for example with the terminal stopped.
        self.desk.drawn_since(start);
        Ok(())
    }
    /// The state, who is connected and what is not asked.
    fn draw_around(&mut self, app: &mut S, out: &mut impl Write) -> Result<(), Fail> {
        if let Some(show) = &mut self.show {
            for line in show(app) {
                say(out, "", &line)?;
            }
        }
        match self.desk.connections() {
            Ok(l) => {
                let name = |c: &Connection| c.name.as_deref().map(quoted);
                let name = |c| name(c).unwrap_or_else(|| self.word("no_name").into());
                let mut now: Vec<String> = l.iter().map(name).collect();
                now.sort();
                if now != self.connected {
                    let nobody = [self.word("nobody").to_owned()];
                    for name in if now.is_empty() {
                        &nobody[..]
                    } else {
                        &now[..]
                    } {
                        say(out, "", &format!("{} {name}", self.word("connected")))?;
                    }
                    self.connected = now;
                }
            }
            Err(e) => self.failed(&e, out)?,
        }
        match self.desk.blocked() {
            Ok(l) => {
                for b in l {
                    let n = self.number(&b.id);
                    let topic = b.topic.map(|t| format!(" ({t})")).unwrap_or_default();
                    let text = format!("[{n}] {} {}{topic}", self.word("not_asked"), b.action);
                    say(out, "", &text)?;
                }
            }
            Err(e) => self.failed(&e, out)?,
        }
        Ok(())
    }
    fn draw_requests(&mut self, all: bool, out: &mut impl Write) -> Result<(), Fail> {
        self.waiting.clear();
        let just = self.just.take();
        match self.desk.requests() {
            Ok(l) => {
                self.waiting = pending(&l).cloned().collect();
                let matters =
                    |r: &RequestInfo| r.answer == Answer::Pending || just.as_ref() == Some(&r.id);
                let all = all || !l.iter().any(matters);
                for r in l.into_iter().filter(|r| all || matters(r)) {
                    let n = self.number(&r.id);
                    let answer = self.word(match r.answer {
                        Answer::Pending => "pending",
                        Answer::Accepted => "accepted",
                        Answer::Rejected => "rejected",
                    });
                    say(out, "", &format!("[{n}] {answer}: {}", r.action))?;
                    for line in r.text().split('\n') {
                        say(out, "    ", line)?;
                    }
                    // The assistant's own words go last and quoted, so that they cannot pass for ours.
                    let by: Vec<String> = r.asked_by().into_iter().map(quoted).collect();
                    let by = format!("{} {}", self.word("asked_by"), by.join(", "));
                    say(out, "    ", &by)?;
                    if !r.reason.is_empty() {
                        let why = format!("{} {}", self.word("reason"), quoted(&r.reason));
                        say(out, "    ", &why)?;
                    }
                    if r.answer == Answer::Accepted {
                        // It is still here, so nobody has used it. A yes does nothing by itself.
                        say(out, "", self.word("not_done"))?;
                    }
                }
            }
            Err(e) => self.failed(&e, out)?,
        }
        if !self.waiting.is_empty() {
            let one = self.waiting.len() == 1;
            let n = if one { "" } else { self.word("number") };
            let how = ["yes", "no"].map(|w| format!("{} {n}", self.word(w)).trim().to_owned());
            let how = format!("{} {}", self.word("answer_with"), how.join(" | "));
            say(out, "", &how)?;
        }
        Ok(())
    }
    fn failed(&self, e: &Fail, out: &mut impl Write) -> io::Result<()> {
        let own = self.words.iter().rev().find(|w| w.0 == e.code);
        say(out, "", own.map_or(&e.message, |w| &w.1))
    }

    /// The change may be one of an assistant that the person had not seen, so it says which.
    fn undo(&self, app: &mut S) -> Result<Vec<String>, Fail> {
        let (what, kept) = self.desk.undo_which(app, None)?;
        let mut lines = Vec::new();
        if let Some(u) = what {
            let mut line = format!("{} {}", self.word("undone"), u.action);
            if !u.person {
                line += &format!(", {} {}", self.word("by"), quoted(&u.by));
            }
            // An assistant can choose the keys of a map.
            let back = u.fields.iter().filter(|f| !kept.contains(f));
            let mut names: Vec<String> =
                back.filter(|f| !f.is_empty()).map(|f| quoted(f)).collect();
            if names.len() > 8 {
                names.truncate(8);
                names.push("...".into());
            }
            if !names.is_empty() {
                line += &format!(": {}", names.join(", "));
            }
            lines.push(line);
        }
        if !kept.is_empty() {
            let kept: Vec<String> = kept.iter().map(|f| quoted(f)).collect();
            lines.push(format!("{} {}", self.word("secret"), kept.join(", ")));
        }
        Ok(lines)
    }

    /// Returns what there is to say about it.
    fn obey(
        &mut self,
        app: &mut S,
        word: &str,
        rest: &str,
        at: Instant,
    ) -> Result<Vec<String>, Fail> {
        let desk = self.desk;
        if let Some(own) = self.own.iter_mut().find(|o| o.name == word) {
            return (own.run)(desk, app, rest).map(|()| Vec::new());
        }
        let done = if word == self.word("yes") {
            let id = self.which(rest, at)?.to_owned();
            desk.accept_at(&id, at).map(|()| self.just = Some(id))
        } else if word == self.word("no") {
            let id = self.which(rest, at)?.to_owned();
            desk.reject(&id).map(|()| self.just = Some(id))
        } else if word == self.word("never") {
            let id = self.id(rest)?;
            let list = desk.list()?;
            match list.iter().find(|r| r.id == id) {
                Some(r) => desk.block(&r.action, None),
                None => Err(Fail::new(
                    "stale_request",
                    "That request is not there any more.",
                )),
            }
        } else if word == self.word("allow") {
            desk.unblock(self.id(rest)?)
        } else if word == self.word("undo") {
            if rest.is_empty() {
                return self.undo(app);
            }
            Err(Fail::new(
                "unknown_command",
                "This undoes the last change, and nothing goes after it.",
            ))
        } else {
            Err(Fail::new(
                "unknown_command",
                format!("There is no such command. {}", self.help()),
            ))
        };
        done.map(|()| Vec::new())
    }
    /// The request that a yes or a no is for. Without a number, only the one that the person had in front.
    fn which(&self, number: &str, at: Instant) -> Result<&str, Fail> {
        if !number.is_empty() {
            return self.id(number);
        }
        let now = self.desk.list()?;
        let now: Vec<&String> = pending(&now).collect();
        let same = !self.mixed && now.iter().copied().eq(&self.waiting);
        match &self.waiting[..] {
            [id] if same && self.desk.could_accept(id, at) => Ok(id),
            // There is none, or there are more: the usual answer.
            [] | [_, _, ..] if same => self.id(number),
            _ => Err(Fail::new("not_used", self.word("not_used"))),
        }
    }
    fn id(&self, number: &str) -> Result<&str, Fail> {
        number
            .parse::<usize>()
            .ok()
            .and_then(|n| self.seen.get(n.checked_sub(1)?))
            .map(String::as_str)
            .ok_or_else(|| {
                Fail::new(
                    "which_one",
                    "Say which one, with the number that is shown beside it.",
                )
            })
    }
}
