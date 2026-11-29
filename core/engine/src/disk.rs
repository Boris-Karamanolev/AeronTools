//! Reading and writing the engine's JSON settings files so that a crash or a bad file never costs
//! the user their settings.
//!
//! A file is written to a temporary one beside it and renamed over the old one, so a reader sees
//! the old contents or the new, never part of either. A file that can't be parsed is moved aside
//! before defaults are used, because the next save would otherwise replace it.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use serde::de::DeserializeOwned;
use serde::Serialize;
use tracing::warn;

/// Replaces `path` with `contents` in one step, creating its directory if needed. On failure the
/// file is left as it was and nothing is left beside it.
pub(crate) fn write_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    // Written through a link, the file it points to is replaced, not the link.
    let target = if path.is_symlink() { fs::canonicalize(path)? } else { path.to_path_buf() };
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let temp = temp_beside(&target);
    let written = write_synced(&temp, contents).and_then(|()| fs::rename(&temp, &target));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written
}

/// A name in `path`'s directory, so the rename stays on one volume, that no other write is using:
/// the engine's processes share these files.
fn temp_beside(path: &Path) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.{}.tmp", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    path.with_file_name(name)
}

fn write_synced(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(contents)?;
    // On disk before the rename, or a power cut could leave the new name on an empty file.
    file.sync_all()
}

/// Writes `value` to `path` as pretty JSON, in one step. A failure is logged; `what` names the
/// file's contents there.
pub(crate) fn write_json<T: Serialize>(path: &Path, value: &T, what: &str) {
    match serde_json::to_string_pretty(value) {
        Ok(json) => {
            if let Err(err) = write_atomic(path, json.as_bytes()) {
                warn!("Failed saving {what} to {}: {err}", path.display());
            }
        }
        Err(err) => warn!("Failed serializing {what}: {err}"),
    }
}

/// Where a file that couldn't be parsed is moved to: `preferences.json.corrupt`.
pub(crate) fn corrupt_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".corrupt");
    path.with_file_name(name)
}

/// The value saved in `path`. `None` when there's no file, or when it can't be read or parsed,
/// which is logged; `what` names the file's contents there. A file that can't be parsed is moved
/// to `corrupt_path` first, so the save that follows doesn't destroy it.
pub(crate) fn read_json<T: DeserializeOwned>(path: &Path, what: &str) -> Option<T> {
    let problem = match fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str(&text) {
            Ok(value) => return Some(value),
            Err(err) => err.to_string(),
        },
        Err(err) if err.kind() == io::ErrorKind::NotFound => return None,
        // Not text at all.
        Err(err) if err.kind() == io::ErrorKind::InvalidData => err.to_string(),
        Err(err) => {
            warn!("Failed reading {what} from {}; using defaults: {err}", path.display());
            return None;
        }
    };
    let aside = corrupt_path(path);
    match fs::rename(path, &aside) {
        Ok(()) => warn!(
            "The {what} in {} can't be read ({problem}); moved to {} and using defaults",
            path.display(),
            aside.display()
        ),
        Err(err) => warn!(
            "The {what} in {} can't be read ({problem}) and couldn't be moved aside ({err}); using defaults",
            path.display()
        ),
    }
    None
}

/// Temporary directories for tests that write files.
#[cfg(test)]
pub(crate) mod testing {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A directory of its own under the system's temporary one, removed when dropped.
    pub(crate) struct TempDir(PathBuf);

    impl TempDir {
        pub(crate) fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let name = format!(
                "aeron-engine-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let dir = std::env::temp_dir().join(name);
            std::fs::create_dir_all(&dir).expect("temporary directory");
            Self(dir)
        }

        pub(crate) fn path(&self) -> &Path {
            &self.0
        }

        pub(crate) fn file(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }

        /// The names of the files in the directory, sorted.
        pub(crate) fn file_names(&self) -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(&self.0)
                .expect("temporary directory")
                .map(|entry| entry.expect("directory entry").file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::TempDir;
    use super::*;

    #[test]
    fn a_write_replaces_the_file_and_leaves_nothing_beside_it() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");

        write_atomic(&path, b"first").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"first");
        write_atomic(&path, b"second, and longer").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second, and longer");
        write_atomic(&path, b"3").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"3");
        assert_eq!(dir.file_names(), ["settings.json"]);
    }

    #[test]
    fn a_write_creates_the_directory() {
        let dir = TempDir::new();
        let path = dir.path().join("AeronTools").join("settings.json");
        write_atomic(&path, b"{}").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"{}");
    }

    #[test]
    fn a_failed_write_keeps_the_old_file_and_leaves_no_partial_one() {
        let dir = TempDir::new();
        // A directory is in the way of the file, so the rename over it fails.
        let path = dir.file("settings.json");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("kept"), b"old").unwrap();

        assert!(write_atomic(&path, b"new").is_err());
        assert_eq!(dir.file_names(), ["settings.json"]);
        assert_eq!(fs::read(path.join("kept")).unwrap(), b"old");
    }

    // Unix only: it hasn't been run on Windows, where a rename over a file being read has its
    // own rules.
    #[cfg(unix)]
    #[test]
    fn a_reader_never_sees_part_of_a_write() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");
        // Two documents of different lengths, each far larger than one write to the disk.
        let documents: Vec<String> = [100_000usize, 250_000]
            .iter()
            .map(|count| serde_json::to_string(&vec![7u32; *count]).unwrap())
            .collect();
        write_atomic(&path, documents[0].as_bytes()).unwrap();

        let done = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|scope| {
            let reader = scope.spawn(|| {
                let mut reads = 0;
                while !done.load(Ordering::Relaxed) {
                    let text = fs::read_to_string(&path).expect("the file is always there");
                    assert!(documents.contains(&text), "read {} bytes of a write", text.len());
                    reads += 1;
                }
                reads
            });
            for round in 0..60 {
                write_atomic(&path, documents[round % 2].as_bytes()).unwrap();
            }
            done.store(true, Ordering::Relaxed);
            assert!(reader.join().unwrap() > 0);
        });
        assert_eq!(dir.file_names(), ["settings.json"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_write_through_a_link_replaces_the_file_it_points_to() {
        let dir = TempDir::new();
        let real = dir.file("real.json");
        let link = dir.file("link.json");
        fs::write(&real, b"old").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();

        write_atomic(&link, b"new").unwrap();
        assert!(link.is_symlink());
        assert_eq!(fs::read(&real).unwrap(), b"new");
    }

    #[test]
    fn json_round_trips_and_a_missing_file_reads_as_none() {
        let dir = TempDir::new();
        let path = dir.file("numbers.json");
        assert_eq!(read_json::<Vec<u32>>(&path, "numbers"), None);
        assert!(dir.file_names().is_empty());

        write_json(&path, &vec![1u32, 2, 3], "numbers");
        assert_eq!(read_json::<Vec<u32>>(&path, "numbers"), Some(vec![1, 2, 3]));
    }

    #[test]
    fn a_file_that_cannot_be_parsed_is_moved_aside() {
        let dir = TempDir::new();
        let path = dir.file("numbers.json");
        for garbage in [&b"[1, 2,"[..], b"", b"\xff\xfe not text"] {
            fs::write(&path, garbage).unwrap();
            assert_eq!(read_json::<Vec<u32>>(&path, "numbers"), None);
            // The bytes are kept, and the name is free for the next save.
            assert_eq!(dir.file_names(), ["numbers.json.corrupt"]);
            assert_eq!(fs::read(corrupt_path(&path)).unwrap(), garbage);
        }
    }
}
