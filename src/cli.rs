use crate::{Caller, Fail, Port, State};
use serde_json::{Map, Value};
use std::{
    io::{self, Write},
    process::ExitCode,
};

const USAGE: &str = "Use: ai [--name NAME] [--read-only] ACTION [argument=value ...], or --json '{...}' instead of the arguments. Repeat a list: tag=a tag=b.";

impl<S: State + 'static> Port<S> {
    /// Put this first in `main`. If the program was started as `yourapp ai ...` or `yourapp mcp`,
    /// it does that and returns how to end; otherwise it returns `None` and your app goes on.
    pub fn run_from_args(&self, app: &mut S) -> Option<ExitCode> {
        let mut args = std::env::args_os()
            .skip(1)
            .map(|a| a.to_string_lossy().into_owned());
        let done = match args.next()?.as_str() {
            "ai" => self.cli(app, args, io::stdout().lock()),
            "mcp" => {
                let rest: Vec<String> = args.collect();
                match rest.iter().map(String::as_str).collect::<Vec<_>>()[..] {
                    [] => self
                        .mcp(app, false, io::stdin().lock(), io::stdout().lock())
                        .map(|()| true),
                    ["--read-only"] => self
                        .mcp(app, true, io::stdin().lock(), io::stdout().lock())
                        .map(|()| true),
                    _ => {
                        eprintln!("Use: mcp [--read-only]");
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
        let bad = |m: String| Fail::new("invalid_argument", format!("{m} {USAGE}"));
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
                let v = args.next().and_then(|t| serde_json::from_str(&t).ok());
                let (Some(Value::Object(m)), None) = (v, args.next()) else {
                    return Err(bad(
                        "`--json` takes one object, and nothing after it.".into()
                    ));
                };
                return Ok((who, action, m));
            }
            first = false;
            // The value is not repeated back: it could be a secret.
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
