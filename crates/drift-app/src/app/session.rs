//! The autosaved session: every open drawing in a file of its own, `sessions/<id>.session` in
//! Drift's data folder, and beside them the window's list of them, `window-<id>.tabs`: which
//! drawings were open together, in what order, and which was in front. (eframe's storage keeps
//! only small settings: it is one file for every window, written without a rename.)
//!
//! A window holds a lock on `window-<id>.lock`, and on each session's `<id>.lock`, for as long
//! as it runs; the system lets go of them when the process ends, however it ends. So a session
//! whose lock can be taken was left behind by a window that has gone: closed, crashed, or
//! stopped by the memory guard or an update. A new window takes over the newest one left
//! behind and goes on with it. Of the drawings that were open beside it, the one that was in
//! front comes back, and so does every one with unsaved changes; the others are in their
//! files (and in the recent files), and their sessions are deleted. A window opened for a file
//! takes over only a session of that same file. Each session keeps which version of its file the
//! drawing comes from: when the file there is another, the session doesn't come back under the
//! file's name with what it held (see [`beside_its_file`](crate::DriftApp::beside_its_file)). Other windows' sessions with unsaved changes
//! (or that can't be read) are offered: to open here, or to delete. Ones without unsaved
//! changes are deleted.
//!
//! A session is written atomically (see [`drift_platform::write_atomic`]), with the previous
//! one kept as `<id>.session.bak` and read if the newer can't be; and only when its drawing
//! changed since the last write, so a big drawing in a tab behind isn't written again for an
//! edit in another. Each write records when it was made, which orders them (file times can be
//! as coarse as a second).
//!
//! A session with no list naming it (one from a Drift before tabs) was a window's only
//! drawing.
//!
//! Native only.

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui;
use serde_json::{Value, json};

/// A session as it was kept.
#[derive(Debug)]
pub(crate) struct Kept {
    /// The drawing, as `.drift` text.
    pub(crate) text: String,
    pub(crate) name: String,
    pub(crate) path: Option<PathBuf>,
    /// It had unsaved changes.
    pub(crate) dirty: bool,
    /// Which version of its file the drawing comes from (see [`file_time`]). None from a Drift
    /// that didn't keep it.
    pub(crate) file_time: Option<u64>,
    /// When it was written, in milliseconds since 1970.
    at: u64,
}

/// What a write of the session holds apart from the drawing: when all of it is as last written,
/// nothing is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    pub(crate) revision: u64,
    pub(crate) name: String,
    pub(crate) path: Option<PathBuf>,
    pub(crate) dirty: bool,
    pub(crate) file_time: Option<u64>,
}

/// What to say of a session that doesn't come back just as it was kept.
pub(crate) struct Note {
    pub(crate) said: String,
    /// Something was left out.
    pub(crate) warn: bool,
}

/// How long a start may wait, in all, to learn whether files have been saved since: one on a
/// network drive that has gone can take the system half a minute to give up on.
pub(crate) const PATIENCE: Duration = Duration::from_secs(3);

/// One drawing's session file, held for as long as the drawing is open.
pub(crate) struct Slot {
    file: PathBuf,
    /// Held (locked) while the drawing is open; the system lets go when the process ends.
    _lock: File,
    written: Option<Stamp>,
    /// When the last write was made (each write is later than the one before).
    at: u64,
}

/// This window's hold on the sessions folder: its list of the drawings open in it.
pub(crate) struct Window {
    dir: PathBuf,
    file: PathBuf,
    /// Held (locked) for the window's life: how other windows know this one runs.
    _lock: File,
    /// The list as last written: the sessions in tab order, and which is in front.
    written: Option<(Vec<PathBuf>, usize)>,
}

/// A session left behind that is offered: its file, and the drawing's name.
pub(crate) type Offered = (PathBuf, String);

/// What [`Window::claim`] found.
pub(crate) struct Claimed {
    pub(crate) window: Window,
    /// The sessions taken over, in the order of their tabs.
    pub(crate) restored: Vec<(Slot, Kept)>,
    /// Which of `restored` was in front.
    pub(crate) front: usize,
    /// The one taken over was the session of the file the window was opened for.
    pub(crate) same_file: bool,
    /// Further sessions left behind with unsaved changes or that can't be read, newest first.
    pub(crate) others: Vec<Offered>,
    /// The sessions folder had nothing in it: the session may still be in eframe's storage
    /// (from a Drift before session files).
    pub(crate) first: bool,
}

fn lock_path(session: &Path) -> PathBuf {
    session.with_extension("lock")
}

/// Take the lock of `file` (a session, or a window's list) if no running window holds it.
fn try_lock(file: &Path) -> Option<File> {
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock_path(file))
        .ok()?;
    lock.try_lock().ok()?;
    Some(lock)
}

/// When the file at `path` was last changed, in milliseconds since 1970: which version of it
/// there is. None if it isn't there, or can't be reached.
pub(crate) fn file_time(path: &Path) -> Option<u64> {
    let changed = std::fs::metadata(path).ok()?.modified().ok()?;
    let since = changed.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(since.as_millis() as u64)
}

/// [`file_time`], waiting no longer than what is left of `patience`. (A file that can't be
/// reached in time counts as one that isn't there.)
fn file_time_soon(path: &Path, patience: &mut Duration) -> Option<u64> {
    if patience.is_zero() {
        return None;
    }
    let from = Instant::now();
    let (send, time) = std::sync::mpsc::channel();
    let path = path.to_owned();
    std::thread::Builder::new()
        .name("drift-file-time".into())
        .spawn(move || send.send(file_time(&path)))
        .ok()?;
    let time = time.recv_timeout(*patience).ok().flatten();
    *patience = patience.saturating_sub(from.elapsed());
    time
}

/// Whether the file, last changed at `now`, is still the version the kept drawing comes from.
/// (To two seconds, which is as finely as some disks and sync programs keep the time. A session
/// from a Drift that didn't keep the version is taken to come from a file no newer than it is.)
fn same_version(kept: &Kept, now: u64) -> bool {
    match kept.file_time {
        Some(was) => was.abs_diff(now) <= 2000,
        None => kept.at >= now,
    }
}

