//! Changing the state, by an assistant or by the person. Everything that changes it goes through
//! `Inner::change`.

use super::{Inner, names, undo::needs};
use crate::{
    Call, Done, Fail, History, Request, State,
    action::AskFn,
    chat::Asking,
    desk::HistoryEntry,
    diff::{self, Field},
    files::Undo,
    requests::{self, Gate},
    util,
};
use serde_json::{Map, Value};
use std::{
    cell::{Cell, RefCell},
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
};

type Body<'j, S, R> = dyn FnMut(&mut S, &Call<'_>) -> Result<R, Fail> + 'j;

/// One change, by an assistant or by the person.
pub(crate) struct Job<'j> {
    pub action: &'j str,
    pub by: &'j str,
    pub via: &'j str,
    pub person: bool,
    pub outside: bool,
    pub args: &'j Map<String, Value>,
    pub shown: &'j Map<String, Value>,
    pub reason: &'j str,
    pub revision: Option<&'j Value>,
    /// This is an undo: `Inner::undo` leaves here the entry it chose, and that one goes away once it is saved.
    pub undoing: Option<&'j RefCell<Option<Undo>>>,
    pub chat: Option<&'j Asking>,
}
pub(crate) struct Outcome<R> {
    pub value: R,
    pub revision: Option<Value>,
    pub warning: Option<String>,
}
impl From<Outcome<Value>> for Done {
    fn from(o: Outcome<Value>) -> Self {
        Self {
            data: o.value,
            revision: o.revision,
            warning: o.warning,
        }
    }
}

