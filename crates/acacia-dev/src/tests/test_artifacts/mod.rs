
use super::*;

const FIXTURE_LIBTEST: CargoArtifactSelector<'static> = CargoArtifactSelector {
    label: "fixture libtest",
    target_names: &["fixture_worker"],
    target_kind: "lib",
    test_profile: true,
};

const FIXTURE_CDYLIB: CargoArtifactSelector<'static> = CargoArtifactSelector {
    label: "fixture cdylib",
    target_names: &["fixture_worker"],
    target_kind: DYNAMIC_LIBRARY_KIND,
    test_profile: false,
};

fn dynamic_library(stem: &str) -> String {
    format!("/tmp/{stem}.{}", std::env::consts::DLL_EXTENSION)
}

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

    let mut libraries = BTreeSet::new();
    let mut library_finished = None;
    let selected = dynamic_library("libfixture_worker");
    let message = serde_json::json!({
        "reason": "compiler-artifact",
        "target": { "name": "fixture_worker", "kind": ["rlib", DYNAMIC_LIBRARY_KIND] },
        "profile": { "test": false },
        "executable": Value::Null,
        "filenames": [
            "/tmp/libfixture_worker.rlib",
            &selected,
            "/tmp/libfixture_worker.a",
        ]
    });
    observe_cargo_message(
        &message,
        &FIXTURE_CDYLIB,
        &mut libraries,
        &mut library_finished,
    )
    .unwrap();
    assert_eq!(libraries, BTreeSet::from([PathBuf::from(selected)]));

    let unnamed = serde_json::json!({
        "reason": "compiler-artifact",
        "target": { "name": "fixture_worker", "kind": [DYNAMIC_LIBRARY_KIND] },
        "profile": { "test": false },
        "filenames": ["/tmp/libfixture_worker.rlib"]
    });
    assert!(observe_cargo_message(
        &unnamed,
        &FIXTURE_CDYLIB,
        &mut libraries,
        &mut library_finished
    )
    .is_err());

    let listless = serde_json::json!({
        "reason": "compiler-artifact",
        "target": { "name": "fixture_worker", "kind": [DYNAMIC_LIBRARY_KIND] },
        "profile": { "test": false }
    });
    assert!(observe_cargo_message(
        &listless,
        &FIXTURE_CDYLIB,
        &mut libraries,
        &mut library_finished
    )
    .is_err());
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
