//! Which version of a file a drawing comes from, to tell when something else has changed the
//! file since: another computer through a synced folder, another program, another Drift.

use std::hash::{DefaultHasher, Hasher};
use std::path::Path;

/// When the file at `path` was last changed, in milliseconds since 1970. None if it isn't
/// there, or can't be reached.
pub fn file_time(path: &Path) -> Option<u64> {
    let changed = std::fs::metadata(path).ok()?.modified().ok()?;
    let since = changed.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(since.as_millis() as u64)
}

/// Whether two times are of one version: to two seconds, which is as finely as some disks and
/// sync programs keep them.
pub fn same_time(a: u64, b: u64) -> bool {
    a.abs_diff(b) <= 2000
}

/// A version of a file, as it was last read or written here. None where it isn't known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Version {
    /// When it was changed ([`file_time`]).
    pub time: Option<u64>,
    /// A sum of what is in it: good for as long as the process runs, never to be kept.
    pub sum: Option<u64>,
}

impl Version {
    /// The version of a file last changed at `time`, with `contents`. (To read a file, ask for
    /// its time first: if it changes meanwhile, it is then taken for changed.)
    pub fn new(time: Option<u64>, contents: &[u8]) -> Self {
        Self {
            time,
            sum: Some(sum(contents)),
        }
    }

    /// Whether the file at `path` is another version than this. Not if it has gone, or this
    /// one's time isn't known; nor if only its time is another, which copying, backing up or
    /// syncing a file can do.
    pub fn changed(&self, path: &Path) -> bool {
        let (Some(was), Some(now)) = (self.time, file_time(path)) else {
            return false;
        };
        match self.sum {
            // (Its contents tell, however close the times: they are read only if those differ.)
            Some(_) => was != now && std::fs::read(path).ok().map(|c| sum(&c)) != self.sum,
            None => !same_time(was, now),
        }
    }
}

fn sum(contents: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    h.write(contents);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn a_file_is_changed_when_its_time_and_contents_are() {
        let dir = std::env::temp_dir().join(format!("drift-version-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Plan.drift");
        let write = |contents: &str, later: u64| {
            std::fs::write(&path, contents).unwrap();
            let f = std::fs::File::options().write(true).open(&path).unwrap();
            f.set_modified(SystemTime::now() + Duration::from_secs(later))
                .unwrap();
        };
        write("one", 0);
        let read = Version::new(file_time(&path), b"one");
        assert!(!read.changed(&path));
        write("one", 60);
        assert!(!read.changed(&path), "only its time");
        write("two", 60);
        assert!(read.changed(&path));
        write("two", 1);
        assert!(read.changed(&path), "soon after");
        // Kept without its contents, its time says it alone; nothing known says nothing.
        let time_only = Version { sum: None, ..read };
        write("one", 60);
        assert!(time_only.changed(&path));
        assert!(!Version::default().changed(&path));
        std::fs::remove_file(&path).unwrap();
        assert!(!read.changed(&path), "gone: there is nothing to go over");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
