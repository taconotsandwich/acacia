use super::*;

fn store(directory: &Path) -> DiskPipelineCache {
    DiskPipelineCache::at(directory, b"app-1", "vulkan", b"device-driver-1")
}

#[test]
fn persists_and_replaces_complete_payloads() {
    let directory = tempfile::tempdir().unwrap();
    let cache = store(directory.path());
    assert!(cache.load().unwrap().is_none());
    cache.save(b"first pipeline set").unwrap();
    assert_eq!(cache.load().unwrap().unwrap(), b"first pipeline set");
    cache.save(b"new").unwrap();
    assert_eq!(cache.load().unwrap().unwrap(), b"new");
}

#[test]
fn app_backend_device_and_driver_changes_never_reuse_data() {
    let directory = tempfile::tempdir().unwrap();
    let cache = store(directory.path());
    cache.save(b"compiled").unwrap();
    for foreign in [
        DiskPipelineCache::at(directory.path(), b"app-2", "vulkan", b"device-driver-1"),
        DiskPipelineCache::at(directory.path(), b"app-1", "wgpu", b"device-driver-1"),
        DiskPipelineCache::at(directory.path(), b"app-1", "vulkan", b"device-driver-2"),
    ] {
        assert_ne!(foreign.path, cache.path);
        fs::copy(&cache.path, &foreign.path).unwrap();
        assert!(
            foreign.load().unwrap().is_none(),
            "renamed foreign files are rejected too"
        );
    }
}

#[test]
fn corrupt_or_truncated_data_is_ignored() {
    let directory = tempfile::tempdir().unwrap();
    let cache = store(directory.path());
    cache.save(b"driver bytes").unwrap();
    let valid = fs::read(&cache.path).unwrap();
    for index in 0..valid.len() {
        let mut corrupt = valid.clone();
        corrupt[index] ^= 1;
        fs::write(&cache.path, &corrupt).unwrap();
        assert!(cache.load().unwrap().is_none(), "corruption at {index}");
        fs::write(&cache.path, &valid[..index]).unwrap();
        assert!(cache.load().unwrap().is_none(), "truncation at {index}");
    }
}

#[test]
fn oversized_data_does_not_allocate_or_replace_a_valid_file() {
    let directory = tempfile::tempdir().unwrap();
    let cache = store(directory.path());
    cache.save(b"valid").unwrap();
    assert!(cache.save(&vec![0; MAX_PIPELINE_CACHE_BYTES + 1]).is_err());
    assert_eq!(cache.load().unwrap().unwrap(), b"valid");
    File::options()
        .write(true)
        .open(&cache.path)
        .unwrap()
        .set_len((MAX_PIPELINE_CACHE_BYTES + HEADER + 1) as u64)
        .unwrap();
    assert!(cache.load().unwrap().is_none());
}

#[test]
fn bounds_old_versions_and_cleans_crashed_temporary_writes() {
    let directory = tempfile::tempdir().unwrap();
    let orphan = directory.path().join(".tmpcrashed");
    File::create(&orphan).unwrap().set_len(DIRECTORY_BYTES).unwrap();
    for version in 0u8..70 {
        DiskPipelineCache::at(directory.path(), &[version], "vk", b"gpu")
            .save(b"bytes")
            .unwrap();
    }
    assert!(!orphan.exists());
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), DIRECTORY_FILES + 1);
}

/// Whether `result` saved the payload. The cache being in use is the only
/// failure; Windows also refuses to replace a file that a load has open.
fn saved(result: io::Result<()>) -> bool {
    match result {
        Ok(()) => true,
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => false,
        Err(error) if cfg!(windows) && error.kind() == io::ErrorKind::PermissionDenied => false,
        Err(error) => panic!("save the pipeline cache: {error}"),
    }
}

#[test]
fn concurrent_writers_and_readers_only_observe_complete_records() {
    let directory = tempfile::tempdir().unwrap();
    store(directory.path()).save(&vec![8; 65536]).unwrap();
    let saves: usize = std::thread::scope(|scope| {
        let threads: Vec<_> = (0u8..8)
            .map(|value| {
                let directory = directory.path();
                scope.spawn(move || {
                    let cache = store(directory);
                    let mut saves = 0;
                    for _ in 0..8 {
                        saves += usize::from(saved(cache.save(&vec![value; 65536])));
                        let bytes = cache.load().unwrap().unwrap();
                        assert_eq!(bytes.len(), 65536);
                        assert!(bytes.iter().all(|byte| *byte == bytes[0]));
                    }
                    saves
                })
            })
            .collect();
        threads.into_iter().map(|thread| thread.join().unwrap()).sum()
    });
    assert!(saves > 0);
}