/// Whether a kept session is of the file at `path`, and what to open for it: not one the file
/// has been saved after, whose changes are older than what is in the file.
fn stands_for(kept: &Kept, path: &Path) -> bool {
    kept.path.as_deref().is_some_and(|p| same_file(p, path))
        && file_time(path).is_none_or(|now| same_version(kept, now))
}

/// The sessions in `dir` with unsaved changes to the file at `path` that no running window
/// holds: the newest that stands for it, taken over, and the others, to be offered.
fn left_of(dir: &Path, path: &Path) -> (Option<(Slot, Kept)>, Vec<Offered>) {
    let mut left: Vec<(Slot, Kept)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|f| f.path())
        .filter(|f| f.extension().is_some_and(|e| e == "session"))
        .filter_map(|f| Slot::take_over(&f))
        .filter(|(_, k)| k.dirty && k.path.as_deref().is_some_and(|p| same_file(p, path)))
        .collect();
    left.sort_by_key(|(_, kept)| std::cmp::Reverse(kept.at));
    let newest = left
        .first()
        .is_some_and(|(_, kept)| stands_for(kept, path))
        .then(|| left.remove(0));
    let others = left.into_iter().map(|(s, k)| (s.file, k.name)).collect();
    (newest, others)
}

/// Read a kept session, or the copy before it when it can't be read.
pub(crate) fn read(session: &Path) -> Option<Kept> {
    let parse = |path: &Path| -> Option<Kept> {
        let value: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
        Some(Kept {
            text: value.get("document")?.to_string(),
            name: value.get("name")?.as_str()?.to_owned(),
            path: value
                .get("path")
                .and_then(Value::as_str)
                .filter(|p| !p.is_empty())
                .map(PathBuf::from),
            dirty: value.get("dirty")?.as_bool()?,
            file_time: value.get("file_time").and_then(Value::as_u64),
            at: value.get("at").and_then(Value::as_u64).unwrap_or(0),
        })
    };
    parse(session).or_else(|| {
        let mut bak = session.as_os_str().to_owned();
        bak.push(".bak");
        parse(Path::new(&bak))
    })
}

/// A window's list as it was kept: its sessions' file names in tab order, which was in
/// front, and when it was written.
fn read_tabs(list: &Path) -> Option<(Vec<String>, usize, u64)> {
    let value: Value = serde_json::from_str(&std::fs::read_to_string(list).ok()?).ok()?;
    let names = value
        .get("tabs")?
        .as_array()?
        .iter()
        .filter_map(|n| n.as_str().map(str::to_owned))
        .collect();
    let front = value.get("front").and_then(Value::as_u64).unwrap_or(0) as usize;
    let at = value.get("at").and_then(Value::as_u64).unwrap_or(0);
    Some((names, front, at))
}

/// Delete a session and what goes with it.
fn remove(session: &Path) {
    let mut bak = session.as_os_str().to_owned();
    bak.push(".bak");
    let _ = std::fs::remove_file(session);
    let _ = std::fs::remove_file(&bak);
    let _ = std::fs::remove_file(lock_path(session));
}

/// Delete the sessions left behind in `offered`, but not one a window has taken over since.
pub(crate) fn delete(offered: &[Offered]) {
    for (session, _) in offered {
        if let Some(lock) = try_lock(session) {
            drop(lock);
            remove(session);
        }
    }
}

/// Whether two paths name the same file (letter case aside on Windows).
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    let canonical = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_owned());
    let (a, b) = (canonical(a), canonical(b));
    if cfg!(windows) {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    } else {
        a == b
    }
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension().is_some_and(|e| e == extension)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// The files in `dir` (none if it can't be read).
fn files_in(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|entries| entries.filter_map(Result::ok).map(|e| e.path()).collect())
        .unwrap_or_default()
}

