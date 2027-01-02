//! Everything that the port keeps between calls: requests, undo, history, activity, who is connected, and the
//! locks. It goes in the port's folder. The lists can go in a [`Store`] of the app instead, and requests and
//! undo stay in memory if the data does. What cannot be read must never end up giving a permission.

use crate::{
    Answer, Fail, RequestInfo, Store,
    desk::{Activity, Connection, HistoryEntry},
    diff::Field,
    util,
};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    thread::sleep,
    time::{Duration, Instant, SystemTime},
};

const STATE: &str = "state.lock";
const WINDOW: &str = "window.lock";
/// The names of the fields that needed the person. Always here, with the locks: a store that lost it or
/// went back to an old one would make undo free.
const PERMITTED: &str = "permitted.json";
/// The four things that a [`Store`] can be asked for. Never anything that comes from a call.
const REQUESTS: &str = "requests";
const UNDO: &str = "undo";
const ACTIVITY: &str = "activity";
const HISTORY: &str = "history";
/// Changes when something is written in a store: there is no file to look at.
const STORED: &str = "stored";
const HISTORY_FILE: &str = "history.jsonl";
/// The version of all that is in the folder, a space and 32 letters. Every version has to keep that first
/// number there: it is how the others know that the rest is not for them.
const KEY: &str = "key";
/// Another one for any change after which this version could misread something.
const VERSION: u32 = 1;

const PERMITTED_MAX: usize = 1000;
const HISTORY_MAX: u64 = 2 << 20;
/// A store gets all of it each time.
const HISTORY_STORED: usize = 256 << 10;

/// Everything the port keeps, in one folder. Locks are empty files of their own, because on Windows
/// a locked file cannot be read.
pub(crate) struct Files {
    dir: PathBuf,
    key: String,
    /// Where the lists are if the app keeps its data in memory: they hold parts of it.
    memory: Option<Mutex<Lists>>,
    store: Option<Box<dyn Store>>,
}
/// How a list travels to a store. A file does not need it: it is known by its place.
#[derive(Serialize, Deserialize)]
struct Kept<L> {
    /// Of any kind: another version could write it in another way.
    #[serde(default)]
    version: Value,
    name: String,
    folder: String,
    list: L,
}
/// A store that panics is one that fails: it must not cut a change in half, nor make one that was done
/// look as if it was not.
fn careful<T>(f: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    catch_unwind(AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err(io::Error::other("The store panicked.")))
}
/// What a list can hold.
pub(crate) trait Listed: Sized {
    fn read<'de, D: Deserializer<'de>>(d: D) -> Result<Self, D::Error>;
}
impl Listed for Undo {
    fn read<'de, D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Self::deserialize(d)
    }
}
struct One<T>(T);
impl<'de, T: Listed> Deserialize<'de> for One<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        T::read(d).map(One)
    }
}
fn bare<T>(l: Vec<One<T>>) -> Vec<T> {
    l.into_iter().map(|One(x)| x).collect()
}
/// Not being there is not the same as not being understood.
enum Found<T> {
    Nothing,
    Damaged,
    List(Vec<T>),
}
#[derive(Default)]
pub(crate) struct Lists {
    requests: Vec<RequestInfo>,
    undo: Vec<Undo>,
    permitted: Vec<Vec<String>>,
    /// Grows with every change to them.
    changes: u64,
}

/// Held until it is dropped. The system lets go of it if the program is cut.
pub(crate) struct Lock(File);
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// A change that can be undone.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Undo {
    pub id: String,
    pub at: u64,
    pub by: String,
    /// As in the history. Empty in the notes of an older version.
    #[serde(default)]
    pub via: String,
    pub person: bool,
    pub action: String,
    pub fields: Vec<Field>,
    /// Something in it had needed the person, then or before. It goes with the note, in case an old
    /// one comes back when the list of what was permitted is another.
    #[serde(default)]
    pub asked: bool,
}