#[test]
fn loading_a_missing_cache_does_not_create_its_directory_or_lock() {
    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("missing");
    assert!(store(&missing).load().unwrap().is_none());
    assert!(!missing.exists());
}

fn directory_lock(directory: &Path) -> File {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(directory.join(".lock"))
        .unwrap()
}

/// Runs `action` on a thread of its own while this one holds `lock`, and fails
/// if it waits for the lock.
fn while_locked<T: Send>(lock: acacia_file_lock::FileLock, action: impl FnOnce() -> T + Send) -> T {
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(move || done.send(action()).unwrap());
        let result = finished.recv_timeout(std::time::Duration::from_secs(5));
        drop(lock);
        result.expect("the cache waits for another process")
    })
}

#[test]
fn a_load_during_another_process_save_reads_the_last_record() {
    let directory = tempfile::tempdir().unwrap();
    let cache = store(directory.path());
    cache.save(b"complete").unwrap();
    let writer = acacia_file_lock::FileLock::lock(directory_lock(directory.path())).unwrap();
    assert_eq!(
        while_locked(writer, || cache.load()).unwrap().as_deref(),
        Some(b"complete".as_slice())
    );
}

/// A load that does not wait can find that a save has just pruned its record.
#[test]
fn a_load_after_another_process_pruned_the_record_is_a_miss() {
    let directory = tempfile::tempdir().unwrap();
    let cache = store(directory.path());
    cache.save(b"complete").unwrap();
    let writer = acacia_file_lock::FileLock::lock(directory_lock(directory.path())).unwrap();
    fs::remove_file(&cache.path).unwrap();
    assert_eq!(while_locked(writer, || cache.load()).unwrap(), None);
}

#[test]
fn a_save_while_another_process_uses_the_cache_keeps_the_old_record() {
    let directory = tempfile::tempdir().unwrap();
    let cache = store(directory.path());
    cache.save(b"old").unwrap();
    for lock in [
        acacia_file_lock::FileLock::lock,
        acacia_file_lock::FileLock::lock_shared,
    ] {
        let holder = lock(directory_lock(directory.path())).unwrap();
        assert!(!saved(while_locked(holder, || cache.save(b"new"))));
        assert_eq!(cache.load().unwrap().unwrap(), b"old");
    }
    cache.save(b"new").unwrap();
    assert_eq!(cache.load().unwrap().unwrap(), b"new");
}

#[test]
fn loads_of_several_processes_do_not_exclude_each_other() {
    let directory = tempfile::tempdir().unwrap();
    let cache = store(directory.path());
    cache.save(b"complete").unwrap();
    let reader = acacia_file_lock::FileLock::lock_shared(directory_lock(directory.path())).unwrap();
    assert_eq!(
        while_locked(reader, || cache.load()).unwrap().as_deref(),
        Some(b"complete".as_slice())
    );
}

/// A zeroed payload maps the shared zero page until `load` copies it.
#[test]
fn a_payload_at_the_size_limit_round_trips() {
    let directory = tempfile::tempdir().unwrap();
    let cache = store(directory.path());
    let payload = vec![0; MAX_PIPELINE_CACHE_BYTES];
    cache.save(&payload).unwrap();
    assert_eq!(cache.load().unwrap(), Some(payload));
}

