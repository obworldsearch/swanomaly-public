//! One app per data folder: two of them would run two nodes and two miners on it. The first holds a lock on a file of the folder for
//! as long as it runs (the system releases it when the process ends, however it ends); a second one asks the first to show its
//! window, by leaving a file there, and stops.

use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

const LOCK: &str = "instance.lock";
const SHOW: &str = "show-window";

/// The claim of the app that runs on a data folder; dropped, the folder is free again.
#[derive(Debug)]
pub struct Instance {
    lock: File,
    dir: PathBuf,
}

/// The lock is released by name, not left to the closing of the file: a program being started by another thread shares the open
/// file until it has replaced itself, and would keep the folder taken for that long.
impl Drop for Instance {
    fn drop(&mut self) {
        let _ = self.lock.unlock();
    }
}

impl Instance {
    /// Claims the data folder; `None` when another app runs on it.
    ///
    /// # Errors
    /// The folder or its lock file cannot be opened.
    pub fn claim(dir: &Path) -> io::Result<Option<Instance>> {
        std::fs::create_dir_all(dir)?;
        let lock = OpenOptions::new().create(true).truncate(false).write(true).open(dir.join(LOCK))?;
        match lock.try_lock() {
            Ok(()) => {
                // A request left for an app that has since closed is not one for this run.
                let _ = std::fs::remove_file(dir.join(SHOW));
                Ok(Some(Instance { lock, dir: dir.to_path_buf() }))
            }
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(e)) => Err(e),
        }
    }

    /// Asks the app that runs on `dir` to show its window.
    ///
    /// # Errors
    /// The folder cannot be written.
    pub fn ask_to_show(dir: &Path) -> io::Result<()> {
        std::fs::write(dir.join(SHOW), b"")
    }

    /// Whether another start of the app asked for the window since the last call.
    #[must_use]
    pub fn asked_to_show(&self) -> bool {
        std::fs::remove_file(self.dir.join(SHOW)).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_data_folder_has_one_app_and_a_second_start_shows_the_first() {
        let dir = std::env::temp_dir().join(format!("swanomaly-instance-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Instance::ask_to_show(&dir).unwrap_err();
        let first = Instance::claim(&dir).unwrap().expect("the folder is free");
        assert!(Instance::claim(&dir).unwrap().is_none(), "a second app is refused");
        assert!(!first.asked_to_show());
        Instance::ask_to_show(&dir).unwrap();
        assert!(first.asked_to_show());
        assert!(!first.asked_to_show(), "one request shows the window once");
        Instance::ask_to_show(&dir).unwrap();
        drop(first);
        let next = Instance::claim(&dir).unwrap().expect("freed by the app that closed");
        assert!(!next.asked_to_show(), "an old request is forgotten");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_released_folder_is_free_while_a_copy_of_the_lock_file_is_still_open() {
        let dir = std::env::temp_dir().join(format!("swanomaly-instance-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let first = Instance::claim(&dir).unwrap().expect("the folder is free");
        // What a program being started holds until it has replaced itself: a second handle on the same open file.
        let copy = first.lock.try_clone().unwrap();
        drop(first);
        assert!(Instance::claim(&dir).unwrap().is_some(), "freed by the app that closed");
        drop(copy);
        let _ = std::fs::remove_dir_all(dir);
    }
}
