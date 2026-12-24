use crate::{Answer, Desk, Fail, Mark, State, util::visible};
use std::{
    io::{self, BufRead, IsTerminal, Write, stdin, stdout},
    sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    thread,
    time::Duration,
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
    ("no_name", "(no name)"),
    ("pending", "WAITING FOR YOU"),
    ("accepted", "accepted"),
    ("rejected", "refused"),
    ("asked_by", "asked by"),
    ("reason", "it says:"),
    ("blocked", "never asked again:"),
    ("secret", "Not undone, because it is secret:"),
    (
        "new_request",
        "An assistant asks for something. Press Enter to see it.",
    ),
    // Failures, by their code. These say more than one thing, so the usual text is the one they bring.
    ("unknown_command", ""),
    ("which_one", ""),
    ("stale_request", ""),
    ("too_soon", ""),
    ("no_such_block", ""),
    ("too_many_blocks", ""),
    ("nothing_to_undo", ""),
    ("changed_since", ""),
    ("cannot_undo", ""),
    ("busy", ""),
];
const COMMANDS: usize = 6;
/// What an assistant says of itself. The quotes inside are written `\\"`, and many spaces are one: with
/// them, a long text could reach the start of a line of the screen where it wants to.
fn quoted(text: &str) -> String {
    let text: Vec<&str> = text.split_whitespace().collect();
    visible(&serde_json::Value::from(text.join(" ")).to_string())
}
/// How often it looks for calls and new requests while the person types.
const LOOK: Duration = Duration::from_millis(50);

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
/// It shows what the assistants ask and who is connected, and understands:
///
/// | | |
/// |---|---|
/// | `yes 3`, `no 3` | Answers request 3 |
/// | `never 3` | No to everything that the action of request 3 asks, until the program ends |
/// | `allow 4` | Takes back a `never`: it can be asked again |
/// | `undo` | Undoes the last change |
/// | `quit` | Ends |
///
/// A number belongs to one request for as long as the console runs, so an answer cannot fall on another
/// one, and there is no yes without a number. The rules are those of [`Desk`], also
/// [the pause before a yes](crate::Options::yes_after).
pub struct Console<'a, S> {
    desk: &'a Desk<S>,
    show: Option<Show<'a, S>>,
    own: Vec<Own<'a, S>>,
    words: Vec<(String, String)>,
    /// The ids shown. The number of each one is its place, from 1.
    seen: Vec<String>,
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
        }
    }
}

