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

#[test]
fn concurrent_writers_and_readers_only_observe_complete_records() {
    let directory = tempfile::tempdir().unwrap();
    std::thread::scope(|scope| {
        for value in 0u8..8 {
            let directory = directory.path();
            scope.spawn(move || {
                let cache = store(directory);
                for _ in 0..8 {
                    cache.save(&vec![value; 65536]).unwrap();
                    let bytes = cache.load().unwrap().unwrap();
                    assert_eq!(bytes.len(), 65536);
                    assert!(bytes.iter().all(|byte| *byte == bytes[0]));
                }
            });
        }
    });
}

#[test]
fn loading_a_missing_cache_does_not_create_its_directory_or_lock() {
    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("missing");
    assert!(store(&missing).load().unwrap().is_none());
    assert!(!missing.exists());
}

#[test]
fn cache_reads_wait_for_the_publishers_directory_lock() {
    let directory = tempfile::tempdir().unwrap();
    let cache = store(directory.path());
    cache.save(b"complete").unwrap();
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(directory.path().join(".lock"))
        .unwrap();
    let writer = acacia_file_lock::FileLock::lock(file).unwrap();
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            started_tx.send(()).unwrap();
            done_tx.send(cache.load()).unwrap();
        });
        let started = started_rx.recv_timeout(std::time::Duration::from_secs(2));
        let before_unlock = done_rx.recv_timeout(std::time::Duration::from_millis(50));
        drop(writer);
        started.unwrap();
        assert!(matches!(before_unlock, Err(std::sync::mpsc::RecvTimeoutError::Timeout)));
        assert_eq!(
            done_rx
                .recv_timeout(std::time::Duration::from_secs(2))
                .unwrap()
                .unwrap(),
            Some(b"complete".to_vec())
        );
    });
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