/// How many other Drift windows are running: windows whose lock in `dir` is held, other than
/// the locks in `own`. (A window of a Drift before tabs holds only its session's lock: a held
/// session that no window's list names is one of those.)
pub(crate) fn other_windows(dir: &Path, own: &[PathBuf]) -> usize {
    let files = files_in(dir);
    let listed: std::collections::HashSet<String> = files
        .iter()
        .filter(|p| has_extension(p, "tabs"))
        .filter_map(|p| read_tabs(p))
        .flat_map(|(names, _, _)| names)
        .collect();
    files
        .iter()
        .filter(|p| has_extension(p, "lock") && !own.contains(p))
        .filter(|p| {
            file_name(p).starts_with("window-")
                || !listed.contains(&file_name(&p.with_extension("session")))
        })
        .filter(|p| {
            // Only an existing lock: don't make one.
            std::fs::OpenOptions::new()
                .write(true)
                .open(p)
                .is_ok_and(|f| f.try_lock().is_err())
        })
        .count()
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// A new file's name in `dir`: `<kind>-<time>-<process>-<n>.<extension>`.
fn new_name(dir: &Path, kind: &str, extension: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    dir.join(format!(
        "{kind}-{nanos}-{}-{n}.{extension}",
        std::process::id()
    ))
}

impl Window {
    /// Claim this window's place in `dir`, taking over what a window that has gone left
    /// behind: for `opening` (the file the window was opened for), the session of that file;
    /// otherwise, with `adopt`, the window of the newest session that can be read: its
    /// drawing in front and those with unsaved changes. The rest are offered or, with
    /// nothing unsaved, deleted.
    pub(crate) fn claim(
        dir: &Path,
        adopt: bool,
        opening: Option<&Path>,
    ) -> std::io::Result<Claimed> {
        std::fs::create_dir_all(dir)?;
        let files = files_in(dir);
        // Locks left by sessions and windows that are gone, unless a window holds them.
        for path in files.iter().filter(|p| has_extension(p, "lock")) {
            if !path.with_extension("session").exists()
                && !path.with_extension("tabs").exists()
                && let Some(lock) = try_lock(path)
            {
                drop(lock);
                let _ = std::fs::remove_file(path);
            }
        }
        let sessions: Vec<&PathBuf> = files
            .iter()
            .filter(|p| has_extension(p, "session"))
            .collect();
        let first = sessions.is_empty();
        // The lists of windows that have gone, newest first: what was open together. One
        // with none of its sessions left goes.
        let mut lists: Vec<(PathBuf, Vec<String>, usize, u64)> = Vec::new();
        for list in files.iter().filter(|p| has_extension(p, "tabs")) {
            let Some(lock) = try_lock(list) else {
                continue;
            };
            drop(lock);
            match read_tabs(list) {
                Some((names, front, at)) if names.iter().any(|n| dir.join(n).exists()) => {
                    lists.push((list.clone(), names, front, at));
                }
                _ => remove(list),
            }
        }
        lists.sort_by_key(|(list, _, _, at)| std::cmp::Reverse((*at, list.clone())));
        // (A session two lists name was last open in the newer one.)
        let list_of = |session: &Path| {
            let name = file_name(session);
            lists
                .iter()
                .position(|(_, names, _, _)| names.contains(&name))
        };
        // Those left behind (a running window holds its own), newest first.
        let mut left: Vec<(PathBuf, File, Option<Kept>)> = sessions
            .into_iter()
            .filter_map(|session| {
                let lock = try_lock(session)?;
                let kept = read(session);
                Some((session.clone(), lock, kept))
            })
            .collect();
        left.sort_by_key(|(session, _, kept)| {
            std::cmp::Reverse((kept.as_ref().map_or(0, |k| k.at), session.clone()))
        });
        // Which to take over, in tab order, and which of them was in front.
        let for_file = left.iter().position(|(_, _, kept)| {
            opening
                .zip(kept.as_ref())
                .is_some_and(|(path, kept)| stands_for(kept, path))
        });
        // (One that can't be read isn't taken over: the next autosave would replace it.
        // It's offered, to be deleted.)
        let newest = adopt
            .then(|| left.iter().position(|(_, _, kept)| kept.is_some()))
            .flatten();
        let mut wanted: Vec<usize> = Vec::new();
        let mut front = 0;
        let mut adopted_list = None;
        if let Some(i) = for_file {
            wanted.push(i);
        } else if let Some(i) = newest {
            match list_of(&left[i].0) {
                Some(l) => {
                    let (_, names, list_front, _) = &lists[l];
                    let place = |k: &usize| names.iter().position(|n| *n == file_name(&left[*k].0));
                    // Of the drawings that were open together: the one in front, and any
                    // with unsaved changes. The rest are in their files, to be opened again
                    // from the recent files.
                    wanted = (0..left.len())
                        .filter(|k| list_of(&left[*k].0) == Some(l))
                        .filter(|k| {
                            let kept = left[*k].2.as_ref();
                            kept.is_some_and(|kept| kept.dirty || place(k) == Some(*list_front))
                        })
                        .collect();
                    wanted.sort_by_key(place);
                    front = wanted
                        .iter()
                        .position(|k| place(k) == Some(*list_front))
                        .unwrap_or(0);
                    adopted_list = Some(l);
                }
                None => wanted.push(i),
            }
        }
        let mut taken: Vec<Option<(Slot, Kept)>> = wanted.iter().map(|_| None).collect();
        let mut others = Vec::new();
        for (i, (session, lock, kept)) in left.into_iter().enumerate() {
            match (wanted.iter().position(|w| *w == i), kept) {
                (Some(place), Some(kept)) => {
                    let slot = Slot {
                        file: session,
                        _lock: lock,
                        written: None,
                        at: kept.at,
                    };
                    taken[place] = Some((slot, kept));
                }
                // Unsaved changes, or a file that can't be read: offered. The lock goes, so
                // the window that opens it can take it.
                (_, None) => others.push((session, "a drawing that can't be read".into())),
                (_, Some(kept)) if kept.dirty => others.push((session, kept.name)),
                // Nothing unsaved: the drawing is in its file.
                _ => {
                    drop(lock);
                    remove(&session);
                }
            }
        }
        // The list taken over is this window's now, under a name of its own.
        if let Some(l) = adopted_list {
            remove(&lists[l].0);
        }
        Ok(Claimed {
            window: Window::new(dir)?,
            restored: taken.into_iter().flatten().collect(),
            front,
            same_file: for_file.is_some(),
            others,
            first,
        })
    }

    /// A window's hold on `dir`, with nothing open in it yet.
    fn new(dir: &Path) -> std::io::Result<Self> {
        let file = new_name(dir, "window", "tabs");
        let lock = try_lock(&file)
            .ok_or_else(|| std::io::Error::other("could not lock a new window file"))?;
        Ok(Self {
            dir: dir.to_owned(),
            file,
            _lock: lock,
            written: None,
        })
    }

    /// A session file for a drawing opened in this window.
    pub(crate) fn slot(&self) -> std::io::Result<Slot> {
        let file = new_name(&self.dir, "session", "session");
        let lock = try_lock(&file)
            .ok_or_else(|| std::io::Error::other("could not lock a new session file"))?;
        Ok(Slot {
            file,
            _lock: lock,
            written: None,
            at: 0,
        })
    }

    /// Write the window's list, unless it is as last written: the `sessions` of its open
    /// drawings in tab order, and which of them is in `front`.
    pub(crate) fn write_tabs(
        &mut self,
        sessions: Vec<PathBuf>,
        front: usize,
    ) -> std::io::Result<()> {
        if self.written.as_ref() == Some(&(sessions.clone(), front)) {
            return Ok(());
        }
        let names: Vec<String> = sessions.iter().map(|s| file_name(s)).collect();
        let body = json!({ "tabs": names, "front": front, "at": now_ms() });
        drift_platform::write_atomic(
            &self.file,
            body.to_string().as_bytes(),
            drift_platform::Backup::None,
        )?;
        self.written = Some((sessions, front));
        Ok(())
    }

    fn lock(&self) -> PathBuf {
        lock_path(&self.file)
    }
}

impl Slot {
    /// Take over the session at `file`, left behind and offered: `None` when a window has
    /// taken it since, or it can't be read.
    pub(crate) fn take_over(file: &Path) -> Option<(Slot, Kept)> {
        let lock = try_lock(file)?;
        let kept = read(file)?;
        let slot = Slot {
            file: file.to_owned(),
            _lock: lock,
            written: None,
            at: kept.at,
        };
        Some((slot, kept))
    }

    /// Write the session, unless `stamp` is what was last written. `text` gives the drawing as
    /// `.drift` text. Returns whether it wrote.
    pub(crate) fn write(
        &mut self,
        stamp: Stamp,
        text: impl FnOnce() -> String,
    ) -> std::io::Result<bool> {
        if self.written.as_ref() == Some(&stamp) {
            return Ok(false);
        }
        let document: Value = serde_json::from_str(&text()).map_err(std::io::Error::other)?;
        let path = stamp
            .path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned());
        let at = now_ms().max(self.at + 1);
        let body = json!({
            "name": stamp.name,
            "path": path,
            "dirty": stamp.dirty,
            "file_time": stamp.file_time,
            "at": at,
            "document": document,
        });
        drift_platform::write_atomic(
            &self.file,
            body.to_string().as_bytes(),
            drift_platform::Backup::Keep,
        )?;
        self.written = Some(stamp);
        self.at = at;
        Ok(true)
    }

    /// "Don't save" on closing the window: nothing is kept of this drawing for next time.
    pub(crate) fn discard(&mut self) {
        let mut bak = self.file.as_os_str().to_owned();
        bak.push(".bak");
        let _ = std::fs::remove_file(&self.file);
        let _ = std::fs::remove_file(&bak);
        // (The lock file goes when another window finds nothing to go with it.)
        self.written = None;
    }

    /// The drawing was closed: its session goes, lock and all.
    pub(crate) fn close(self) {
        let file = self.file.clone();
        drop(self);
        remove(&file);
    }
}

