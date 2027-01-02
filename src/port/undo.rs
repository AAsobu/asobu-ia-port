//! Undoing one change, field by field.

use super::{Inner, Job, Outcome, names};
use crate::{
    Call, Done, Fail, Request, State,
    diff::{self, Field},
    files::Undo,
};
use serde_json::{Value, json};
use std::cell::RefCell;

impl<S: State + 'static> Inner<S> {
    pub(super) fn forget(&self, id: &str) -> Result<(), Fail> {
        let mut list = self.files.undo()?;
        list.retain(|u| u.id != id);
        self.files.save_undo(&list)
    }

    /// For an assistant that calls `undo`, with the answer it gets.
    pub(super) fn undo_asked(
        &self,
        app: &mut S,
        job: Job<'_>,
        wanted: Option<&str>,
    ) -> Result<Done, Fail> {
        let id = RefCell::default();
        let job = Job {
            undoing: Some(&id),
            ..job
        };
        let o = self.undo(app, job, wanted)?;
        let data =
            json!({"undone": id.borrow().as_ref().map(|u: &Undo| &u.id), "not_undone": o.value});
        Ok(Done {
            data: self.options.said(data),
            revision: o.revision,
            warning: o.warning,
        })
    }

    /// Puts back the fields of one change. An assistant can only undo what assistants did, and needs
    /// the person again if a permission was behind any of it.
    /// Returns the fields that could not be put back because they are secret.
    pub fn undo(
        &self,
        app: &mut S,
        job: Job<'_>,
        id: Option<&str>,
    ) -> Result<Outcome<Vec<String>>, Fail> {
        let person = job.person;
        let chosen = job.undoing;
        self.change(app, &job, None, &mut |app: &mut S, call: &Call<'_>| {
            let now = app
                .snapshot()
                .ok_or_else(|| Fail::new("cannot_undo", "This app does not support undo."))?;
            let mut list = self.files.undo()?;
            // The last ones may be about something that was never saved: that is not a later change.
            while list.last().is_some_and(|u| {
                let open: Vec<Field> = u.fields.iter().filter(|f| !f.secret).cloned().collect();
                (person || !u.person) && !open.is_empty() && diff::is_before(&now, &open)
            }) {
                list.pop();
            }
            loop {
                let mine = |u: &Undo| (person || !u.person) && id.is_none_or(|id| u.id == id);
                let Some(p) = list.iter().rposition(mine) else {
                    return Err(Fail::new("nothing_to_undo", "There is nothing to undo."));
                };
                let (secret, open): (Vec<Field>, Vec<Field>) =
                    list[p].fields.iter().cloned().partition(|f| f.secret);
                if open.is_empty() {
                    return Err(Fail::new(
                        "holds_secret",
                        "That change only touched secrets, and their old values are not kept.",
                    ));
                }
                if diff::is_before(&now, &open) {
                    // It was never saved, or somebody already put it back.
                    list.remove(p);
                    continue;
                }
                let since = |f: &str| {
                    Fail::new(
                        "changed_since",
                        format!("`{f}` changed again after that, so nothing was undone."),
                    )
                };
                // Somebody may have chosen again the value that this change left.
                let later: Vec<&Field> = list[p + 1..].iter().flat_map(|u| &u.fields).collect();
                let again = |f: &&Field| later.iter().any(|l| diff::related(&f.path, &l.path));
                if let Some(f) = open.iter().find(again) {
                    return Err(since(&f.path.join(".")));
                }
                let back = diff::revert(&now, &open).map_err(|f| since(&f))?;
                let permitted = self.files.permitted()?;
                let ask = list[p].asked || open.iter().any(|f| needs(f, &permitted));
                let before = app.before();
                app.restore(back.clone())?;
                // Some types drop what does not fit, and that could be somebody's newer data.
                if app.snapshot() != Some(back) {
                    return Err(Fail::new(
                        "cannot_undo",
                        "The old values do not fit with what changed later, so nothing was undone.",
                    ));
                }
                if ask && !person {
                    // The person is asked only about what can be done, and sees what it means. If the
                    // answer is not a yes, this goes back like any other failure.
                    app.validate(&before, call)?;
                    let means = app.undo_details(&before);
                    call.need_yes(question(&list[p], &open, &secret, means))?;
                }
                if let Some(c) = chosen {
                    *c.borrow_mut() = Some(list[p].clone());
                }
                return Ok(names(&secret));
            }
        })
    }
}

/// What the person is asked before undoing this. `means` is what the app adds, or null.
fn question(u: &Undo, open: &[Field], secret: &[Field], means: Value) -> Request {
    let one = |f: &Field| json!({"field": f.path.join("."), "now": f.after, "back_to": f.before});
    let mut details = json!({"change": u.id, "fields": open.iter().map(one).collect::<Vec<_>>()});
    if !means.is_null() {
        details["means"] = means;
    }
    let mut says: Vec<String> = open.iter().chain(secret).flat_map(diff::back).collect();
    if let Some(means) = details.get("means") {
        says.push(format!("The app adds: {means}"));
    }
    let mut q = Request::new(format!("Undo `{}`", u.action))
        .topic(&u.action)
        .details(details);
    q.says = says;
    q
}

/// Whether putting this field back could step around the person.
pub(super) fn needs(f: &Field, permitted: &[Vec<String>]) -> bool {
    permitted.iter().any(|p| diff::related(&f.path, p))
}
