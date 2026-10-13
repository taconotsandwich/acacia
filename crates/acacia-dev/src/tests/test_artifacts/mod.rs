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

    assert_eq!(fs::read(destination).unwrap(), b"fixture executable");
}

#[test]
fn executable_publication_rejects_empty_sources() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source");
    fs::write(&source, []).unwrap();

    assert!(publish_executable("fixture", &source, &directory.path().join("destination")).is_err());
}

#[test]
fn executable_publication_never_leaves_the_destination_missing() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source");
    let destination = directory.path().join("destination");
    fs::write(&source, b"fixture executable").unwrap();
    publish_executable("fixture", &source, &destination).unwrap();
    let done = std::sync::atomic::AtomicBool::new(false);
    let missing = std::thread::scope(|scope| {
        let watcher = scope.spawn(|| {
            let mut missing = 0;
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                missing += usize::from(fs::symlink_metadata(&destination).is_err());
            }
            missing
        });
        for _ in 0..200 {
            publish_executable("fixture", &source, &destination).unwrap();
        }
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        watcher.join().unwrap()
    });
    assert_eq!(
        missing, 0,
        "a reader beside the publisher found no executable"
    );
}