impl Files {
    pub fn open(
        dir: PathBuf,
        in_memory: bool,
        store: Option<Box<dyn Store>>,
    ) -> Result<Self, Fail> {
        // Before touching anything.
        let there = read_key(&dir)?;
        let mut make = fs::DirBuilder::new();
        make.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
        make.create(dir.join("connections"))?;
        if in_memory {
            make.create(dir.join("calls"))?;
        }
        let mut files = Self {
            dir,
            key: String::new(),
            memory: in_memory.then(Mutex::default),
            store,
        };
        files.key = match there {
            Some(k) => k,
            None => {
                let _lock = files.lock()?;
                match read_key(&files.dir)? {
                    Some(k) => k,
                    None => {
                        let (k, path) = (util::random_id(), files.dir.join(KEY));
                        // With another key no request that is there matches, so none is a yes.
                        if let Some(b) = util::read(&path)? {
                            files.put_aside(KEY, &b)?;
                        }
                        util::write_whole(&path, format!("{VERSION} {k}").as_bytes(), true)?;
                        k
                    }
                }
            }
        };
        Ok(files)
    }
    /// Makes marks useless outside this folder.
    pub fn key(&self) -> &str {
        &self.key
    }

    fn lock_file(&self, name: &str) -> io::Result<File> {
        util::insist(util::INSIST, || {
            OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(self.dir.join(name))
        })
    }
    pub fn dir(&self) -> &Path {
        &self.dir
    }
    fn lists(&self) -> Option<MutexGuard<'_, Lists>> {
        let l = self.memory.as_ref()?;
        Some(l.lock().unwrap_or_else(PoisonError::into_inner))
    }
    /// For a window that opens or closes: what it had was about its own memory.
    pub fn forget_lists(&self) {
        if let Some(mut l) = self.lists() {
            let changes = l.changes + 1;
            *l = Lists {
                changes,
                ..Lists::default()
            };
        }
    }
    /// The window shows another state. The blocks stay: what the person never wants to be asked is not about
    /// one state.
    pub fn forget_state(&self) {
        let blocks = self.lists().map(|mut l| {
            l.requests.retain(RequestInfo::is_block);
            std::mem::take(&mut l.requests)
        });
        self.forget_lists();
        if let (Some(mut l), Some(b)) = (self.lists(), blocks) {
            l.requests = b;
        }
    }
    pub fn wait_lock(&self, name: &str, wait: Duration) -> Result<Lock, Fail> {
        let (f, end) = (self.lock_file(name)?, Instant::now() + wait);
        loop {
            match f.try_lock() {
                Ok(()) => return Ok(Lock(f)),
                Err(TryLockError::Error(e)) => return Err(e.into()),
                Err(TryLockError::WouldBlock) if Instant::now() < end => {
                    sleep(Duration::from_millis(15))
                }
                Err(TryLockError::WouldBlock) => {
                    return Err(Fail::new(
                        "busy",
                        "Somebody else is changing this right now. Try again in a few seconds.",
                    ));
                }
            }
        }
    }
    /// One change at a time, in any process. Taking it twice in a row fails with `busy`.
    pub fn lock(&self) -> Result<Lock, Fail> {
        // With the data in memory only the window comes here, and it cannot stop.
        let long = if self.memory.is_some() { 100 } else { 5000 };
        let lock = self.wait_lock(STATE, Duration::from_millis(long))?;
        // A newer program may have taken the folder while this one was open.
        read_key(&self.dir)?;
        Ok(lock)
    }
    /// Held by the window while it is open. Take [`Files::lock`] first, unless the lists are in memory.
    pub fn window(&self) -> Result<Lock, Fail> {
        self.wait_lock(WINDOW, Duration::from_millis(500))
            .map_err(|e| match &*e.code {
                "busy" => Fail::new("window_open", "Another window of this app is already open."),
                _ => e,
            })
    }
    pub fn window_open(&self) -> Result<bool, Fail> {
        held(&self.lock_file(WINDOW)?).map_err(Into::into)
    }

    /// Whose they are, so that what another folder left in the store is not taken for this one's.
    fn owner(&self) -> String {
        util::mark(&self.key, &"store".into())
    }
    fn find<T: Listed>(&self, name: &str) -> Result<Found<T>, Fail> {
        read_key(&self.dir)?;
        let Some(store) = &self.store else {
            let file = format!("{name}.json");
            let Some(b) = util::read(&self.dir.join(&file))? else {
                return Ok(Found::Nothing);
            };
            if let Ok(l) = serde_json::from_slice(&b) {
                return Ok(Found::List(bare(l)));
            }
            // The next one takes its place.
            self.put_aside(&file, &b)?;
            return Ok(Found::Damaged);
        };
        let Some(b) = careful(|| store.read(name))? else {
            return Ok(Found::Nothing);
        };
        let Ok(k) = serde_json::from_slice::<Kept<Value>>(&b) else {
            return Ok(Found::Damaged);
        };
        if k.name != name || k.folder != self.owner() {
            return Ok(Found::Damaged);
        }
        if k.version != VERSION {
            return Err(other_version("What the store has"));
        }
        Ok(serde_json::from_value(k.list).map_or(Found::Damaged, |l| Found::List(bare(l))))
    }
    /// Keeps what cannot be understood, the last one of each name.
    fn put_aside(&self, file: &str, bytes: &[u8]) -> io::Result<()> {
        let path = self.dir.join(format!("{file}.damaged"));
        if util::read(&path)?.as_deref() == Some(bytes) {
            return Ok(());
        }
        util::write_whole(&path, bytes, true)
    }
    /// A list that cannot be understood counts as empty: no permission comes out of it.
    fn list<T: Listed>(&self, name: &str) -> Result<Vec<T>, Fail> {
        Ok(match self.find(name)? {
            Found::List(l) => l,
            _ => Vec::new(),
        })
    }
    fn save_list<T: Serialize>(&self, name: &str, list: &[T], sure: bool) -> Result<(), Fail> {
        let bad = |e: serde_json::Error| Fail::new("io_error", e.to_string());
        let Some(store) = &self.store else {
            let bytes = serde_json::to_vec(list).map_err(bad)?;
            can_be_read(&bytes, sure)?;
            let path = self.dir.join(format!("{name}.json"));
            return Ok(util::write_whole(&path, &bytes, sure)?);
        };
        let kept = Kept {
            version: Value::from(VERSION),
            name: name.into(),
            folder: self.owner(),
            list,
        };
        let bytes = serde_json::to_vec(&kept).map_err(bad)?;
        can_be_read(&bytes, sure)?;
        careful(|| store.write(name, &bytes))?;
        // Only so that the window draws again.
        let _ = self.stamp(STORED);
        Ok(())
    }
    fn stamp(&self, name: &str) -> io::Result<()> {
        util::write_whole(&self.dir.join(name), util::random_id().as_bytes(), false)
    }
    pub fn requests(&self) -> Result<Vec<RequestInfo>, Fail> {
        match self.lists() {
            Some(m) => Ok(m.requests.clone()),
            None => self.list(REQUESTS),
        }
    }
    pub fn save_requests(&self, l: &[RequestInfo]) -> Result<(), Fail> {
        match self.lists() {
            Some(mut m) => {
                m.requests = l.to_vec();
                m.changes += 1;
                Ok(())
            }
            None => self.save_list(REQUESTS, l, true),
        }
    }
    /// When a window opens, every request before it ends: also those from when the app had no store,
    /// because a process from then may still be running.
    pub fn end_requests(&self) -> Result<(), Fail> {
        let old = self.dir.join("requests.json");
        if self.store.is_some() && self.memory.is_none() && old.try_exists()? {
            util::write_whole(&old, b"[]", true)?;
        }
        // Only to see whose it is. After any other failure it is emptied all the same: an old yes could be there.
        if self.memory.is_none()
            && let Err(e) = self.find::<RequestInfo>(REQUESTS)
            && e.code == "other_version"
        {
            return Err(e);
        }
        self.save_requests(&[])?;
        // Who waits for one of them has to know that it is gone.
        Ok(self.stamp("opened")?)
    }
    /// Another text each time that a window opens.
    pub fn opened(&self) -> Option<String> {
        util::read_text(&self.dir.join("opened")).ok()?
    }
    /// Every field that was ever changed with a permission. Undo looks here, because its own list
    /// forgets. An empty path stands for all of them: too many to list, or a list that was lost or cannot be read.
    pub fn permitted(&self) -> Result<Vec<Vec<String>>, Fail> {
        if let Some(m) = self.lists() {
            return Ok(m.permitted.clone());
        }
        Ok(match util::read(&self.dir.join(PERMITTED))? {
            Some(b) => serde_json::from_slice(&b).unwrap_or_else(|_| vec![Vec::new()]),
            None if self.nothing_to_undo()? => Vec::new(),
            None => vec![Vec::new()],
        })
    }
    /// From the first change on there is always a list, even if it is empty: so not being there while
    /// there is something to undo means that it was lost, and that is written down too.
    fn note_permitted(&self) -> Result<(), Fail> {
        if self.memory.is_some() || self.dir.join(PERMITTED).try_exists()? {
            return Ok(());
        }
        self.save_permitted(&self.permitted()?)
    }
    fn nothing_to_undo(&self) -> Result<bool, Fail> {
        Ok(match self.find::<Undo>(UNDO)? {
            Found::Nothing => true,
            Found::List(l) => l.is_empty(),
            Found::Damaged => false,
        })
    }
    pub fn add_permitted<'a>(
        &self,
        paths: impl IntoIterator<Item = &'a [String]>,
    ) -> Result<(), Fail> {
        self.note_permitted()?;
        let mut list = self.permitted()?;
        let old = list.len();
        for path in paths {
            if !list.iter().any(|p| path.starts_with(p)) {
                list.push(path.to_vec());
            }
        }
        if list.len() == old {
            return Ok(());
        }
        if list.len() > PERMITTED_MAX {
            list = vec![Vec::new()];
        }
        if let Some(mut m) = self.lists() {
            m.permitted = list;
            return Ok(());
        }
        self.save_permitted(&list)
    }
    fn save_permitted(&self, list: &[Vec<String>]) -> Result<(), Fail> {
        let b = serde_json::to_vec(list).map_err(|e| Fail::new("io_error", e.to_string()))?;
        Ok(util::write_whole(&self.dir.join(PERMITTED), &b, true)?)
    }
    pub fn undo(&self) -> Result<Vec<Undo>, Fail> {
        match self.lists() {
            Some(m) => Ok(m.undo.clone()),
            None => self.list(UNDO),
        }
    }
    pub fn save_undo(&self, l: &[Undo]) -> Result<(), Fail> {
        match self.lists() {
            Some(mut m) => {
                m.undo = l.to_vec();
                m.changes += 1;
                Ok(())
            }
            None => {
                self.note_permitted()?;
                self.save_list(UNDO, l, true)
            }
        }
    }
    pub fn activity(&self) -> Result<Vec<Activity>, Fail> {
        self.list(ACTIVITY)
    }
    /// Repeating the same call only counts it, so that polling does not push everything else out.
    pub fn log_activity(&self, new: Activity, keep: usize) -> Result<(), Fail> {
        if keep == 0 {
            return Ok(());
        }
        let long = if self.memory.is_some() { 50 } else { 1000 };
        let _lock = self.wait_lock("activity.lock", Duration::from_millis(long))?;
        let mut list = self.activity()?;
        match list.last_mut() {
            Some(l)
                if (&l.by, &l.via, &l.action, &l.error)
                    == (&new.by, &new.via, &new.action, &new.error) =>
            {
                l.at = new.at;
                l.times = l.times.saturating_add(1);
            }
            _ => list.push(new),
        }
        list.drain(..list.len().saturating_sub(keep));
        self.save_list(ACTIVITY, &list, false)
    }

    /// Called with the lock held.
    pub fn log_history(&self, e: &HistoryEntry) -> Result<(), Fail> {
        if self.store.is_some() {
            let mut list: Vec<HistoryEntry> = self.list(HISTORY)?;
            list.push(e.clone());
            let size = |e: &HistoryEntry| serde_json::to_vec(e).map_or(0, |b| b.len() + 1);
            let mut total: usize = list.iter().map(size).sum();
            let mut old = 0;
            while total > HISTORY_STORED && old + 1 < list.len() {
                total -= size(&list[old]);
                old += 1;
            }
            return self.save_list(HISTORY, &list[old..], false);
        }
        let path = self.dir.join(HISTORY_FILE);
        if fs::metadata(&path).is_ok_and(|m| m.len() > HISTORY_MAX) {
            fs::rename(&path, self.dir.join("history.old.jsonl"))?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(path)?;
        // If the last one was cut, this one does not go on in its line.
        let mut last = *b"\n";
        if file.metadata()?.len() > 0 {
            file.seek(SeekFrom::End(-1))?;
            file.read_exact(&mut last)?;
        }
        let mut line = if last == *b"\n" { vec![] } else { vec![b'\n'] };
        serde_json::to_writer(&mut line, e).map_err(|e| Fail::new("io_error", e.to_string()))?;
        line.push(b'\n');
        // In one go: whoever reads meanwhile sees whole lines.
        Ok(file.write_all(&line)?)
    }
    pub fn history(&self, max: usize) -> Result<Vec<HistoryEntry>, Fail> {
        let mut all = Vec::new();
        if self.store.is_some() {
            all = self.list(HISTORY)?;
        } else {
            for name in ["history.old.jsonl", HISTORY_FILE] {
                let text = util::read_text(&self.dir.join(name))?.unwrap_or_default();
                all.extend(text.lines().filter_map(|l| {
                    let One(e) = serde_json::from_str(l).ok()?;
                    Some(e)
                }));
            }
        }
        all.drain(..all.len().saturating_sub(max));
        Ok(all)
    }
    /// Lets the window know that the state is not what it read.
    pub fn touch(&self) -> Result<(), Fail> {
        Ok(self.stamp("last_change")?)
    }
    pub fn last_change(&self) -> Option<String> {
        util::read_text(&self.dir.join("last_change")).ok()?
    }
    pub fn stamps(&self) -> Vec<Option<(SystemTime, u64)>> {
        [
            "last_change",
            "requests.json",
            "undo.json",
            "activity.json",
            HISTORY_FILE,
            "connections",
            STORED,
        ]
        .iter()
        .map(|n| {
            fs::metadata(self.dir.join(n))
                .ok()
                .and_then(|m| Some((m.modified().ok()?, m.len())))
        })
        .chain(
            self.lists()
                .map(|m| Some((SystemTime::UNIX_EPOCH, m.changes))),
        )
        .collect()
    }

    pub fn connect(&self, info: Connection) -> Result<Presence, Fail> {
        // An app without a window never looks at them, and what cut programs left would stay there.
        let _ = self.connections();
        let id = util::random_id();
        let name = format!("connections/{id}.lock");
        let lock = self.wait_lock(&name, Duration::from_secs(1))?;
        let mut p = Presence {
            data: self.dir.join(format!("connections/{id}.json")),
            lock_path: self.dir.join(name),
            lock: Some(lock),
            info: None,
        };
        p.update(info);
        Ok(p)
    }
    /// Who is connected now. What was left by programs that were cut is cleaned up.
    pub fn connections(&self) -> Result<Vec<Connection>, Fail> {
        let mut out: Vec<Connection> = Vec::new();
        for e in fs::read_dir(self.dir.join("connections"))? {
            let path = e?.path();
            let name = path.file_name().and_then(|n| n.to_str());
            let Some((id, end)) = name.and_then(|n| n.split_once('.')) else {
                continue;
            };
            let ours = util::is_id(id) && ["json", "lock", "json.tmp"].contains(&end);
            let data = end == "json";
            if !ours || !(data || abandoned(&path, id)) {
                continue;
            }
            // The data is written after taking the lock, so data without a held lock is a leftover.
            let lock = path.with_file_name(format!("{id}.lock"));
            let alive = OpenOptions::new()
                .read(true)
                .write(true)
                .open(&lock)
                .and_then(|f| held(&f));
            let alive = match alive {
                Ok(yes) => yes,
                // If it is not known, it stays.
                Err(e) => e.kind() != io::ErrorKind::NotFound,
            };
            if !data {
                if !alive {
                    let _ = fs::remove_file(&path);
                }
                continue;
            }
            if !alive {
                let _ = fs::remove_file(&path);
                let _ = fs::remove_file(&lock);
            } else if let Some(One(c)) =
                util::read_text(&path)?.and_then(|t| serde_json::from_str(&t).ok())
            {
                out.push(c);
            }
        }
        out.sort_by(|a, b| (a.since, &a.name).cmp(&(b.since, &b.name)));
        Ok(out)
    }
    /// How many of these requests wait for an answer.
    pub fn waiting(list: &[RequestInfo]) -> usize {
        list.iter().filter(|r| r.answer == Answer::Pending).count()
    }
}

