use crate::{
    Answer, Fail, RequestInfo,
    desk::{Activity, Connection, HistoryEntry},
    diff::Field,
    util,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    thread::sleep,
    time::{Duration, Instant, SystemTime},
};

const STATE: &str = "state.lock";
const WINDOW: &str = "window.lock";
const HISTORY: &str = "history.jsonl";
const PERMITTED: &str = "permitted.json";
const PERMITTED_MAX: usize = 1000;
const HISTORY_MAX: u64 = 2 << 20;

/// Everything the port keeps, in one folder. Locks are empty files of their own, because on Windows
/// a locked file cannot be read.
pub(crate) struct Files {
    dir: PathBuf,
    key: String,
    /// Where the lists are if the app keeps its data in memory: they hold parts of it.
    memory: Option<Mutex<Lists>>,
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
    pub person: bool,
    pub action: String,
    pub fields: Vec<Field>,
}

impl Files {
    pub fn open(dir: PathBuf, in_memory: bool) -> Result<Self, Fail> {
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
        };
        let path = files.dir.join("key");
        files.key = match util::read_text(&path)? {
            Some(k) if !k.is_empty() => k,
            _ => {
                let _lock = files.lock()?;
                match util::read_text(&path)? {
                    Some(k) if !k.is_empty() => k,
                    _ => {
                        let k = util::random_id();
                        util::write_whole(&path, k.as_bytes(), true)?;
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
        self.wait_lock(STATE, Duration::from_millis(long))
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

    /// A list that cannot be understood counts as empty: no permission comes out of it.
    fn list<T: DeserializeOwned>(&self, name: &str) -> Result<Vec<T>, Fail> {
        Ok(util::read(&self.dir.join(name))?
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default())
    }
    fn save_list<T: Serialize>(&self, name: &str, list: &[T], sure: bool) -> Result<(), Fail> {
        let bytes = serde_json::to_vec(list).map_err(|e| Fail::new("io_error", e.to_string()))?;
        Ok(util::write_whole(&self.dir.join(name), &bytes, sure)?)
    }
    pub fn requests(&self) -> Result<Vec<RequestInfo>, Fail> {
        match self.lists() {
            Some(m) => Ok(m.requests.clone()),
            None => self.list("requests.json"),
        }
    }
    pub fn save_requests(&self, l: &[RequestInfo]) -> Result<(), Fail> {
        match self.lists() {
            Some(mut m) => {
                m.requests = l.to_vec();
                m.changes += 1;
                Ok(())
            }
            None => self.save_list("requests.json", l, true),
        }
    }
    /// Every field that was ever changed with a permission. Undo looks here, because its own list
    /// forgets. An empty path stands for all of them: too many to list, or a list that cannot be read.
    pub fn permitted(&self) -> Result<Vec<Vec<String>>, Fail> {
        if let Some(m) = self.lists() {
            return Ok(m.permitted.clone());
        }
        Ok(match util::read(&self.dir.join(PERMITTED))? {
            None => Vec::new(),
            Some(b) => serde_json::from_slice(&b).unwrap_or_else(|_| vec![Vec::new()]),
        })
    }
    pub fn add_permitted<'a>(
        &self,
        paths: impl IntoIterator<Item = &'a [String]>,
    ) -> Result<(), Fail> {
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
        self.save_list(PERMITTED, &list, true)
    }
    pub fn undo(&self) -> Result<Vec<Undo>, Fail> {
        match self.lists() {
            Some(m) => Ok(m.undo.clone()),
            None => self.list("undo.json"),
        }
    }
    pub fn save_undo(&self, l: &[Undo]) -> Result<(), Fail> {
        match self.lists() {
            Some(mut m) => {
                m.undo = l.to_vec();
                m.changes += 1;
                Ok(())
            }
            None => self.save_list("undo.json", l, true),
        }
    }
    pub fn activity(&self) -> Result<Vec<Activity>, Fail> {
        self.list("activity.json")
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
                l.times += 1;
            }
            _ => list.push(new),
        }
        list.drain(..list.len().saturating_sub(keep));
        self.save_list("activity.json", &list, false)
    }

    /// Called with the lock held.
    pub fn log_history(&self, e: &HistoryEntry) -> Result<(), Fail> {
        let path = self.dir.join(HISTORY);
        if fs::metadata(&path).is_ok_and(|m| m.len() > HISTORY_MAX) {
            fs::rename(&path, self.dir.join("history.old.jsonl"))?;
        }
        let mut line = serde_json::to_vec(e).map_err(|e| Fail::new("io_error", e.to_string()))?;
        line.push(b'\n');
        // In one go: whoever reads meanwhile sees whole lines.
        Ok(OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?
            .write_all(&line)?)
    }
    pub fn history(&self, max: usize) -> Result<Vec<HistoryEntry>, Fail> {
        let mut all = Vec::new();
        for name in ["history.old.jsonl", HISTORY] {
            let text = util::read_text(&self.dir.join(name))?.unwrap_or_default();
            all.extend(text.lines().filter_map(|l| serde_json::from_str(l).ok()));
        }
        all.drain(..all.len().saturating_sub(max));
        Ok(all)
    }
    /// Lets the window know that the state is not what it read.
    pub fn touch(&self) -> Result<(), Fail> {
        Ok(util::write_whole(
            &self.dir.join("last_change"),
            util::random_id().as_bytes(),
            false,
        )?)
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
            HISTORY,
            "connections",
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
            let ours = path
                .file_stem()
                .and_then(|n| n.to_str())
                .is_some_and(util::is_id);
            if !ours || path.extension().is_none_or(|x| x != "json") {
                continue;
            }
            // The data is written after taking the lock, so data without a held lock is a leftover.
            let lock = path.with_extension("lock");
            let alive = OpenOptions::new()
                .read(true)
                .write(true)
                .open(&lock)
                .and_then(|f| held(&f))
                .unwrap_or(false);
            if !alive {
                let _ = fs::remove_file(&path);
                let _ = fs::remove_file(&lock);
            } else if let Some(c) =
                util::read_text(&path)?.and_then(|t| serde_json::from_str(&t).ok())
            {
                out.push(c);
            }
        }
        out.sort_by(|a, b| (a.since, &a.name).cmp(&(b.since, &b.name)));
        Ok(out)
    }
    /// Requests waiting for an answer, as far as an assistant needs to know.
    pub fn waiting(list: &[RequestInfo]) -> usize {
        list.iter().filter(|r| r.answer == Answer::Pending).count()
    }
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
