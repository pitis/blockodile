use std::fs::{DirBuilder, File, TryLockError};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;

pub struct Primary {
    lock: File,
    seen: u64,
}

pub fn launch(hidden: bool) -> io::Result<Option<Primary>> {
    let home = std::env::home_dir().ok_or_else(|| io::Error::other("no home directory"))?;
    // The installer can replace the entire Blockodile directory.
    acquire(
        &home.join("Library/Application Support/Blockodile Desktop"),
        hidden,
    )
}

fn acquire(dir: &Path, hidden: bool) -> io::Result<Option<Primary>> {
    DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    let mut lock = File::options()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(dir.join("instance.lock"))?;
    // Sample before election. Clearing the file after winning could erase a racing launch.
    let seen = lock.metadata()?.len();
    match lock.try_lock() {
        Ok(()) => Ok(Some(Primary { lock, seen })),
        Err(TryLockError::WouldBlock) => {
            if !hidden {
                lock.write_all(b"+")?;
            }
            Ok(None)
        }
        Err(TryLockError::Error(error)) => Err(error),
    }
}

impl Primary {
    pub fn take_activation(&mut self) -> io::Result<bool> {
        let len = self.lock.metadata()?.len();
        let requested = len > self.seen;
        self.seen = len;
        Ok(requested)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;

    #[test]
    fn simultaneous_launches_elect_one_primary_and_queue_activation() {
        let dir = tempfile::tempdir().unwrap();
        let start = Barrier::new(8);
        let mut winners = std::thread::scope(|scope| {
            let launches: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        acquire(dir.path(), false).unwrap()
                    })
                })
                .collect();
            launches
                .into_iter()
                .filter_map(|t| t.join().unwrap())
                .collect::<Vec<_>>()
        });
        assert_eq!(winners.len(), 1);
        assert!(winners[0].take_activation().unwrap());
        assert!(!winners[0].take_activation().unwrap());
    }

    #[test]
    fn normal_launch_restores_a_hidden_primary_each_time() {
        let dir = tempfile::tempdir().unwrap();
        let mut primary = acquire(dir.path(), true).unwrap().unwrap();
        for _ in 0..2 {
            assert!(acquire(dir.path(), false).unwrap().is_none());
            assert!(primary.take_activation().unwrap());
            assert!(!primary.take_activation().unwrap());
        }
    }

    #[test]
    fn login_launch_leaves_primary_hidden() {
        let dir = tempfile::tempdir().unwrap();
        let mut primary = acquire(dir.path(), true).unwrap().unwrap();
        assert!(acquire(dir.path(), true).unwrap().is_none());
        assert!(!primary.take_activation().unwrap());
    }

    #[test]
    fn restart_ignores_unconsumed_activation() {
        let dir = tempfile::tempdir().unwrap();
        let primary = acquire(dir.path(), false).unwrap().unwrap();
        assert!(acquire(dir.path(), false).unwrap().is_none());
        drop(primary);
        let mut restarted = acquire(dir.path(), true).unwrap().unwrap();
        assert!(!restarted.take_activation().unwrap());
    }
}
