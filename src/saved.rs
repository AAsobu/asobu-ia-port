use crate::{Call, Fail, State, Status, util};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    ops::{Deref, DerefMut},
    path::PathBuf,
};

type Rule<T> = Box<dyn Fn(&T) -> Result<(), Fail> + Send + Sync>;
type Teller<T> = Box<dyn Fn(&T) -> Status + Send + Sync>;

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
    secrets: Vec<String>,
    can_change: Option<Rule<T>>,
    check: Option<Rule<T>>,
    status: Option<Teller<T>>,
}

impl<T: Serialize + DeserializeOwned + Clone> Saved<T> {
    /// Reads the file, or starts with `first` if there is none yet. A file that cannot be understood
    /// is an error, and it is never overwritten.
    pub fn open(path: impl Into<PathBuf>, first: T) -> Result<Self, Fail> {
        let mut s = Self {
            data: first.clone(),
            first,
            path: path.into(),
            secrets: Vec::new(),
            can_change: None,
            check: None,
            status: None,
        };
        s.read()?;
        Ok(s)
    }
    /// A field whose value the port never writes in its own files: `token`, `accounts.*.password`.
    /// Your own file still holds it, and your actions decide what they answer. A wrong name does
    /// nothing, so check the spelling.
    pub fn secret(mut self, field: impl Into<String>) -> Self {
        self.secrets.push(field.into());
        self
    }
    /// Refuses every change by an assistant while this fails, for example while a job is running. It
    /// looks at the state before the change; for the one after it, use [`check`](Saved::check).
    pub fn can_change(
        mut self,
        rule: impl Fn(&T) -> Result<(), Fail> + Send + Sync + 'static,
    ) -> Self {
        self.can_change = Some(Box::new(rule));
        self
    }
    /// Refuses to save a state that breaks this rule.
    pub fn check(mut self, rule: impl Fn(&T) -> Result<(), Fail> + Send + Sync + 'static) -> Self {
        self.check = Some(Box::new(rule));
        self
    }
    /// What `status` answers.
    pub fn status(mut self, status: impl Fn(&T) -> Status + Send + Sync + 'static) -> Self {
        self.status = Some(Box::new(status));
        self
    }
    fn read(&mut self) -> Result<(), Fail> {
        let bad = |e: String| {
            Fail::new(
                "bad_file",
                format!("The saved state cannot be read, and it was left alone: {e}"),
            )
        };
        self.data = match util::read(&self.path).map_err(|e| bad(e.to_string()))? {
            Some(b) => serde_json::from_slice(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b))
                .map_err(|e| bad(place(&e)))?,
            None => self.first.clone(),
        };
        Ok(())
    }
}

/// Where, but not what: the text of the error could carry a value from the file.
fn place(e: &serde_json::Error) -> String {
    format!("line {}, column {}", e.line(), e.column())
}

impl<T> Deref for Saved<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.data
    }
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
    fn before(&self) -> T {
        self.data.clone()
    }
    fn rollback(&mut self, before: T) {
        self.data = before;
    }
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
        Ok(util::write_whole(&self.path, &text, true)?)
    }
    fn can_change(&self) -> Result<(), Fail> {
        self.can_change.as_ref().map_or(Ok(()), |f| f(&self.data))
    }
    fn validate(&self, _: &T, _: &Call<'_>) -> Result<(), Fail> {
        self.check.as_ref().map_or(Ok(()), |f| f(&self.data))
    }
    fn snapshot(&self) -> Option<Value> {
        serde_json::to_value(&self.data).ok()
    }
    fn restore(&mut self, state: Value) -> Result<(), Fail> {
        self.data = serde_json::from_value(state)
            .map_err(|_| Fail::new("cannot_undo", "The old values do not fit the app any more."))?;
        Ok(())
    }
    fn secret_fields(&self) -> Vec<String> {
        self.secrets.clone()
    }
    fn status(&self) -> Status {
        self.status
            .as_ref()
            .map_or_else(Status::standby, |f| f(&self.data))
    }
}
