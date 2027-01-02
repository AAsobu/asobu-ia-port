//! The state of an app that lives in one JSON file. It is read again before each change, because another
//! process may have written it, and it is replaced whole, so that a cut never leaves half a file.

use crate::{Call, Fail, State, Status, util};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    ops::{Deref, DerefMut},
    path::PathBuf,
};

type Rule<T> = Box<dyn Fn(&T) -> Result<(), Fail> + Send + Sync>;
type Keeper<T> = Box<dyn Fn(&T, &mut T) + Send + Sync>;
type Teller<T> = Box<dyn Fn(&T) -> Status + Send + Sync>;
type Explainer<T> = Box<dyn Fn(&T, &T) -> Value + Send + Sync>;

/// What [`Saved`] and [`Memory`](crate::Memory) can be told.
pub(crate) struct Rules<T> {
    pub secrets: Vec<String>,
    pub can_change: Option<Rule<T>>,
    pub check: Option<Rule<T>>,
    pub status: Option<Teller<T>>,
    pub unwatched: Vec<String>,
    pub keep: Option<Keeper<T>>,
    pub undo_details: Option<Explainer<T>>,
}
impl<T> Rules<T> {
    /// `new` was read from JSON, so what serde skips is not in it.
    pub fn replace(&self, data: &mut T, mut new: T) {
        if let Some(f) = &self.keep {
            f(data, &mut new);
        }
        *data = new;
    }
}
impl<T> Default for Rules<T> {
    fn default() -> Self {
        Self {
            secrets: Vec::new(),
            can_change: None,
            check: None,
            status: None,
            unwatched: Vec::new(),
            keep: None,
            undo_details: None,
        }
    }
}
macro_rules! rules {
    ($t:ident) => {
        impl<T: Serialize + DeserializeOwned + Clone> $t<T> {
            /// A field whose value the port never writes in its own files: `token`, `accounts.*.password`.
            /// Your own file, if there is one, still holds it, and your actions decide what they answer: with
            /// [`Memory`](crate::Memory), an answer stays in a file until it is collected. A wrong name does nothing,
            /// so check the spelling.
            pub fn secret(mut self, field: impl Into<String>) -> Self {
                self.rules.secrets.push(field.into());
                self
            }
            /// Refuses every change by an assistant while this fails, for example while a job is running. It
            /// looks at the state before the change; for the one after it, use [`check`](Self::check).
            pub fn can_change(
                mut self,
                rule: impl Fn(&T) -> Result<(), Fail> + Send + Sync + 'static,
            ) -> Self {
                self.rules.can_change = Some(Box::new(rule));
                self
            }
            /// Refuses a change that leaves a state that breaks this rule.
            pub fn check(
                mut self,
                rule: impl Fn(&T) -> Result<(), Fail> + Send + Sync + 'static,
            ) -> Self {
                self.rules.check = Some(Box::new(rule));
                self
            }
            /// A field that moves by itself, such as a percentage. It does not make another revision: `wait`
            /// and `follow` do not tell it, and an assistant can change the rest meanwhile. Written like in
            /// [`secret`](Self::secret). Inside a list: `jobs.*.percent`.
            pub fn unwatched(mut self, field: impl Into<String>) -> Self {
                self.rules.unwatched.push(field.into());
                self
            }
            /// For fields with `#[serde(skip)]`. Undo, and reading the file, make your type again from JSON,
            /// and those fields come out empty. Here you pass them from the old one to the new one:
            /// `.keep(|old, new| new.draft = old.draft.clone())`.
            pub fn keep(mut self, f: impl Fn(&T, &mut T) + Send + Sync + 'static) -> Self {
                self.rules.keep = Some(Box::new(f));
                self
            }
            /// What else the person should see before letting an assistant undo something. It gets the
            /// state now and the one that undoing would leave. The request already has the fields that
            /// change, so this is for what they mean. The yes is tied to it, and it is kept in a file, so
            /// leave secrets out.
            pub fn undo_details(
                mut self,
                f: impl Fn(&T, &T) -> Value + Send + Sync + 'static,
            ) -> Self {
                self.rules.undo_details = Some(Box::new(f));
                self
            }
            /// What `status` answers.
            pub fn status(mut self, status: impl Fn(&T) -> Status + Send + Sync + 'static) -> Self {
                self.rules.status = Some(Box::new(status));
                self
            }
        }
        impl<T> Deref for $t<T> {
            type Target = T;
            fn deref(&self) -> &T {
                &self.data
            }
        }
    };
}
pub(crate) use rules;
/// The part of [`State`] that is the same with a file and without it.
macro_rules! shared {
    () => {
        fn before(&self) -> T {
            self.data.clone()
        }
        fn rollback(&mut self, before: T) {
            self.data = before;
        }
        fn can_change(&self) -> Result<(), Fail> {
            self.rules
                .can_change
                .as_ref()
                .map_or(Ok(()), |f| f(&self.data))
        }
        fn validate(&self, _: &T, _: &Call<'_>) -> Result<(), Fail> {
            self.rules.check.as_ref().map_or(Ok(()), |f| f(&self.data))
        }
        fn snapshot(&self) -> Option<Value> {
            serde_json::to_value(&self.data).ok()
        }
        fn restore(&mut self, state: Value) -> Result<(), Fail> {
            let new = serde_json::from_value(state).map_err(|_| {
                Fail::new("cannot_undo", "The old values do not fit the app any more.")
            })?;
            self.rules.replace(&mut self.data, new);
            Ok(())
        }
        fn undo_details(&self, now: &T) -> Value {
            self.rules
                .undo_details
                .as_ref()
                .map_or(Value::Null, |f| f(now, &self.data))
        }
        fn secret_fields(&self) -> Vec<String> {
            self.rules.secrets.clone()
        }
        fn unwatched_fields(&self) -> Vec<String> {
            self.rules.unwatched.clone()
        }
        fn status(&self) -> Status {
            self.rules
                .status
                .as_ref()
                .map_or_else(Status::standby, |f| f(&self.data))
        }
    };
}
pub(crate) use shared;
rules!(Saved);

