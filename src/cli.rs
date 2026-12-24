//! The command line: turns `yourapp ai add text=Hello` into a call, and writes its answer as one line of
//! JSON. [`Port::run_from_args`] is also what starts the MCP server. Errors here must not repeat the value of
//! an argument, because it could be a secret.

use crate::{Caller, Fail, Port, State};
use serde_json::{Map, Value};
use std::{
    io::{self, IsTerminal, Read, Write},
    process::ExitCode,
};

/// `ai` is the word the app starts with.
fn usage(ai: &str) -> String {
    format!(
        "Use: {ai} [--name NAME] [--read-only] ACTION [argument=value ...]. Instead of the arguments, --json '{{...}}', or --json - to read that object from the standard input. Repeat a list: tag=a tag=b."
    )
}
/// For `help`: what is hard to guess from [`usage`].
pub(crate) fn examples(ai: &str) -> [String; 3] {
    [
        format!(
            "With spaces: {ai} ACTION \"title=Buy milk and bread\" (or --title \"Buy milk and bread\")."
        ),
        format!(
            "With quotes or line breaks, send JSON through the standard input, because some shells take the quotes away (Windows PowerShell 5 does). In PowerShell: '{{\"title\": \"Read \\\"Dune\\\"\"}}' | yourapp {ai} ACTION --json -"
        ),
        "If letters with accents get lost on the way, write them in the JSON as \\u00e9.".into(),
    ]
}

/// The object that comes through the standard input, or what is wrong with it.
fn read_object(from: impl Read, max: usize) -> Result<Map<String, Value>, String> {
    let mut b = Vec::new();
    from.take((max as u64).saturating_add(1))
        .read_to_end(&mut b)
        .map_err(|_| "The standard input could not be read.")?;
    if b.len() > max {
        return Err(format!(
            "What came through the standard input is longer than {max} bytes."
        ));
    }
    let text = std::str::from_utf8(&b)
        .map_err(|_| "What came through the standard input is not UTF-8. Write the letters with accents as \\u00e9.")?;
    // Some shells put this mark first.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text).trim();
    if text.is_empty() {
        return Err("Nothing came through the standard input.".into());
    }
    serde_json::from_str(text)
        .map_err(|_| "What came through the standard input is not one JSON object.".into())
}