/// The window's session files: where they go, and the ones it holds.
#[derive(Default)]
pub(crate) struct SessionFiles {
    /// The sessions folder. `None` keeps the session in eframe's storage, as tests do unless
    /// they give a folder.
    pub(crate) dir: Option<PathBuf>,
    /// The file the window was opened for (double-clicked): it takes over only a session of
    /// that file, and the newest left behind is offered instead.
    pub(crate) opening: Option<PathBuf>,
    /// This window's hold on the folder, once it has claimed it.
    pub(crate) window: Option<Window>,
    /// The session of each open drawing, by the drawing's id. (One is made at the drawing's
    /// first autosave.)
    slots: HashMap<u64, Slot>,
    /// Sessions taken over that couldn't be opened, nor kept as files elsewhere: held so
    /// that nothing is written over them.
    held: Vec<Slot>,
    /// Sessions left behind with unsaved changes (or that can't be read): offered.
    pub(crate) left_behind: Vec<Offered>,
    /// "Delete them" was clicked: asking to be sure.
    pub(crate) confirm_delete: bool,
    /// The session taken over was of the file the window was opened for: that file isn't
    /// opened again over it.
    pub(crate) took_over: Option<PathBuf>,
}

impl SessionFiles {
    /// Whether `path` is the file the window was opened for and its session was taken over
    /// instead (said once).
    pub(crate) fn take_over_opening(&mut self, path: &Path) -> bool {
        self.took_over.take_if(|p| same_file(p, path)).is_some()
    }

    /// Give the drawing with `id` the session `slot`. One it had already goes.
    pub(crate) fn attach(&mut self, id: u64, slot: Slot) {
        if let Some(old) = self.slots.insert(id, slot) {
            old.close();
        }
    }

    /// The drawing `old` gave its place among the tabs to the drawing `new`: its session is
    /// that drawing's now.
    pub(crate) fn hand_on(&mut self, old: u64, new: u64) {
        if let Some(slot) = self.slots.remove(&old) {
            self.attach(new, slot);
        }
    }

    /// The drawing with `id` was closed: its session goes.
    pub(crate) fn forget(&mut self, id: u64) {
        if let Some(slot) = self.slots.remove(&id) {
            slot.close();
        }
    }

    /// Keep a session that couldn't be opened as it is, for as long as the window runs.
    pub(crate) fn hold(&mut self, slot: Slot) {
        self.held.push(slot);
    }

    /// The session of the drawing with `id`: made now if it has none yet.
    fn slot_for(&mut self, id: u64) -> std::io::Result<&mut Slot> {
        use std::collections::hash_map::Entry;
        match self.slots.entry(id) {
            Entry::Occupied(slot) => Ok(slot.into_mut()),
            Entry::Vacant(place) => {
                let window = self
                    .window
                    .as_ref()
                    .ok_or_else(|| std::io::Error::other("no sessions folder"))?;
                Ok(place.insert(window.slot()?))
            }
        }
    }

    /// Let go of every file and lock, as the system does when the window's process ends.
    #[cfg(test)]
    pub(crate) fn release(&mut self) {
        self.window = None;
        self.slots.clear();
        self.held.clear();
    }

    /// The locks this window holds.
    fn locks(&self) -> Vec<PathBuf> {
        self.window
            .iter()
            .map(Window::lock)
            .chain(self.slots.values().map(|s| lock_path(&s.file)))
            .chain(self.held.iter().map(|s| lock_path(&s.file)))
            .collect()
    }
}

impl crate::Drawing {
    /// Its file has just been read or written: which version that is.
    pub(crate) fn note_file_time(&mut self) {
        self.file.file_time = self.file.path.as_deref().and_then(file_time);
    }
}

impl crate::DriftApp {
    /// How many other Drift windows are running (0 without session files).
    pub(crate) fn other_windows(&self) -> usize {
        self.session_files
            .dir
            .as_deref()
            .map_or(0, |dir| other_windows(dir, &self.session_files.locks()))
    }

    /// Autosave every open drawing to its session file (one that hasn't changed since its
    /// last write isn't written again), and the list of them. Closing the window, a drawing
    /// "Don't save" was the answer for keeps nothing. Returns whether the drawing in front is
    /// seen to: `false` leaves it to eframe's storage.
    pub(crate) fn save_sessions(&mut self) -> bool {
        self.keep_sessions(true)
    }

    /// Give every open drawing a session file and write the list of them, without writing
    /// the drawings: at the start, when what was taken over is on disk as it is, and the
    /// window is known to others from its first moment.
    pub(crate) fn list_sessions(&mut self) {
        self.keep_sessions(false);
    }