impl<'a, S: State + 'static> Console<'a, S> {
    /// What to show of your state each time, one text for each line. Characters that hide or reorder
    /// text, or that a terminal obeys, are written out.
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
    /// `connected`, `no_name`, `pending`, `accepted`, `rejected`, `asked_by`, `reason`, `blocked`, `secret`
    /// and `new_request`, and the message of a failure by its code: `unknown_command`, `which_one`,
    /// `stale_request`, `too_soon`, `no_such_block`, `too_many_blocks`, `nothing_to_undo`,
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
                    if send.send(r).is_err() {
                        return;
                    }
                }
            })?;
        writeln!(out, "{}", self.help())?;
        let mut unreadable = 0;
        loop {
            self.draw(app, &mut out)?;
            let line = match self.line(app, &ask, &lines, &mut out)? {
                Ok(Some(line)) => {
                    unreadable = 0;
                    line
                }
                Ok(None) => return Ok(()),
                // Not text. Nothing of it is used, and it does not go on for ever.
                Err(e) if e.kind() == io::ErrorKind::InvalidData && unreadable < 10 => {
                    unreadable += 1;
                    writeln!(out, "{}", visible(&e.to_string()))?;
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            let line = line.trim();
            let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
            if word == self.word("quit") {
                return Ok(());
            }
            if word.is_empty() {
                continue;
            }
            match self.obey(app, word, rest.trim()) {
                Ok(kept) if kept.is_empty() => {}
                Ok(kept) => {
                    let kept = visible(&kept.join(", "));
                    writeln!(out, "{} {kept}", self.word("secret"))?;
                }
                Err(e) => self.failed(&e, &mut out)?,
            }
        }
    }
    /// Waits for the person. Meanwhile it does what the assistants ask, and says when there is something
    /// to answer.
    fn line(
        &mut self,
        app: &mut S,
        ask: &SyncSender<()>,
        lines: &Receiver<io::Result<Option<String>>>,
        out: &mut impl Write,
    ) -> Result<io::Result<Option<String>>, Fail> {
        let (mut mark, mut told, mut failures) = (Mark::default(), Vec::new(), 0);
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
                let mut list = self.desk.list().unwrap_or_default();
                list.retain(|r| r.answer == Answer::Pending);
                let list: Vec<String> = list.into_iter().map(|r| r.id).collect();
                let new = |id: &String| !self.seen.contains(id) && !told.contains(id);
                if list.iter().any(new) {
                    write!(out, "\n{}\n> ", self.word("new_request"))?;
                    out.flush()?;
                }
                told = list;
            }
            match lines.recv_timeout(LOOK) {
                Ok(line) => return Ok(line),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(Ok(None)),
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
    fn draw(&mut self, app: &mut S, out: &mut impl Write) -> Result<(), Fail> {
        // What cannot be read now is said, and the person can try again.
        if let Err(e) = app.reload() {
            self.failed(&e, out)?;
        }
        if let Some(show) = &mut self.show {
            for line in show(app) {
                writeln!(out, "{}", visible(&line))?;
            }
        }
        match self.desk.connections() {
            Ok(l) => {
                for c in l {
                    let name = c.name.as_deref().map(quoted);
                    let name = name.as_deref().unwrap_or(self.word("no_name"));
                    writeln!(out, "{} {name}", self.word("connected"))?;
                }
            }
            Err(e) => self.failed(&e, out)?,
        }
        match self.desk.blocked() {
            Ok(l) => {
                for b in l {
                    let n = self.number(&b.id);
                    let topic = b.topic.map(|t| format!(" ({t})")).unwrap_or_default();
                    writeln!(out, "[{n}] {} {}{topic}", self.word("blocked"), b.action)?;
                }
            }
            Err(e) => self.failed(&e, out)?,
        }
        match self.desk.requests() {
            Ok(l) => {
                for r in l {
                    let n = self.number(&r.id);
                    let answer = self.word(match r.answer {
                        Answer::Pending => "pending",
                        Answer::Accepted => "accepted",
                        Answer::Rejected => "rejected",
                    });
                    writeln!(out, "[{n}] {answer}")?;
                    writeln!(out, "    {}", r.text().replace('\n', "\n    "))?;
                    // The assistant's own words go last and quoted, so that they cannot pass for ours.
                    let by: Vec<String> = r.asked_by().into_iter().map(quoted).collect();
                    writeln!(out, "    {} {}", self.word("asked_by"), by.join(", "))?;
                    if !r.reason.is_empty() {
                        writeln!(out, "    {} {}", self.word("reason"), quoted(&r.reason))?;
                    }
                }
            }
            Err(e) => self.failed(&e, out)?,
        }
        write!(out, "> ")?;
        out.flush()?;
        Ok(())
    }
    fn failed(&self, e: &Fail, out: &mut impl Write) -> io::Result<()> {
        let own = self.words.iter().rev().find(|w| w.0 == e.code);
        writeln!(out, "{}", visible(own.map_or(&e.message, |w| &w.1)))
    }

    /// Returns the fields that undo left as they are.
    fn obey(&mut self, app: &mut S, word: &str, rest: &str) -> Result<Vec<String>, Fail> {
        let desk = self.desk;
        if let Some(own) = self.own.iter_mut().find(|o| o.name == word) {
            return (own.run)(desk, app, rest).map(|()| Vec::new());
        }
        let done = if word == self.word("yes") {
            desk.accept(self.id(rest)?)
        } else if word == self.word("no") {
            desk.reject(self.id(rest)?)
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
                return desk.undo(app, None);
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
