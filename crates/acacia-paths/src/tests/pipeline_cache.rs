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
    File::create(&orphan)
        .unwrap()
        .set_len(DIRECTORY_BYTES)
        .unwrap();
    for version in 0u8..70 {
        DiskPipelineCache::at(directory.path(), &[version], "vk", b"gpu")
            .save(b"bytes")
            .unwrap();
    }
    assert!(!orphan.exists());
    assert_eq!(
        fs::read_dir(directory.path()).unwrap().count(),
        DIRECTORY_FILES + 1
    );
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
        assert!(matches!(
            before_unlock,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        ));
        assert_eq!(
            done_rx
                .recv_timeout(std::time::Duration::from_secs(2))
                .unwrap()
                .unwrap(),
            Some(b"complete".to_vec())
        );
    });
}