    fn keep_sessions(&mut self, write: bool) -> bool {
        let Self {
            drawing,
            parked,
            session_files: files,
            front,
            ..
        } = self;
        if files.window.is_none() {
            return false;
        }
        let (quitting, discard_all) = (self.quit_confirmed, self.discard_session);
        let front_id = drawing.id;
        let mut front_seen_to = true;
        // In tab order: the parked before the front, the front, the rest.
        let split = (*front).min(parked.len());
        let (before, after) = parked.split_at_mut(split);
        let mut listed: Vec<PathBuf> = Vec::new();
        let mut front_at = 0;
        for drawing in before
            .iter_mut()
            .chain(std::iter::once(&mut *drawing))
            .chain(after.iter_mut())
        {
            let id = drawing.id;
            if discard_all || (quitting && drawing.discard_at.is_some()) {
                if let Some(slot) = files.slots.get_mut(&id) {
                    slot.discard();
                }
                continue;
            }
            let slot = match files.slot_for(id) {
                Ok(slot) => slot,
                Err(e) => {
                    log::error!("no session file for {} ({e})", drawing.file.name);
                    front_seen_to &= id != front_id;
                    continue;
                }
            };
            if id == front_id {
                front_at = listed.len();
            }
            listed.push(slot.file.clone());
            if !write {
                continue;
            }
            // (With the last edit's fills followed: what is kept is a whole drawing.)
            drawing.editor.settle_areas();
            // A value that isn't a number would make the session unreadable: keep the last one.
            if let Some(bad) = drawing.editor.doc.first_non_finite() {
                log::warn!("autosave skipped: {bad} has a position that isn't a number");
                continue;
            }
            let stamp = Stamp {
                revision: drawing.editor.doc.revision(),
                name: drawing.file.name.clone(),
                path: drawing.file.path.clone(),
                dirty: drawing.is_dirty(),
                file_time: drawing.file.file_time,
            };
            let (editor, meta) = (&mut drawing.editor, &drawing.file.meta);
            if let Err(e) = slot.write(stamp, || crate::session_text(editor, meta)) {
                log::error!("autosave to the session file failed: {e}");
                front_seen_to &= id != front_id;
            }
        }
        if let Some(window) = &mut files.window
            && let Err(e) = window.write_tabs(listed, front_at)
        {
            log::error!("the list of open drawings wasn't written: {e}");
        }
        front_seen_to
    }

    /// Open the drawings left behind that are offered, each in a tab of its own, and go on
    /// with their sessions. One a window has taken over since, or that can't be read, is
    /// left out.
    fn open_left_behind(&mut self) {
        let offered = std::mem::take(&mut self.session_files.left_behind);
        let mut opened = 0;
        let mut patience = PATIENCE;
        for (file, _) in &offered {
            let left = Slot::take_over(file);
            opened += usize::from(left.is_some_and(|(slot, kept)| {
                let (kept, _) = self.beside_its_file(kept, &mut patience);
                self.open_left(slot, kept)
            }));
        }
        if opened > 0 && self.unrestored.is_none() {
            self.status_next = Some(if opened == 1 {
                format!("Opened {} as it was left", self.drawing.file.name)
            } else {
                format!("Opened {opened} drawings as they were left")
            });
        }
    }

    /// A kept session as it is to be opened, and what to say of it if that isn't just as it was
    /// kept. One whose file is open here, or has been saved since, mustn't be saved over that
    /// file: it holds an older drawing. With unsaved changes it becomes a drawing of its own,
    /// "(recovered)", and saving it asks where. With none, the file as it is now takes its
    /// place; if that can't be read, it too becomes a drawing of its own, not saved anywhere.
    ///
    /// A file that isn't there, or isn't reached within `patience`, leaves the session as it
    /// was kept, the version it comes from with it, and says so: at the next start it is
    /// compared again.
    pub(crate) fn beside_its_file(
        &self,
        mut kept: Kept,
        patience: &mut Duration,
    ) -> (Kept, Option<Note>) {
        let Some(path) = kept.path.clone() else {
            return (kept, None);
        };
        let now = file_time_soon(&path, patience);
        // (Whether two paths name one file asks the disk: not once a file wasn't reached in
        // time, for this one or one before it.)
        let open = (0..self.drawing_count())
            .filter_map(|i| self.tab(i)?.file.path.as_deref())
            .any(|p| *p == path || (now.is_some() && same_file(p, &path)));
        let file = file_name(&path);
        let same = now.is_none_or(|now| same_version(&kept, now));
        if !open && same {
            // (Kept by an older Drift, with its file away: no file that turns up is taken for
            // the one it comes from.)
            kept.file_time = now.or(kept.file_time).or(Some(kept.at));
            let away = now.is_none().then(|| Note {
                said: format!("{file} can't be reached, and may have been saved since"),
                warn: false,
            });
            return (kept, away);
        }
        if !open
            && !kept.dirty
            && let Ok(contents) = std::fs::read(&path)
            && let text = String::from_utf8_lossy(&contents)
            && let Ok((.., left_out)) = crate::app::document::read_drawing(&text)
        {
            kept.text = text.into_owned();
            kept.file_time = now;
            let mut said = format!("{file} has been saved since, and is as it is now");
            if !left_out.is_empty() {
                said += &format!(
                    ", leaving out what no longer applies: {}. Save to keep it that way",
                    left_out.join(", ")
                );
            }
            let warn = !left_out.is_empty();
            return (kept, Some(Note { said, warn }));
        }
        kept.path = None;
        kept.file_time = None;
        kept.dirty = true;
        let stem = kept.name.strip_suffix(".drift").unwrap_or(&kept.name);
        kept.name = format!("{stem} (recovered).drift");
        let said = if open {
            format!("{file} is open already")
        } else {
            format!("{file} has been saved since")
        };
        (kept, Some(Note { said, warn: false }))
    }

    /// Open a session left behind, taken over, in a tab, and go on with it. Whether it opened.
    fn open_left(&mut self, slot: Slot, kept: Kept) -> bool {
        let file_time = kept.file_time;
        let path = kept.path.map(|p| p.to_string_lossy().into_owned());
        let dir = drift_platform::crash::data_dir();
        match self.restore_text(&kept.text, Some(kept.name), path, kept.dirty, dir, true) {
            Ok(()) => {
                self.drawing.file.file_time = file_time;
                self.session_files.attach(self.drawing.id, slot);
                return true;
            }
            Err(true) => self.session_files.hold(slot),
            Err(false) => slot.close(),
        }
        false
    }

