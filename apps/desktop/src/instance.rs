use std::fs::{DirBuilder, File, TryLockError};
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;
use std::time::Duration;

// The length is a single, coalescing marker. Only the lock holder can acknowledge.
const STARTING: u64 = 0;
const REQUESTED: u64 = 1;
const ACKNOWLEDGED: u64 = 2;
const RETRIES: usize = 20;

pub struct Primary {
    lock: File,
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
    // Allow four 250 ms activation polls before leaving the request queued.
    acquire_with_wait(dir, hidden, || {
        std::thread::sleep(Duration::from_millis(50))
    })
}

fn acquire_with_wait(
    dir: &Path,
    hidden: bool,
    mut wait: impl FnMut(),
) -> io::Result<Option<Primary>> {
    DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    let lock = File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .mode(0o600)
        .open(dir.join("instance.lock"))?;
    for attempt in 0..=RETRIES {
        match lock.try_lock() {
            Ok(()) => {
                // Discard stale requests. A live waiter can distinguish this from an ack.
                lock.set_len(STARTING)?;
                return Ok(Some(Primary { lock }));
            }
            Err(TryLockError::Error(error)) => return Err(error),
            Err(TryLockError::WouldBlock) if hidden => return Ok(None),
            Err(TryLockError::WouldBlock) => {}
        }

        // Always post once, even if the previous launch was acknowledged.
        let marker = lock.metadata()?.len();
        if attempt == 0 || marker == STARTING {
            lock.set_len(REQUESTED)?;
        } else if marker == ACKNOWLEDGED {
            return Ok(None);
        }
        if attempt < RETRIES {
            wait();
        }
    }
    Ok(None)
}

impl Primary {
    pub fn take_activation(&mut self) -> io::Result<bool> {
        if self.lock.metadata()?.len() != REQUESTED {
            return Ok(false);
        }
        self.lock.set_len(ACKNOWLEDGED)?;
        Ok(true)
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
        let elected = Barrier::new(8);
        let mut winners = std::thread::scope(|scope| {
            let launches: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        // Let the winner initialize before the losers retry.
                        let mut first = true;
                        let result = acquire_with_wait(dir.path(), false, || {
                            if first {
                                first = false;
                                elected.wait();
                            }
                        })
                        .unwrap();
                        if result.is_some() {
                            elected.wait();
                        }
                        result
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
            let result = acquire_with_wait(dir.path(), false, || {
                assert!(primary.take_activation().unwrap());
            })
            .unwrap();
            assert!(result.is_none());
            assert!(!primary.take_activation().unwrap());
        }
    }

    #[test]
    fn visible_launch_takes_over_after_last_poll() {
        let dir = tempfile::tempdir().unwrap();
        let mut old = acquire(dir.path(), false).unwrap();
        assert!(!old.as_mut().unwrap().take_activation().unwrap());

        let mut reopened = acquire_with_wait(dir.path(), false, || {
            let exiting = old.take().unwrap();
            assert_eq!(exiting.lock.metadata().unwrap().len(), REQUESTED);
            drop(exiting);
        })
        .unwrap()
        .unwrap();
        assert!(acquire(dir.path(), true).unwrap().is_none());
        assert!(!reopened.take_activation().unwrap());
    }

    #[test]
    fn visible_waiter_reposts_when_login_wins_during_shutdown() {
        let dir = tempfile::tempdir().unwrap();
        let mut old = acquire(dir.path(), true).unwrap();
        let mut login: Option<Primary> = None;
        let result = acquire_with_wait(dir.path(), false, || {
            if let Some(primary) = &mut login {
                assert!(primary.take_activation().unwrap());
            } else {
                drop(old.take());
                login = acquire(dir.path(), true).unwrap();
                assert!(!login.as_mut().unwrap().take_activation().unwrap());
            }
        })
        .unwrap();
        assert!(result.is_none());
        assert!(!login.unwrap().take_activation().unwrap());
    }

    #[test]
    fn login_launch_leaves_primary_hidden() {
        let dir = tempfile::tempdir().unwrap();
        let start = Barrier::new(2);
        let mut primary = std::thread::scope(|scope| {
            let launch = || {
                start.wait();
                acquire(dir.path(), true).unwrap()
            };
            let other = scope.spawn(launch);
            launch().xor(other.join().unwrap()).unwrap()
        });
        assert!(!primary.take_activation().unwrap());
    }

    #[test]
    fn restart_ignores_unconsumed_activation() {
        let dir = tempfile::tempdir().unwrap();
        let primary = acquire(dir.path(), false).unwrap().unwrap();
        let mut waits = 0;
        assert!(
            acquire_with_wait(dir.path(), false, || waits += 1)
                .unwrap()
                .is_none()
        );
        assert_eq!(waits, RETRIES);
        assert_eq!(primary.lock.metadata().unwrap().len(), REQUESTED);
        drop(primary);
        let mut restarted = acquire(dir.path(), true).unwrap().unwrap();
        assert!(!restarted.take_activation().unwrap());
    }
}
