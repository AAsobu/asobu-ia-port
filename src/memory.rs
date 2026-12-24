//! The state of an app that has no file, only the memory of its window. How the calls of other processes
//! reach that window is in `mailbox.rs`.

use crate::{Call, Fail, State, Status, saved::Rules};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    ops::{Deref, DerefMut},
    sync::atomic::{AtomicU64, Ordering::Relaxed},
};

static NEXT: AtomicU64 = AtomicU64::new(1);

/// Your type, kept only in the memory of your window. Like [`Saved`](crate::Saved), without a file:
/// it dereferences to your type, and undo and revisions work.
///
/// The process that an assistant starts cannot see your window's memory, so it hands each call to the
/// window, and [`Desk::serve`](crate::Desk::serve) does it there. While the window is closed nothing
/// can be read or changed.
///
/// You can change it directly, for example while the person types: assistants see it the next time
/// they look. Use [`Desk::change`](crate::Desk::change) for what should be in the history and can be
/// undone. If your type has fields with `#[serde(skip)]`, see [`keep`](Memory::keep).
///
/// In the window's process there has to be only one, the one you give to `serve`. A call made with
/// another one is handed over like those of another process.
///
/// ```
/// # use asobu_ia_port::Memory;
/// #[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
/// struct Board { cards: Vec<String> }
///
/// let mut app = Memory::new(Board::default());
/// app.cards.push("first".into());
/// ```
pub struct Memory<T> {
    data: T,
    rules: Rules<T>,
    id: u64,
}
impl<T: Serialize + DeserializeOwned + Clone> Memory<T> {
    /// Starts with this. In the process of an assistant it is never used.
    pub fn new(data: T) -> Self {
        Self {
            data,
            rules: Rules::default(),
            id: NEXT.fetch_add(1, Relaxed),
        }
    }
}
crate::saved::rules!(Memory);

impl<T> DerefMut for Memory<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.data
    }
}

impl<T: Serialize + DeserializeOwned + Clone> State for Memory<T> {
    type Before = T;
    fn in_memory() -> bool {
        true
    }
    fn identity(&self) -> u64 {
        self.id
    }
    fn reload(&mut self) -> Result<(), Fail> {
        Ok(())
    }
    fn save(&mut self) -> Result<(), Fail> {
        Ok(())
    }
    crate::saved::shared!();
}