/// The key of a folder, or `None` if it has no good one. Fails if another version wrote it: then nothing
/// in it is read, and so no permission comes out of it, and nothing is written.
fn read_key(dir: &Path) -> Result<Option<String>, Fail> {
    let Some(text) = util::read_text(&dir.join(KEY))? else {
        return Ok(None);
    };
    let (version, key) = match text.split_once(' ') {
        Some((v, k)) => (v.parse::<i64>().ok(), k),
        // Before there were versions.
        None if util::is_id(&text) => (Some(0), ""),
        None => (None, ""),
    };
    match version {
        Some(v) if v == i64::from(VERSION) => Ok(util::is_id(key).then(|| key.to_owned())),
        Some(_) => Err(other_version(&format!(
            "`{}`",
            util::visible(&dir.display().to_string())
        ))),
        None => Ok(None),
    }
}
fn other_version(what: &str) -> Fail {
    Fail::new(
        "other_version",
        format!(
            "{what} was written by another version of this app. Nothing was done, and nothing in it was used or changed. Use that version. If you do not need its undo and history, close the app and remove it: the app's own data is not there."
        ),
    )
}

/// A lock, or a file on the way, without its data for a while: its program was cut before writing it.
fn abandoned(path: &Path, id: &str) -> bool {
    let old = fs::metadata(path)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > Duration::from_secs(60)));
    old && !path.with_file_name(format!("{id}.json")).exists()
}
/// A value can be too deep for it, and then all the list would be lost.
fn can_be_read(bytes: &[u8], sure: bool) -> Result<(), Fail> {
    if sure && serde_json::from_slice::<Value>(bytes).is_err() {
        return Err(Fail::new(
            "cannot_save",
            "What this changes or asks is too deep to be kept, so nothing was done.",
        ));
    }
    Ok(())
}

