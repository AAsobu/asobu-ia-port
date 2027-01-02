//! How an app declares its port, and what is checked before it can be used.

use super::{Inner, Port};
use crate::{
    Action, Arg, Fail, Options, Panel, RevisionCheck, State, Store, action::Builtin, files::Files,
    panel,
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

/// Collects the declaration. See [`Port::new`].
pub struct Builder<S> {
    pub(super) name: String,
    pub(super) version: String,
    pub(super) folder: PathBuf,
    pub(super) guide: String,
    pub(super) actions: Vec<Action<S>>,
    pub(super) options: Options,
    pub(super) panels: Vec<Panel>,
    pub(super) store: Option<Box<dyn Store>>,
}
impl<S: State + 'static> Builder<S> {
    /// What an assistant should know, in your words. `help` returns it.
    pub fn guide(mut self, text: impl Into<String>) -> Self {
        self.guide = text.into();
        self
    }
    /// Adds an action. One called `help`, `status`, `requests`, `changes`, `undo` or `wait`
    /// takes the place of the one that comes included. With the data in memory, `result` is taken.
    pub fn action(mut self, a: Action<S>) -> Self {
        self.actions.push(a);
        self
    }
    /// Changes the settings.
    pub fn options(mut self, o: Options) -> Self {
        self.options = o;
        self
    }
    /// Adds a page that some chats show when an assistant uses one of your actions. See [`Panel`].
    pub fn panel(mut self, p: Panel) -> Self {
        self.panels.push(p);
        self
    }
    /// Keeps the port's lists somewhere else. Default: files in the port's folder. See [`Store`].
    pub fn store(mut self, s: impl Store + 'static) -> Self {
        self.store = Some(Box::new(s));
        self
    }
    /// Checks the declaration and prepares the folder.
    pub fn build(self) -> Result<Port<S>, Fail> {
        let Self {
            name,
            version,
            folder,
            guide,
            mut actions,
            options,
            mut panels,
            store,
        } = self;
        check::<S>(&actions, &options).map_err(|m| Fail::new("invalid_setup", m))?;
        for b in Builtin::ALL {
            let new = Action::builtin(b, &options);
            let off = match b {
                Builtin::Changes | Builtin::Undo => options.undo == 0,
                Builtin::Wait => !options.follow.on,
                Builtin::Result => !S::in_memory(),
                _ => false,
            };
            if !off && !actions.iter().any(|a| a.base.name == new.base.name) {
                actions.push(new);
            }
        }
        for a in actions.iter_mut().filter(|a| a.changes()) {
            if options.revision != RevisionCheck::Off {
                a.base.args.push(Arg::revision(
                    options.word("revision"),
                    options.revision == RevisionCheck::Required,
                ));
            }
            a.base
                .args
                .push(Arg::text(options.word("reason")).help(
                    "Why, in one sentence. The person reads it if they have to accept this.",
                ));
        }
        for p in &mut panels {
            p.describe(&actions)
                .map_err(|m| Fail::new("invalid_setup", m))?;
        }
        if let Some(m) = panel::mistake(&panels, &actions) {
            return Err(Fail::new("invalid_setup", m));
        }
        let files = Files::open(folder, S::in_memory(), store)?;
        Ok(Port {
            inner: Arc::new(Inner {
                name,
                version,
                guide,
                actions,
                options,
                panels,
                files,
                here: Mutex::default(),
            }),
        })
    }
}

/// What is wrong in the declaration, if something is.
fn check<S: State + 'static>(actions: &[Action<S>], options: &Options) -> Result<(), String> {
    if let Some(m) = options.wrong_words() {
        return Err(m);
    }
    // An action of the app takes the place of an included one on purpose, by using its name. With
    // a word chosen by the app, it can only be a mistake.
    let taken = |(old, new): &&(String, String)| {
        (old == "follow" || Builtin::ALL.iter().any(|b| b.name() == old))
            && actions.iter().any(|a| a.base.name == *new)
    };
    if let Some((old, new)) = options.words.iter().find(taken) {
        return Err(format!(
            "`{new}` cannot be the new name of `{old}`: the app has an action called like that."
        ));
    }
    for (i, a) in actions.iter().enumerate() {
        if let Some(m) = a.mistake(options) {
            return Err(m);
        }
        if actions[..i].iter().any(|b| b.base.name == a.base.name) {
            return Err(format!("`{}` is there twice.", a.base.name));
        }
    }
    let collect = options.word(Builtin::Result.name());
    if S::in_memory() && actions.iter().any(|a| a.base.name == collect) {
        return Err(format!(
            "`{collect}` is how the answer of a slow call is collected. Give yours another name."
        ));
    }
    Ok(())
}