/// The length check runs before the read, so a record that grows in between
/// is cut off one byte past the limit and refused, never truncated into a
/// valid record. A FIFO reports no length and grows as its writer writes.
#[cfg(unix)]
#[test]
fn a_record_that_grows_past_the_limit_while_it_is_read_is_ignored() {
    use std::os::unix::ffi::OsStrExt;

    let directory = tempfile::tempdir().unwrap();
    let cache = store(directory.path());
    cache.save(b"leaves the directory lock behind").unwrap();
    fs::remove_file(&cache.path).unwrap();
    let fifo = std::ffi::CString::new(cache.path.as_os_str().as_bytes()).unwrap();
    // SAFETY: `fifo` is a NUL-terminated path that mkfifo only reads.
    assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
    let payload = vec![7_u8; MAX_PIPELINE_CACHE_BYTES];
    let mut record = Vec::with_capacity(HEADER + MAX_PIPELINE_CACHE_BYTES + 1);
    record.extend_from_slice(MAGIC);
    record.extend_from_slice(&cache.key);
    record.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    record.extend_from_slice(&Sha256::digest(&payload));
    record.extend_from_slice(&payload);
    record.push(0);
    std::thread::scope(|scope| {
        let writer = scope.spawn(|| {
            let mut file = OpenOptions::new().write(true).open(&cache.path).unwrap();
            // A reader that stops early breaks the pipe under the last bytes.
            let _ = file.write_all(&record);
        });
        assert_eq!(cache.load().unwrap(), None);
        writer.join().unwrap();
    });
}

/// A lock path below a regular file fails with `NotADirectory`, which is not
/// a missing cache.
#[cfg(unix)]
#[test]
fn a_cache_directory_that_cannot_be_opened_is_an_error_not_a_miss() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("not-a-directory");
    File::create(&file).unwrap();
    assert!(store(&file).load().is_err());
}

#[test]
fn prune_removes_the_oldest_files_until_the_incoming_one_fits() {
    let directory = tempfile::tempdir().unwrap();
    let names = [".tmp-oldest", ".tmp-older", ".tmp-newest"];
    for (age, name) in (1u64..).zip(names) {
        let file = File::create(directory.path().join(name)).unwrap();
        file.set_len(DIRECTORY_BYTES / 2).unwrap();
        file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(age))
            .unwrap();
    }

    store(directory.path()).save(b"bytes").unwrap();

    let kept = names.map(|name| directory.path().join(name).exists());
    assert_eq!(kept, [false, false, true]);
}

#[test]
fn an_executable_is_identified_by_its_length_and_the_time_it_was_written() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("game");
    let write = |content: &[u8], seconds: u64| {
        fs::write(&path, content).unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds))
            .unwrap();
        executable_identity(&path).unwrap()
    };
    let first = write(b"build", 100);
    assert_eq!(write(b"build", 100), first);
    assert_ne!(write(b"longer build", 100), first);
    assert_ne!(write(b"build", 101), first);
}

#[test]
fn an_executable_that_cannot_be_read_has_no_identity() {
    let directory = tempfile::tempdir().unwrap();
    assert!(executable_identity(&directory.path().join("missing")).is_err());
}

#[test]
fn saving_replaces_target_atomically_without_leaving_staging_files() {
    let directory = tempfile::tempdir().unwrap();
    let cache = store(directory.path());
    for payload in [b"first-pass".as_slice(), b"second-pass-longer", b"third"] {
        cache.save(payload).unwrap();
        assert_eq!(cache.load().unwrap().as_deref(), Some(payload));
        let mut names: Vec<_> = fs::read_dir(directory.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        let target = cache.path.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(names, [".lock".to_string(), target]);
    }
}

#[test]
fn a_started_program_is_told_the_directory_of_this_process() {
    let expected = std::env::var_os(DIRECTORY_ENV).map_or_else(
        || crate::AcaciaPaths::discover().unwrap().cache_dir().join("pipelines"),
        PathBuf::from,
    );
    let mut command = Command::new("game");
    share_directory(&mut command);
    let told: Vec<_> = command.get_envs().collect();
    assert_eq!(
        told,
        [(std::ffi::OsStr::new(DIRECTORY_ENV), Some(expected.as_os_str()))]
    );
}

#[test]
fn a_started_program_keeps_the_directory_it_was_given() {
    for variable in [DIRECTORY_ENV, crate::HOME_ENV] {
        let mut command = Command::new("game");
        command.env(variable, "/elsewhere");
        share_directory(&mut command);
        let told: Vec<_> = command.get_envs().collect();
        assert_eq!(
            told,
            [(std::ffi::OsStr::new(variable), Some(std::ffi::OsStr::new("/elsewhere")))]
        );
    }
}
