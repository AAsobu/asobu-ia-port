//! Lets an app keep the lists of the port in a place of its own, such as a database, instead of in files.
//! Only `files.rs` uses it.

use std::io;

/// Where the port keeps what it has to remember, if not in files of its own folder. For example, to
/// encrypt it or to put it in your database. Give it to
/// [`Builder::store`](crate::Builder::store). Without one, the port uses files and there is nothing
/// to do.
///
/// `name` is one of these. A later version of the port can use others, so accept any name: one that you
/// never wrote is `None`. It is always short, of lowercase letters and `_`, and good for a file name.
///
/// | | What it is | How big |
/// |---|---|---|
/// | `requests` | What was asked to the person, and the answers | As many as `max_requests`, and those already answered |
/// | `undo` | The old and new values of the last changes | As many changes as `undo` says |
/// | `activity` | The last calls | As many as `activity` says |
/// | `history` | The last changes | Up to 256 KiB. One entry can be bigger if it keeps values |
///
/// What you get is all of it, not only what is new, and it replaces what was there. You do not have to
/// understand it: give back the same bytes.
///
/// Permissions depend on this, so it has to keep three promises:
///
/// - **When `write` returns `Ok`, it is done.** From then on every process reads the new bytes. Do not
///   keep a copy in memory to answer faster: an assistant is another process.
/// - **All or nothing.** If the program is cut in the middle, what is there is the old or the new.
/// - **Never go back.** An old copy of `requests` could bring back a yes that was already used. If you
///   restore a backup, leave `requests` out.
///
/// `requests` is read several times a second while an assistant waits or follows.
///
/// If something fails, return the error. Without `requests`, nothing that needs a yes is done; without
/// `undo`, nothing that can be undone is changed. If only `history` fails, the change is made and its
/// answer has the warning `history_not_written`; if `activity` fails, nobody is told. What is damaged,
/// cut or from another folder never gives permission; at most, the person is asked again.
///
/// The port calls one at a time for each name when it writes, but it can read meanwhile.
///
/// The port still needs its folder, for locks and for who is connected. Apps that keep their data in
/// memory also pass calls through it, for a moment. If you delete the folder, empty the store too.
///
/// One list always stays there, **without your encryption**: `permitted.json`, the names of the fields
/// that were changed with a yes, so that undoing them asks too. It has no values, but a name can say
/// something: in a map, it can be the address of a person. To keep the keys of `people` out of it, mark
/// the whole map with `.secret("people")`; `people.*` only hides what is under each key.
///
/// If your app used files before, undo and history start again. The old files stay, and you can delete
/// `requests.json`, `undo.json`, `activity.json`, `history.jsonl` and `history.old.jsonl`. Leave the
/// rest. Whenever you start using a store, change it or stop using it, close every process of the old
/// version first: one that goes on would still see the old answers of the person.
///
/// With [`Memory`](crate::Memory), requests and undo live in the window and only `activity` and
/// `history` come here.
///
/// ```
/// use asobu_ia_port::Store;
/// use std::{fs, io, path::PathBuf};
///
/// struct Sealed { dir: PathBuf }
/// # fn seal(b: &[u8]) -> Vec<u8> { b.iter().map(|b| b ^ 1).collect() }
/// # fn unseal(b: &[u8]) -> io::Result<Vec<u8>> { Ok(seal(b)) }
///
/// impl Store for Sealed {
///     fn read(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
///         match fs::read(self.dir.join(name)) {
///             Ok(b) => unseal(&b).map(Some),
///             Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
///             Err(e) => Err(e),
///         }
///     }
///     fn write(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
///         // Beside it and then over it, so that a cut never leaves a half.
///         let new = self.dir.join(format!("{name}.new"));
///         fs::write(&new, seal(bytes))?;
///         fs::rename(new, self.dir.join(name))
///     }
/// }
/// ```
pub trait Store: Send + Sync {
    /// The last bytes written with this name, or `None` if there never were any.
    fn read(&self, name: &str) -> io::Result<Option<Vec<u8>>>;
    /// Puts these bytes in place of the ones that were there.
    fn write(&self, name: &str, bytes: &[u8]) -> io::Result<()>;
}
