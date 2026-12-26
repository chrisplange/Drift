//! A file's place said from a folder, so that two files moved or copied together still find
//! each other (a drawing and a file it links). Written with `/` between folders whatever the
//! system, so a drawing saved on one opens on another.

use std::path::{Component, Path, PathBuf};

/// `file` as it is reached from `folder`: `details/door.drift`, `../site/plan.drift`. None
/// where there is no such way (they are on different disks, or either isn't a full path).
pub fn relative_to(file: &Path, folder: &Path) -> Option<String> {
    if !file.is_absolute() || !folder.is_absolute() {
        return None;
    }
    let (to, from): (Vec<Component>, Vec<Component>) =
        (file.components().collect(), folder.components().collect());
    let same = to.iter().zip(&from).take_while(|(a, b)| a == b).count();
    // (At least the root, and on Windows the disk, are the same.)
    let roots = from
        .iter()
        .take_while(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
        .count();
    if same < roots.max(1) {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    for c in &from[same..] {
        match c {
            Component::Normal(_) => parts.push("..".into()),
            Component::CurDir => {}
            _ => return None,
        }
    }
    for c in &to[same..] {
        match c {
            Component::Normal(name) => parts.push(name.to_str()?.to_owned()),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The file `relative` says, from `folder`: what [`relative_to`] wrote. None for one that is
/// empty or a full path of its own.
pub fn from_folder(folder: &Path, relative: &str) -> Option<PathBuf> {
    let relative = relative.trim();
    if relative.is_empty() || relative.starts_with('/') || Path::new(relative).is_absolute() {
        return None;
    }
    let mut path = folder.to_owned();
    for part in relative.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                if !path.pop() {
                    return None;
                }
            }
            name => path.push(name),
        }
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(windows))]
    #[test]
    fn a_file_is_said_from_a_folder_and_found_from_it() {
        let folder = Path::new("/work/house/plans");
        for (file, said) in [
            ("/work/house/plans/site.drift", "site.drift"),
            ("/work/house/plans/details/door.drift", "details/door.drift"),
            ("/work/house/blocks/chair.drift", "../blocks/chair.drift"),
            ("/library/chair.drift", "../../../library/chair.drift"),
        ] {
            let rel = relative_to(Path::new(file), folder).unwrap();
            assert_eq!(rel, said);
            assert_eq!(from_folder(folder, &rel).unwrap(), Path::new(file));
        }
        // Moved together, they find each other again.
        let moved = Path::new("/archive/2026/house/plans");
        assert_eq!(
            from_folder(moved, "../blocks/chair.drift").unwrap(),
            Path::new("/archive/2026/house/blocks/chair.drift")
        );
        // Written on Windows, read here.
        assert_eq!(
            from_folder(folder, "details\\door.drift").unwrap(),
            Path::new("/work/house/plans/details/door.drift")
        );
        assert_eq!(relative_to(Path::new("site.drift"), folder), None);
        assert_eq!(relative_to(folder, folder), None);
        assert_eq!(from_folder(folder, ""), None);
        assert_eq!(from_folder(folder, "/etc/passwd"), None);
        assert_eq!(from_folder(Path::new("/"), "../x"), None);
    }

    #[cfg(windows)]
    #[test]
    fn another_disk_has_no_way_from_here() {
        let folder = Path::new(r"C:\work\plans");
        assert_eq!(
            relative_to(Path::new(r"C:\work\blocks\chair.drift"), folder).unwrap(),
            "../blocks/chair.drift"
        );
        assert_eq!(relative_to(Path::new(r"D:\chair.drift"), folder), None);
        assert_eq!(
            from_folder(folder, "../blocks/chair.drift").unwrap(),
            Path::new(r"C:\work\blocks\chair.drift")
        );
    }
}