/// Your type, kept in one JSON file. The port takes care of reading, saving, going back, undo and
/// revisions. Use it as if it were your type: it dereferences to it.
///
/// For sets, use `BTreeSet` and not `HashSet`: its order is not stable, so the revision would change
/// by itself. If two versions of your app can use the same file, add `#[serde(deny_unknown_fields)]`:
/// otherwise the old one drops the fields it does not know when it saves.
///
/// ```no_run
/// # use asobu_ia_port::Saved;
/// #[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
/// struct Todo { tasks: Vec<String> }
///
/// let app = Saved::open("tasks.json", Todo::default())?;
/// println!("{} tasks", app.tasks.len());
/// # Ok::<(), asobu_ia_port::Fail>(())
/// ```
pub struct Saved<T> {
    data: T,
    /// What is used while there is no file.
    first: T,
    path: PathBuf,
    rules: Rules<T>,
}

impl<T: Serialize + DeserializeOwned + Clone> Saved<T> {
    /// Reads the file, or starts with `first` if there is none yet. A file that cannot be understood
    /// is an error, and it is never overwritten.
    pub fn open(path: impl Into<PathBuf>, first: T) -> Result<Self, Fail> {
        let mut s = Self {
            data: first.clone(),
            first,
            path: path.into(),
            rules: Rules::default(),
        };
        s.read()?;
        Ok(s)
    }
    fn read(&mut self) -> Result<(), Fail> {
        let bad = |e: String| {
            Fail::new(
                "bad_file",
                format!("The saved state cannot be read, and it was left alone: {e}"),
            )
        };
        let new = match util::read(&self.path).map_err(|e| bad(e.to_string()))? {
            Some(b) => serde_json::from_slice(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b))
                .map_err(|e| bad(place(&e)))?,
            None => self.first.clone(),
        };
        self.rules.replace(&mut self.data, new);
        Ok(())
    }
}

/// Where, but not what: the text of the error could carry a value from the file.
fn place(e: &serde_json::Error) -> String {
    format!("line {}, column {}", e.line(), e.column())
}

/// Changes made outside an action or [`Desk::change`](crate::Desk::change) are not saved, and are
/// lost the next time the port reads the file.
impl<T> DerefMut for Saved<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.data
    }
}

impl<T: Serialize + DeserializeOwned + Clone> State for Saved<T> {
    type Before = T;
    fn reload(&mut self) -> Result<(), Fail> {
        self.read()
    }
    fn save(&mut self) -> Result<(), Fail> {
        let text = serde_json::to_vec_pretty(&self.data)
            .map_err(|e| Fail::new("bad_file", e.to_string()))?;
        // A number that is not finite is written as `null`, for one: never leave behind a file that
        // the app could not open again.
        if let Err(e) = serde_json::from_slice::<T>(&text) {
            return Err(Fail::new(
                "cannot_save",
                format!(
                    "This state could not be read back, so it was not saved: {}",
                    place(&e)
                ),
            ));
        }
        Ok(util::write_theirs(&self.path, &text)?)
    }
    shared!();
}