impl<S: State + 'static> Inner<S> {
    /// The only way anything gets changed. In order: lock, read again, revision, permission, your
    /// code, check, spend the permission, note how to undo it, save, history. Any failure goes back.
    pub fn change<R>(
        &self,
        app: &mut S,
        job: &Job<'_>,
        ask: Option<&AskFn<S>>,
        body: &mut Body<'_, S, R>,
    ) -> Result<Outcome<R>, Fail> {
        if !job.person {
            app.can_change()?;
        }
        // From here to the end, nobody else can change anything.
        let _lock = self.files.lock()?;
        app.reload()?;
        if let Some(given) = job.revision {
            self.same_revision(app, given)?;
        }
        if !job.person {
            app.can_change()?;
        }
        // An `ask` action needs its yes here, before its own code runs.
        let gate = Gate {
            files: &self.files,
            options: &self.options,
            app: &self.name,
            action: job.action,
            args: job.args,
            shown: job.shown,
            reason: job.reason,
            by: job.by,
            via: job.via,
            at_once: job.outside,
            chat: job.chat,
            in_chat: Cell::new(false),
            used: RefCell::default(),
            allowed: Cell::new(false),
        };
        let call = Call {
            args: job.args,
            by: job.by,
            person: job.person,
            gate: Some(&gate),
        };
        if let Some(ask) = ask {
            // A failure here is about something that cannot be done: the person is not asked.
            let q: Request = ask(app, &call)?;
            call.need_yes(q)?;
        }

        // Run it and save it. `before` is to go back if anything fails.
        let (before, old, id) = (app.before(), app.snapshot(), app.identity());
        let mut noted = None;
        let r = catch_unwind(AssertUnwindSafe(|| {
            self.apply(app, job, &call, &gate, &before, old, body, &mut noted)
        }));
        let r = match r {
            Ok(r) => r,
            Err(panic) => {
                // The app may go on after this, so it must not go on with half a change, nor with a
                // permission for something that may have been done.
                app.rollback(before);
                self.still_here(id, app);
                let _ = gate.spend();
                if let Some(old) = &noted {
                    let _ = self.files.save_undo(old);
                }
                let _ = self.log(job, &gate, &[], Some("action_failed".into()));
                resume_unwind(panic);
            }
        };
        let back = r.is_err() || job.outside;
        if back {
            app.rollback(before);
        }
        if self.still_here(id, app) && !back {
            // Another document, perhaps: a yes about the old one is not good for this one.
            let _ = requests::end_answers(&self.files);
        }
        if let (Err(_), Some(old)) = (&r, &noted) {
            // It was never saved. If this fails too, undo finds out by itself.
            let _ = self.files.save_undo(old);
        }
        // Write in the history how it ended. If that fails, the change is still good.
        let (value, fields, error) = match r {
            Ok((v, f)) => (Ok(v), f, None),
            Err(e) => (Err(e.clone()), Vec::new(), Some(e.code.to_string())),
        };
        let logged = self.log(job, &gate, &fields, error);
        value.map(|value| Outcome {
            value,
            revision: self.revision(app),
            warning: logged.err().map(|_| "history_not_written".into()),
        })
    }

    fn same_revision(&self, app: &S, given: &Value) -> Result<(), Fail> {
        let now = self
            .current(app)
            .ok_or_else(|| Fail::new("no_revision", "This app has no revisions."))?;
        if !now.is(given) {
            return Err(Fail::new(
                "revision_changed",
                "The state changed after you read it, and nothing was done. Read again and decide again.",
            ));
        }
        Ok(())
    }

    /// From the action's own code until it is saved. If it fails after `noted` is set, the list for undo
    /// may be written already, and has to go back to that.
    #[allow(clippy::too_many_arguments)]
    fn apply<R>(
        &self,
        app: &mut S,
        job: &Job<'_>,
        call: &Call<'_>,
        gate: &Gate<'_>,
        before: &S::Before,
        old: Option<Value>,
        body: &mut Body<'_, S, R>,
        noted: &mut Option<Vec<Undo>>,
    ) -> Result<(R, Vec<Field>), Fail> {
        // The action's own code.
        let value = body(app, call)?;
        if job.outside {
            return Ok((value, Vec::new()));
        }
        let new = app.snapshot();
        // Without a snapshot there is no way to know, so it is always saved.
        if old.is_some() && old == new {
            gate.spend()?;
            return Ok((value, Vec::new()));
        }
        // The new state is good, so the yes is used up, before anything is saved.
        app.validate(before, call)?;
        gate.spend()?;
        let fields = match (&old, &new) {
            (Some(a), Some(b)) => {
                // The arguments that are not shown as they are.
                let secret = |(k, v): &(&String, &Value)| job.shown.get(*k) != Some(*v);
                let values: Vec<&Value> = job.args.iter().filter(secret).map(|(_, v)| v).collect();
                diff::hide(diff::diff(a, b), &app.secret_fields(), &values)
            }
            _ => Vec::new(),
        };
        // Without both snapshots nobody knows what changed: it could be anything.
        let known = old.is_some() && new.is_some();
        if gate.allowed.get() {
            if known {
                self.files
                    .add_permitted(fields.iter().map(|f| f.path.as_slice()))?;
            } else {
                self.files.add_permitted([&[][..]])?;
            }
        }
        // The note for undo is also written before the change it is about.
        if job.undoing.is_none() {
            self.note_undo(job, &fields, known, noted)?;
        }
        app.save()?;
        // From here on it is done, whatever happens to the rest.
        *noted = None;
        if let Some(u) = job.undoing.and_then(|u| u.borrow().clone()) {
            let _ = self.forget(&u.id);
        }
        let _ = self.files.touch();
        Ok((value, fields))
    }

    /// Writes down how to undo this change. `known`: whether `fields` is all that changed. What the list
    /// was before goes into `noted` before writing, so that it can go back.
    fn note_undo(
        &self,
        job: &Job<'_>,
        fields: &[Field],
        known: bool,
        noted: &mut Option<Vec<Undo>>,
    ) -> Result<(), Fail> {
        if self.options.undo == 0 || !known {
            // This change leaves no note, so older ones must not be undone over it.
            let mut list = self.files.undo()?;
            let all = list.clone();
            let free = |f: &Field| !fields.iter().any(|g| diff::related(&f.path, &g.path));
            list.retain(|u| known && u.fields.iter().all(free));
            if list.len() != all.len() {
                *noted = Some(all);
                self.files.save_undo(&list)?;
            }
        }
        if self.options.undo > 0 && !fields.is_empty() {
            let permitted = self.files.permitted()?;
            let u = Undo {
                asked: fields.iter().any(|f| !f.secret && needs(f, &permitted)),
                id: util::random_id(),
                at: util::now(),
                by: job.by.into(),
                via: job.via.into(),
                person: job.person,
                action: job.action.into(),
                fields: fields.to_vec(),
            };
            let mut list = self.files.undo()?;
            *noted = Some(list.clone());
            list.push(u);
            list.drain(..list.len().saturating_sub(self.options.undo));
            self.files.save_undo(&list)?;
        }
        Ok(())
    }

    fn log(
        &self,
        job: &Job<'_>,
        gate: &Gate<'_>,
        fields: &[Field],
        error: Option<String>,
    ) -> Result<(), Fail> {
        if self.options.history == History::Off {
            return Ok(());
        }
        let all = self.options.history == History::Values;
        self.files.log_history(&HistoryEntry {
            at: util::now(),
            by: job.by.into(),
            via: job.via.into(),
            person: job.person,
            action: job.action.into(),
            fields: names(fields),
            error,
            yes_in: gate
                .allowed
                .get()
                .then(|| if gate.in_chat.get() { "chat" } else { "app" }.into()),
            args: all.then(|| job.shown.clone()),
            values: all.then(|| serde_json::to_value(fields).unwrap_or_default()),
        })
    }
}