impl<S: State + 'static> Port<S> {
    /// Put this first in `main`. If the program was started as `yourapp ai ...` or `yourapp mcp`,
    /// it does that and returns how to end; otherwise it returns `None` and your app goes on.
    /// For other words, see [`Options::start_words`](crate::Options::start_words).
    pub fn run_from_args(&self, app: &mut S) -> Option<ExitCode> {
        let args = std::env::args_os().skip(1);
        self.start(app, args.map(|a| a.to_string_lossy().into_owned()))
    }
    fn start(&self, app: &mut S, mut args: impl Iterator<Item = String>) -> Option<ExitCode> {
        let [ai, mcp] = &self.inner.options.start;
        let done = match args.next()? {
            a if a == *ai => self.cli(app, args, io::stdout().lock()),
            a if a == *mcp => {
                let rest: Vec<String> = args.collect();
                match rest.iter().map(String::as_str).collect::<Vec<_>>()[..] {
                    [] => self
                        .mcp(app, false, io::stdin().lock(), io::stdout().lock())
                        .map(|()| true),
                    ["--read-only"] => self
                        .mcp(app, true, io::stdin().lock(), io::stdout().lock())
                        .map(|()| true),
                    _ => {
                        eprintln!("Use: {mcp} [--read-only]");
                        Ok(false)
                    }
                }
            }
            _ => return None,
        };
        Some(if done.unwrap_or(false) {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        })
    }

    /// One action from the command line. It writes one line of JSON in ASCII, and returns whether the
    /// action worked. `follow` writes one line for each thing that happens, and takes its time. `args` starts after `ai`.
    /// With `--json -` it reads the standard input.
    pub fn cli(
        &self,
        app: &mut S,
        args: impl IntoIterator<Item = String>,
        mut out: impl Write,
    ) -> io::Result<bool> {
        let r = self.parse(args.into_iter()).map(|(who, action, args)| {
            let own = self.inner.actions.iter().any(|a| a.base.name == action);
            (
                who,
                action == self.inner.options.word("follow") && !own && self.inner.options.follow.on,
                action,
                args,
            )
        });
        let r = match r {
            Ok((who, true, _, args)) => {
                return self.follow(app, &who, &args, |v| {
                    writeln!(out, "{}", crate::util::ascii(v))?;
                    out.flush()
                });
            }
            Ok((who, _, action, args)) => self.call(app, &who, &action, args),
            Err(e) => Err(e),
        };
        writeln!(
            out,
            "{}",
            crate::util::ascii(&self.inner.options.answer(&r))
        )?;
        out.flush()?;
        Ok(r.is_ok())
    }

    fn parse(
        &self,
        mut args: impl Iterator<Item = String>,
    ) -> Result<(Caller, String, Map<String, Value>), Fail> {
        let bad = |m: String| {
            Fail::new(
                "invalid_argument",
                format!("{m} {}", usage(&self.inner.options.start[0])),
            )
        };
        // Before the action: who is calling.
        let (mut name, mut read_only) = (None, false);
        let action = loop {
            match args.next() {
                None => break self.inner.options.word("help").to_owned(),
                Some(a) if a == "--read-only" => read_only = true,
                Some(a) if a == "--name" => {
                    name = Some(
                        args.next()
                            .ok_or_else(|| bad("`--name` needs a name.".into()))?,
                    )
                }
                Some(a) if a.starts_with('-') => return Err(bad("Unknown option.".into())),
                Some(a) => break a,
            }
        };
        let who = Caller::new(name.as_deref(), "cli")
            .read_only(read_only)
            .can_wait(true);
        // After it: its arguments, one by one, or all of them in one object.
        let known = self
            .inner
            .actions
            .iter()
            .find(|a| a.base.name == action)
            .map_or(&[][..], |a| &a.base.args[..]);
        let mut out = Map::new();
        let mut first = true;
        while let Some(a) = args.next() {
            if a == "--json" && first {
                let (text, more) = (args.next(), args.next().is_some());
                let m = match text.as_deref() {
                    Some("-") if !more => {
                        let input = io::stdin();
                        // Somebody would have to type it, and an assistant would wait for ever.
                        if input.is_terminal() {
                            return Err(bad("`--json -` needs the object piped into it.".into()));
                        }
                        read_object(input.lock(), self.inner.options.max_message).map_err(bad)?
                    }
                    t => match t.map(serde_json::from_str) {
                        Some(Ok(Value::Object(m))) if !more => m,
                        _ => {
                            return Err(bad("`--json` takes one object, and nothing after it. If your shell takes the quotes away, pipe the object into `--json -`.".into()));
                        }
                    },
                };
                return Ok((who, action, m));
            }
            first = false;
            // The value is not repeated back: it could be a secret.
            let declared = |k: &str| known.iter().any(|x| x.name == k);
            let before = |a: &str| a.split_once('=').map(|(k, _)| k.to_owned());
            let a = match a.strip_prefix("--") {
                None => a,
                // These say who is calling and how: after the action they could be taken for an argument.
                Some(k)
                    if ["name", "read-only", "json"].contains(&&*before(k).unwrap_or(k.into())) =>
                {
                    return Err(bad(
                        "`--name` and `--read-only` go before the action, and `--json` alone after it. An argument with that name is written name=value, without `--`.".into(),
                    ));
                }
                Some(k) if k.contains('=') => k.to_owned(),
                // Some shells drop an empty value, and then what comes next is another argument.
                Some(k) => match args.next() {
                    Some(v)
                        if !v.starts_with("--") && !before(&v).is_some_and(|k| declared(&k)) =>
                    {
                        format!("{k}={v}")
                    }
                    _ => {
                        return Err(bad(
                            "An argument has no value. Write name=value, or name= if it is empty."
                                .into(),
                        ));
                    }
                },
            };
            let (k, v) = a
                .split_once('=')
                .ok_or_else(|| bad("Every argument is written name=value.".into()))?;
            let arg = known.iter().find(|x| x.name == k);
            let old = out.remove(k);
            if old.is_some() && !arg.is_some_and(|x| x.repeats()) {
                return Err(bad(format!(
                    "`{}` is there twice.",
                    crate::util::clip(k, 40)
                )));
            }
            out.insert(
                k.to_owned(),
                arg.map_or_else(|| v.into(), |x| x.parse(v, old)),
            );
        }
        Ok((who, action, out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_object_from_the_standard_input() {
        let read = |b: &[u8]| read_object(b, 99);
        let v = read(b"\xef\xbb\xbf{\"a\": \"say \\\"hi\\\"\\n\\u00e9\"}\r\n").unwrap();
        assert_eq!(v["a"], "say \"hi\"\n\u{e9}");
        for (bad, why) in [
            (&b""[..], "Nothing came"),
            (b"\r\n", "Nothing came"),
            (b"{", "one JSON object"),
            (b"{} {}", "one JSON object"),
            (b"[]", "one JSON object"),
            (b"{\"a\": \"\xff\"}", "not UTF-8"),
        ] {
            let e = read(bad).unwrap_err();
            assert!(e.contains(why), "{e}");
        }
        let long = format!("{{\"a\":\"{}\"}}", "a".repeat(91));
        assert_eq!(long.len(), 99);
        assert!(read(long.as_bytes()).is_ok());
        assert!(
            read(format!("{long} ").as_bytes())
                .unwrap_err()
                .contains("99 bytes")
        );
    }
}

#[cfg(test)]
mod starting {
    use crate::{Memory, Options, Port, change, read};
    use serde_json::json;
    use std::{env, fs};

    #[test]
    fn other_words_give_no_other_permission() {
        let dir = env::temp_dir().join(format!("ia-port-words-{}", std::process::id()));
        let port = |o| {
            Port::<Memory<u32>>::new("t", "1", &dir)
                .options(o)
                .action(change("up", "").run(|n: &mut Memory<u32>, _| {
                    **n += 1;
                    Ok(json!({}))
                }))
                .action(read("show", "").run(|_, c| Ok(json!(c.by()))))
                .build()
                .unwrap()
        };
        let p = port(Options::new().start_words("robot", "robot-mcp"));
        let mut n = Memory::new(0);
        let desk = p.desk().unwrap();
        desk.serve(&mut n).unwrap();
        let mut start = |line: &str| {
            let args = line.split(' ').map(String::from);
            p.start(&mut n, args).map(|_| *n)
        };
        assert_eq!(start("robot --read-only up"), Some(0));
        assert_eq!(start("robot --name x up"), Some(1));
        assert_eq!(start("robot-mcp up"), Some(1), "that is not how it is used");
        for line in ["ai up", "mcp", "up", "--read-only robot up"] {
            assert_eq!(start(line), None, "{line}");
        }
        let tried = desk.activity().unwrap();
        let errors: Vec<_> = tried.iter().map(|a| a.error.as_deref()).collect();
        assert_eq!(errors, [Some("read_only_connection"), None]);
        assert_eq!(tried[1].by, "x");
        drop(desk);
        fs::remove_dir_all(&dir).unwrap();
    }
}
