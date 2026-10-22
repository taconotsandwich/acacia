use super::GroupReads;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicUsize, Ordering};
use std::io::{Error, ErrorKind};
use std::sync::Barrier;

#[test]
fn overlapping_assets_read_the_same_group_once() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let path = file.path();
    let groups = GroupReads::default();
    let reads = AtomicUsize::new(0);
    let consumers = Barrier::new(4);
    std::thread::scope(|threads| {
        let workers: Vec<_> = (0..4)
            .map(|_| {
                threads.spawn(|| {
                    groups
                        .with_bytes(
                            path,
                            || {
                                reads.fetch_add(1, Ordering::SeqCst);
                                Ok(b"shared packed group".to_vec())
                            },
                            |bytes| {
                                consumers.wait();
                                Ok(bytes.to_vec())
                            },
                        )
                        .unwrap()
                })
            })
            .collect();
        for worker in workers {
            assert_eq!(worker.join().unwrap(), b"shared packed group");
        }
    });
    assert_eq!(reads.load(Ordering::SeqCst), 1);
}

#[test]
fn finished_reads_do_not_cache_an_old_group() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let groups = GroupReads::default();
    for expected in [b"old".as_slice(), b"replacement".as_slice()] {
        let actual = groups
            .with_bytes(
                file.path(),
                || Ok(expected.to_vec()),
                |bytes| Ok(bytes.to_vec()),
            )
            .unwrap();
        assert_eq!(actual, expected);
    }
}

#[test]
fn different_groups_read_and_consume_independently() {
    let files = [
        tempfile::NamedTempFile::new().unwrap(),
        tempfile::NamedTempFile::new().unwrap(),
    ];
    let paths = Arc::new(files.each_ref().map(|file| file.path().to_path_buf()));
    let groups = Arc::new(GroupReads::default());
    let consumers = Arc::new(Barrier::new(4));
    let reads = Arc::new(AtomicUsize::new(0));
    let workers: Vec<_> = (0..4)
        .map(|index| {
            let groups = Arc::clone(&groups);
            let consumers = Arc::clone(&consumers);
            let reads = Arc::clone(&reads);
            let paths = Arc::clone(&paths);
            std::thread::spawn(move || {
                let name = if index % 2 == 0 {
                    "first.bin"
                } else {
                    "second.bin"
                };
                groups
                    .with_bytes(
                        &paths[index % 2],
                        || {
                            reads.fetch_add(1, Ordering::SeqCst);
                            Ok(name.as_bytes().to_vec())
                        },
                        |bytes| {
                            consumers.wait();
                            assert_eq!(bytes, name.as_bytes());
                            Ok(())
                        },
                    )
                    .unwrap();
            })
        })
        .collect();
    for worker in workers {
        worker.join().unwrap();
    }
    assert_eq!(reads.load(Ordering::SeqCst), 2);
}

#[test]
fn failed_reads_can_be_retried() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let groups = GroupReads::default();
    let failed = groups.with_bytes(
        file.path(),
        || Err(Error::new(ErrorKind::NotFound, "group unavailable")),
        |_| Ok(()),
    );
    assert!(
        matches!(failed, Err(crate::AssetError::Io(error)) if error.kind() == ErrorKind::NotFound)
    );
    let retried = groups
        .with_bytes(
            file.path(),
            || Ok(b"now available".to_vec()),
            |bytes| Ok(bytes.to_vec()),
        )
        .unwrap();
    assert_eq!(retried, b"now available");
}

#[test]
fn replacement_is_visible_while_an_old_extraction_is_active() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let path = file.path();
    std::fs::write(path, b"old").unwrap();
    let groups = GroupReads::default();
    let (started, observing) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel();
    std::thread::scope(|threads| {
        let groups = &groups;
        let old = threads.spawn(move || {
            groups
                .with_bytes(
                    path,
                    || std::fs::read(path),
                    |bytes| {
                        started.send(()).unwrap();
                        released.recv().unwrap();
                        Ok(bytes.to_vec())
                    },
                )
                .unwrap()
        });
        observing.recv().unwrap();
        std::fs::write(path, b"replacement").unwrap();
        let current = groups
            .with_bytes(path, || std::fs::read(path), |bytes| Ok(bytes.to_vec()))
            .unwrap();
        release.send(()).unwrap();
        assert_eq!(old.join().unwrap(), b"old");
        assert_eq!(current, b"replacement");
    });
}