/// Whether somebody holds it. Several can look at once.
pub(crate) fn held(f: &File) -> io::Result<bool> {
    match f.try_lock_shared() {
        Ok(()) => f.unlock().map(|()| false),
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

/// One live connection. It ends when this is dropped or the program is cut.
pub(crate) struct Presence {
    data: PathBuf,
    lock_path: PathBuf,
    lock: Option<Lock>,
    info: Option<Connection>,
}
impl Presence {
    /// Only for show: failing here does not stop anything.
    pub fn update(&mut self, info: Connection) {
        if self.info.as_ref() != Some(&info) {
            if let Ok(bytes) = serde_json::to_vec(&info) {
                let _ = util::write_whole(&self.data, &bytes, false);
            }
            self.info = Some(info);
        }
    }
}
impl Drop for Presence {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.data);
        self.lock = None;
        let _ = fs::remove_file(&self.lock_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// `all` comes out as it went in, and what older files do not have is not missed.
    fn check<T: Listed + Serialize>(all: Value, optional: &[&str]) {
        let read = |v: &Value| serde_json::from_value::<One<T>>(v.clone()).map(|One(x)| x);
        let same = |x: T| serde_json::to_value(x).unwrap();
        assert_eq!(same(read(&all).unwrap()), all);
        for key in all.as_object().unwrap().keys() {
            let mut v = all.clone();
            v.as_object_mut().unwrap().remove(key);
            assert_eq!(read(&v).is_ok(), optional.contains(&key.as_str()), "{key}");
        }
    }
    #[test]
    fn lists_are_read_as_they_were_written() {
        check::<Activity>(
            json!({"at": 1, "by": "a", "via": "cli", "action": "x", "error": "e", "times": 2}),
            &["error"],
        );
        check::<Connection>(
            json!({"name": "a", "read_only": true, "since": 1}),
            &["name"],
        );
        check::<HistoryEntry>(
            json!({"at": 1, "by": "a", "via": "cli", "person": false, "action": "x",
                "fields": ["f"], "error": "e", "yes_in": "app", "args": {"n": 1}, "values": [1]}),
            &["error", "yes_in", "args", "values"],
        );
        // Above all, a no must never come back as a yes.
        for answer in ["pending", "accepted", "rejected"] {
            check::<RequestInfo>(
                json!({"id": "i", "action": "x", "topic": "t", "summary": "s", "details": {"d": 1},
                "args": {"n": 1}, "reason": "r", "by": "a", "via": "cli", "also": [["b", "mcp"]],
                "answer": answer, "asked_at": 1, "answered_at": 2, "blocked_by": "b",
                "mark": "m"}),
                &["topic", "via", "also", "answered_at", "blocked_by"],
            );
        }
    }
}