    /// Open the drawing of the file at `path` as a window that has gone left it, with its
    /// unsaved changes. False if none was left so: the file is to be opened. (Changes left
    /// before the file was last saved are offered beside it.)
    pub(crate) fn open_left_of(&mut self, path: &Path) -> bool {
        let Some(dir) = self.session_files.dir.as_deref() else {
            return false;
        };
        let (newest, others) = left_of(dir, path);
        for o in others {
            if !self.session_files.left_behind.contains(&o) {
                self.session_files.left_behind.push(o);
                // ("Delete them" was clicked for those there were: this one hasn't been seen.)
                self.session_files.confirm_delete = false;
            }
        }
        let Some((slot, kept)) = newest else {
            return false;
        };
        // (Opened or not, it is this window's now, and isn't offered.)
        self.session_files
            .left_behind
            .retain(|(f, _)| *f != slot.file);
        let opened = self.open_left(slot, kept);
        if opened {
            self.status_next = Some(format!(
                "Opened {} with the unsaved changes it was left with",
                self.drawing.file.name
            ));
        }
        opened
    }

    /// The window offering the sessions left behind with unsaved changes: to open each in a
    /// tab of its own, or to delete.
    pub(crate) fn left_behind_window(&mut self, ctx: &egui::Context) {
        let n = self.session_files.left_behind.len();
        if n == 0 {
            return;
        }
        enum Choice {
            Later,
            Open,
            Delete,
            Deleted,
            Keep,
        }
        let mut choice = None;
        let confirm = self.session_files.confirm_delete;
        crate::theme::dialog(ctx, "left behind").show(ctx, |ui| {
            ui.set_width(380.0);
            crate::theme::dialog_title(ui, "Drawings left open", false);
            let names: Vec<&str> = self
                .session_files
                .left_behind
                .iter()
                .map(|(_, name)| name.as_str())
                .collect();
            let text = if confirm {
                format!(
                    "Delete {n} unsaved drawing{}? This can't be undone.",
                    if n == 1 { "" } else { "s" }
                )
            } else {
                format!(
                    "{} with unsaved changes {} left open in Drift windows that have closed: {}. \
                     Open {} here?",
                    if n == 1 { "A drawing" } else { "Drawings" },
                    if n == 1 { "was" } else { "were" },
                    names.join(", "),
                    if n == 1 { "it" } else { "them" },
                )
            };
            ui.add(egui::Label::new(text).wrap());
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let dark = ui.visuals().dark_mode;
                if confirm {
                    if ui.button("Cancel").clicked() {
                        choice = Some(Choice::Keep);
                    }
                    if ui
                        .add(crate::theme::primary_button("Delete", dark))
                        .clicked()
                    {
                        choice = Some(Choice::Deleted);
                    }
                    return;
                }
                if ui.button("Delete them").clicked() {
                    choice = Some(Choice::Delete);
                }
                if ui.button("Later").clicked() {
                    choice = Some(Choice::Later);
                }
                if ui
                    .add(crate::theme::primary_button("Open them", dark))
                    .clicked()
                {
                    choice = Some(Choice::Open);
                }
            });
        });
        match choice {
            // Each in a tab here; "Later" offers them again next time.
            Some(Choice::Open) => self.open_left_behind(),
            Some(Choice::Later) => self.session_files.left_behind.clear(),
            Some(Choice::Delete) => self.session_files.confirm_delete = true,
            Some(Choice::Keep) => self.session_files.confirm_delete = false,
            Some(Choice::Deleted) => {
                let files = &mut self.session_files;
                delete(&files.left_behind);
                log::info!("deleted {n} session(s) left behind");
                files.left_behind.clear();
                files.confirm_delete = false;
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("drift-sessions-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn stamp(revision: u64, name: &str, dirty: bool) -> Stamp {
        Stamp {
            revision,
            name: name.into(),
            path: None,
            dirty,
            file_time: None,
        }
    }

    fn drawing(n: u32) -> String {
        format!("{{\"format\":\"drift\",\"n\":{n}}}")
    }

    fn files(dir: &Path, extension: &str) -> usize {
        files_in(dir)
            .iter()
            .filter(|p| has_extension(p, extension))
            .count()
    }

    /// A window with one drawing open, as a running Drift has: its hold on `dir`, and the
    /// drawing's session (not written yet), on the window's list.
    fn window(dir: &Path) -> (Window, Slot) {
        let mut window = Window::claim(dir, false, None).unwrap().window;
        let slot = window.slot().unwrap();
        window.write_tabs(vec![slot.file.clone()], 0).unwrap();
        (window, slot)
    }

    fn names(claimed: &Claimed) -> Vec<&str> {
        claimed
            .restored
            .iter()
            .map(|(_, kept)| kept.name.as_str())
            .collect()
    }

    /// Two windows autosave to their own sessions; once both have gone, the next window takes
    /// over the newer and offers the other (#217). Newer by what the sessions record, not by
    /// file times (a second apart at best on some systems): here the times say the opposite.
    #[test]
    fn two_windows_keep_two_sessions() {
        let dir = folder("two");
        let first = Window::claim(&dir, true, None).unwrap();
        assert!(first.first && first.restored.is_empty());
        drop(first);
        let (wa, mut a) = window(&dir);
        let (wb, mut b) = window(&dir);
        let c = Window::claim(&dir, true, None).unwrap();
        assert!(
            c.restored.is_empty() && c.others.is_empty(),
            "the sessions are held by running windows"
        );
        drop(c);
        a.write(stamp(1, "A.drift", true), || drawing(1)).unwrap();
        // B's session written later, but its file time the earlier.
        b.at = a.at;
        b.write(stamp(1, "B.drift", true), || drawing(2)).unwrap();
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        File::options()
            .write(true)
            .open(&b.file)
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert_ne!(a.file, b.file);
        // Both windows go (a crash lets go of their locks just the same).
        drop((wa, a, wb, b));
        let c = Window::claim(&dir, true, None).unwrap();
        assert_eq!(names(&c), ["B.drift"], "the newer is taken over");
        assert!(c.restored[0].1.text.contains("\"n\":2"));
        assert!(!c.same_file);
        assert_eq!(c.others.len(), 1, "the other is offered");
        assert_eq!(c.others[0].1, "A.drift");
        // The next window takes it over.
        let d = Window::claim(&dir, true, None).unwrap();
        assert_eq!(names(&d), ["A.drift"]);
        assert!(d.others.is_empty());
        drop((c, d));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Of the drawings that were open in one window, the one in front comes back, saved or
    /// not, and so do those with unsaved changes, in the order of their tabs. A saved one
    /// behind is in its file: its session is deleted. Another window's are offered (unsaved)
    /// or deleted (saved).
    #[test]
    fn a_windows_drawings_come_back_together() {
        let dir = folder("together");
        // An older window's drawings: one unsaved, one saved.
        let (other, mut e) = window(&dir);
        e.write(stamp(1, "E.drift", true), || drawing(5)).unwrap();
        let mut f = other.slot().unwrap();
        f.write(stamp(1, "F.drift", false), || drawing(6)).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        let mut window = Window::claim(&dir, false, None).unwrap().window;
        let mut slots: Vec<Slot> = (0..4).map(|_| window.slot().unwrap()).collect();
        for (n, (slot, (name, dirty))) in slots
            .iter_mut()
            .zip([
                ("A.drift", true),
                ("B.drift", false),
                ("C.drift", false),
                ("D.drift", true),
            ])
            .enumerate()
        {
            slot.write(stamp(1, name, dirty), || drawing(n as u32))
                .unwrap();
        }
        // The tabs in another order than the sessions were made: D, C, B, A, with B (saved)
        // in front.
        let order: Vec<PathBuf> = slots.iter().rev().map(|s| s.file.clone()).collect();
        window.write_tabs(order, 2).unwrap();
        drop((window, slots, other, e, f));
        let next = Window::claim(&dir, true, None).unwrap();
        assert_eq!(names(&next), ["D.drift", "B.drift", "A.drift"]);
        assert_eq!(next.front, 1, "B, as it was");
        assert_eq!(next.others.len(), 1);
        assert_eq!(next.others[0].1, "E.drift");
        assert_eq!(files(&dir, "session"), 4, "C and F, saved, are deleted");
        assert_eq!(files(&dir, "tabs"), 1, "the list taken over is gone");
        drop(next);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Sessions from a Drift before tabs have no list: each was a window's only drawing.
    #[test]
    fn sessions_without_a_list_are_each_a_window() {
        let dir = folder("no-list");
        let window = Window::claim(&dir, false, None).unwrap().window;
        let (mut a, mut b) = (window.slot().unwrap(), window.slot().unwrap());
        a.write(stamp(1, "A.drift", true), || drawing(1)).unwrap();
        b.at = a.at;
        b.write(stamp(1, "B.drift", true), || drawing(2)).unwrap();
        drop((window, a, b));
        let next = Window::claim(&dir, true, None).unwrap();
        assert_eq!(names(&next), ["B.drift"]);
        assert_eq!(next.others.len(), 1);
        drop(next);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file's version is asked for only while there is patience left, which the asking uses up;
    /// without it the file counts as away, not as another version.
    #[test]
    fn a_files_version_is_waited_for_only_so_long() {
        let dir = folder("patience");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Plan.drift");
        std::fs::write(&file, "").unwrap();
        let mut patience = Duration::from_secs(60);
        assert_eq!(file_time_soon(&file, &mut patience), file_time(&file));
        assert!(patience < Duration::from_secs(60) && !patience.is_zero());
        assert_eq!(file_time_soon(&dir.join("gone"), &mut patience), None);
        let mut none = Duration::ZERO;
        assert_eq!(file_time_soon(&file, &mut none), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A window opened for a file doesn't take over the newest session left behind, only one
    /// of that same file (named another way, too), and not the drawings that were beside it.
    #[test]
    fn a_window_for_a_file_takes_over_only_that_files_session() {
        let dir = folder("fresh");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Plan B.drift");
        std::fs::write(&file, "on disk").unwrap();
        let mut window = Window::claim(&dir, false, None).unwrap().window;
        let (mut a, mut b) = (window.slot().unwrap(), window.slot().unwrap());
        window
            .write_tabs(vec![a.file.clone(), b.file.clone()], 0)
            .unwrap();
        let on_b = Stamp {
            path: Some(file.clone()),
            ..stamp(1, "Plan B.drift", true)
        };
        b.write(on_b, || drawing(2)).unwrap();
        a.at = b.at;
        a.write(stamp(1, "A.drift", true), || drawing(1)).unwrap();
        drop((window, a, b));
        // Another file: nothing taken over, both offered.
        let other = dir.join("Other.drift");
        let c = Window::claim(&dir, false, Some(&other)).unwrap();
        assert!(c.restored.is_empty());
        assert_eq!(c.others.len(), 2);
        drop(c);
        // Plan B (spelt differently): its session, with the unsaved changes, though A's is
        // newer.
        let spelt = if cfg!(windows) {
            dir.join(".").join("PLAN B.drift")
        } else {
            dir.join(".").join("Plan B.drift")
        };
        let d = Window::claim(&dir, false, Some(&spelt)).unwrap();
        assert!(d.same_file);
        assert_eq!(names(&d), ["Plan B.drift"]);
        assert_eq!(d.others.len(), 1);
        assert_eq!(d.others[0].1, "A.drift");
        drop(d);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A session left without unsaved changes by a window other than the one taken over
    /// isn't offered: it's deleted.
    #[test]
    fn a_clean_session_left_behind_is_not_offered() {
        let dir = folder("clean");
        let (wa, mut a) = window(&dir);
        let (wb, mut b) = window(&dir);
        a.write(stamp(1, "A.drift", false), || drawing(1)).unwrap();
        b.at = a.at;
        b.write(stamp(1, "B.drift", false), || drawing(2)).unwrap();
        drop((wa, a, wb, b));
        let c = Window::claim(&dir, true, None).unwrap();
        assert_eq!(names(&c), ["B.drift"]);
        assert!(c.others.is_empty());
        assert_eq!(files(&dir, "session"), 1);
        drop(c);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A session that can't be read (not even its copy) isn't taken over, where the next
    /// autosave would replace it: it's offered, and can be deleted.
    #[test]
    fn an_unreadable_session_is_offered_not_taken_over() {
        let dir = folder("unreadable");
        let (wa, mut a) = window(&dir);
        a.write(stamp(1, "A.drift", true), || drawing(1)).unwrap();
        let file = a.file.clone();
        drop((wa, a));
        std::fs::write(&file, "{ cut").unwrap();
        let _ = std::fs::remove_file(PathBuf::from(format!("{}.bak", file.display())));
        let b = Window::claim(&dir, true, None).unwrap();
        assert!(b.restored.is_empty());
        assert_eq!(b.others.len(), 1);
        assert_eq!(b.others[0].1, "a drawing that can't be read");
        assert!(Slot::take_over(&file).is_none(), "nor when it is opened");
        delete(&b.others);
        assert!(!file.exists());
        drop(b);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Delete them leaves alone a session a window has taken over since.
    #[test]
    fn delete_them_spares_a_session_taken_over() {
        let dir = folder("delete");
        let (wa, mut a) = window(&dir);
        let (wb, mut b) = window(&dir);
        a.write(stamp(1, "A.drift", true), || drawing(1)).unwrap();
        b.write(stamp(1, "B.drift", true), || drawing(2)).unwrap();
        let (fa, fb) = (a.file.clone(), b.file.clone());
        drop((wa, a, wb, b));
        let offered = vec![(fa.clone(), "A".into()), (fb.clone(), "B".into())];
        // A window takes B over meanwhile.
        let (held, kept) = Slot::take_over(&fb).unwrap();
        assert_eq!(kept.name, "B.drift");
        delete(&offered);
        assert!(!fa.exists() && !lock_path(&fa).exists());
        assert!(fb.exists());
        drop(held);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Locks left by sessions and windows that are gone are swept up; a running window's
    /// stay.
    #[test]
    fn stray_locks_are_swept_up() {
        let dir = folder("locks");
        std::fs::create_dir_all(&dir).unwrap();
        let strays = [dir.join("session-1-1.lock"), dir.join("window-1-1.lock")];
        for stray in &strays {
            std::fs::write(stray, "").unwrap();
        }
        let (wa, mut a) = window(&dir);
        assert!(strays.iter().all(|s| !s.exists()), "swept up");
        // A running window that discarded a session keeps its lock, and its own.
        a.discard();
        let b = Window::claim(&dir, true, None).unwrap();
        assert!(lock_path(&a.file).exists());
        assert!(wa.lock().exists());
        drop((wa, a, b));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The updater's check: other windows count once each, however many drawings they have
    /// open; this window doesn't, nor those that have gone. A window of a Drift before tabs
    /// (a held session on no list) counts too.
    #[test]
    fn other_windows_are_counted_by_their_locks() {
        let dir = folder("others");
        let (wa, a) = window(&dir);
        let own = vec![wa.lock(), lock_path(&a.file)];
        assert_eq!(other_windows(&dir, &own), 0);
        let (mut wb, b) = window(&dir);
        let b2 = wb.slot().unwrap();
        wb.write_tabs(vec![b.file.clone(), b2.file.clone()], 0)
            .unwrap();
        let (wc, c) = window(&dir);
        assert_eq!(other_windows(&dir, &own), 2);
        drop((wc, c));
        assert_eq!(other_windows(&dir, &own), 1);
        assert_eq!(other_windows(&dir, &[]), 2);
        // An older Drift's window: a session held, with no list.
        let old = wa.slot().unwrap();
        assert_eq!(other_windows(&dir, &own), 2);
        drop((wa, a, wb, b, b2, old));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Nothing changed since the last write: nothing is written.
    #[test]
    fn an_unchanged_session_isnt_written_again() {
        let dir = folder("unchanged");
        let (wa, mut a) = window(&dir);
        assert!(a.write(stamp(1, "A.drift", true), || drawing(1)).unwrap());
        assert!(
            !a.write(stamp(1, "A.drift", true), || panic!(
                "an unchanged session is drawn again"
            ))
            .unwrap()
        );
        assert!(a.write(stamp(2, "A.drift", true), || drawing(2)).unwrap());
        assert!(a.write(stamp(2, "A.drift", false), || drawing(2)).unwrap());
        drop((wa, a));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A session file cut short is read from the copy before it.
    #[test]
    fn a_cut_short_session_falls_back_to_the_one_before() {
        let dir = folder("cut");
        let (wa, mut a) = window(&dir);
        a.write(stamp(1, "A.drift", true), || drawing(1)).unwrap();
        a.write(stamp(2, "A.drift", true), || drawing(2)).unwrap();
        let file = a.file.clone();
        drop((wa, a));
        let text = std::fs::read(&file).unwrap();
        std::fs::write(&file, &text[..text.len() / 2]).unwrap();
        let b = Window::claim(&dir, true, None).unwrap();
        assert_eq!(b.restored.len(), 1, "the copy before");
        let text = &b.restored[0].1.text;
        assert!(text.contains("\"n\":1"), "{text}");
        drop(b);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// "Don't save" on closing leaves nothing to restore; nor does a drawing that was closed.
    #[test]
    fn a_discarded_session_is_gone() {
        let dir = folder("discard");
        let (mut wa, mut a) = window(&dir);
        let mut closed = wa.slot().unwrap();
        a.write(stamp(1, "A.drift", true), || drawing(1)).unwrap();
        closed
            .write(stamp(1, "Closed.drift", true), || drawing(2))
            .unwrap();
        let file = closed.file.clone();
        closed.close();
        assert!(!file.exists() && !lock_path(&file).exists());
        a.discard();
        wa.write_tabs(Vec::new(), 0).unwrap();
        drop((wa, a));
        let b = Window::claim(&dir, true, None).unwrap();
        assert!(b.restored.is_empty());
        assert!(b.others.is_empty());
        assert_eq!(files(&dir, "tabs"), 0, "a list of nothing goes too");
        drop(b);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
