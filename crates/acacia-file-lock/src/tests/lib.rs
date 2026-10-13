use std::fs::File;

use super::{FileLock, TryLockError};

#[test]
fn dropping_the_guard_releases_a_lock_that_an_inherited_descriptor_shares() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("build.lock");
    let lock = FileLock::lock(File::create(&path).unwrap()).unwrap();
    // A clone shares the open file description, as a forked child's copy does.
    let inherited = lock.file().try_clone().unwrap();
    drop(lock);
    FileLock::try_lock(File::open(&path).unwrap()).unwrap();
    drop(inherited);
}

#[test]
fn a_held_lock_hands_the_file_back_for_a_retry() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("build.lock");
    let held = FileLock::lock_shared(File::create(&path).unwrap()).unwrap();
    let shared = FileLock::try_lock_shared(File::open(&path).unwrap()).unwrap();
    let Err(TryLockError::WouldBlock(waiting)) = FileLock::try_lock(File::open(&path).unwrap())
    else {
        panic!("a shared holder must block an exclusive lock");
    };
    drop((held, shared));
    FileLock::try_lock(waiting).unwrap();
}
