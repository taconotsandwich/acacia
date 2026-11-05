use super::*;

const FIXTURE_LIBTEST: CargoArtifactSelector<'static> = CargoArtifactSelector {
    label: "fixture libtest",
    target_names: &["fixture_worker"],
    target_kind: "lib",
    test_profile: true,
};

#[test]
fn cargo_messages_select_only_the_requested_libtest_executable() {
    let mut artifacts = BTreeSet::new();
    let mut finished = None;
    for message in [
        serde_json::json!({
            "reason": "compiler-artifact",
            "target": { "name": "dependency", "kind": ["lib"] },
            "profile": { "test": true },
            "executable": "/tmp/dependency"
        }),
        serde_json::json!({
            "reason": "compiler-artifact",
            "target": { "name": "fixture_worker", "kind": ["lib"] },
            "profile": { "test": false },
            "executable": "/tmp/not-a-test"
        }),
        serde_json::json!({
            "reason": "compiler-artifact",
            "target": { "name": "fixture_worker", "kind": ["bin"] },
            "profile": { "test": true },
            "executable": "/tmp/not-the-library"
        }),
        serde_json::json!({
            "reason": "compiler-artifact",
            "target": { "name": "fixture_worker", "kind": ["lib"] },
            "profile": { "test": true },
            "executable": "/tmp/fixture-worker-test"
        }),
        serde_json::json!({ "reason": "build-finished", "success": true }),
    ] {
        observe_cargo_message(&message, &FIXTURE_LIBTEST, &mut artifacts, &mut finished).unwrap();
    }
    assert_eq!(
        artifacts,
        BTreeSet::from([PathBuf::from("/tmp/fixture-worker-test")])
    );
    assert_eq!(finished, Some(true));
}

#[test]
fn duplicate_build_finished_messages_are_rejected() {
    let mut artifacts = BTreeSet::new();
    let mut finished = None;
    let message = serde_json::json!({ "reason": "build-finished", "success": true });
    observe_cargo_message(&message, &FIXTURE_LIBTEST, &mut artifacts, &mut finished).unwrap();
    assert!(
        observe_cargo_message(&message, &FIXTURE_LIBTEST, &mut artifacts, &mut finished).is_err()
    );
}

#[test]
fn executable_publication_preserves_exact_bytes() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source");
    let destination = directory.path().join("nested/destination");
    fs::write(&source, b"fixture executable").unwrap();

    publish_executable("fixture", &source, &destination).unwrap();

    assert_eq!(fs::read(&destination).unwrap(), b"fixture executable");
    fs::write(&source, b"changed executable").unwrap();
    publish_executable("fixture", &source, &destination).unwrap();
    assert_eq!(fs::read(destination).unwrap(), b"changed executable");
}

#[test]
fn executable_publication_rejects_empty_sources() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source");
    fs::write(&source, []).unwrap();

    assert!(publish_executable("fixture", &source, &directory.path().join("destination")).is_err());
}

#[test]
fn concurrent_executable_publications_keep_complete_destination() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source");
    let destination = directory.path().join("destination");
    let contents = b"fixture executable".repeat(1024);
    fs::write(&source, &contents).unwrap();
    publish_executable("fixture", &source, &destination).unwrap();
    let done = std::sync::atomic::AtomicBool::new(false);
    let start = std::sync::Barrier::new(3);
    let (first, second, incomplete) = std::thread::scope(|scope| {
        let watcher = scope.spawn(|| {
            start.wait();
            let mut incomplete = 0;
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                incomplete +=
                    usize::from(!fs::read(&destination).is_ok_and(|bytes| bytes == contents));
            }
            incomplete
        });
        let concurrent = scope.spawn(|| {
            start.wait();
            (0..200).try_for_each(|_| publish_executable("fixture", &source, &destination))
        });
        start.wait();
        let first = (0..200).try_for_each(|_| publish_executable("fixture", &source, &destination));
        let second = concurrent.join();
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        (first, second, watcher.join().unwrap())
    });
    first.expect("first publisher succeeds");
    second.unwrap().expect("second publisher succeeds");
    assert_eq!(
        incomplete, 0,
        "a reader beside concurrent publishers found a missing or partial executable"
    );
}

#[cfg(unix)]
#[test]
fn an_identical_fixture_can_launch_while_it_is_republished() {
    use std::os::unix::fs::PermissionsExt as _;

    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source");
    let destination = directory.path().join("destination");
    fs::write(&source, b"#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&source, fs::Permissions::from_mode(0o755)).unwrap();
    publish_executable("fixture", &source, &destination).unwrap();
    fs::set_permissions(&destination, fs::Permissions::from_mode(0o644)).unwrap();
    publish_executable("fixture", &source, &destination).unwrap();

    let start = std::sync::Barrier::new(2);
    let (published, launched) = std::thread::scope(|scope| {
        let launches = scope.spawn(|| {
            start.wait();
            (0..200).try_for_each(|_| {
                let output = Command::new(&destination)
                    .output()
                    .map_err(|error| format!("launch published fixture: {error}"))?;
                if output.status.success() {
                    Ok(())
                } else {
                    Err(format!("published fixture exited with {}", output.status))
                }
            })
        });
        start.wait();
        let published =
            (0..200).try_for_each(|_| publish_executable("fixture", &source, &destination));
        (published, launches.join())
    });
    published.expect("publication succeeds while the fixture runs");
    launched
        .unwrap()
        .expect("the published fixture stays executable");
}

#[test]
fn concurrent_first_publications_preserve_source_bytes() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source");
    let contents = b"fixture executable".repeat(1024);
    fs::write(&source, &contents).unwrap();

    for attempt in 0..32 {
        let destination = directory.path().join(format!("destination-{attempt}"));
        let start = std::sync::Barrier::new(2);
        let (first, second) = std::thread::scope(|scope| {
            let concurrent = scope.spawn(|| {
                start.wait();
                publish_executable("fixture", &source, &destination)
            });
            start.wait();
            let first = publish_executable("fixture", &source, &destination);
            (first, concurrent.join())
        });
        first.expect("first publication succeeds");
        second.unwrap().expect("concurrent publication succeeds");
        assert_eq!(fs::read(destination).unwrap(), contents);
    }
}
