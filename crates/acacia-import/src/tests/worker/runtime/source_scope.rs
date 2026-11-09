use super::*;
use acacia_import_protocol::WorkerInitialization;

#[test]
fn editor_scoped_importers_reject_game_sources_even_when_invoked_by_id() {
    let project = tempfile::tempdir().unwrap();
    let assets = project.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    let target = ImportTarget::editor();
    let initialization = WorkerInitialization::new(
        "acacia-test-engine",
        target.clone(),
        vec!["acacia-core".to_string()],
        Vec::new(),
    )
    .unwrap();
    let runtime = WorkerRuntime::initialize(&initialization).unwrap();
    for (importer, file, contents) in [
        ("ui-document", "game.html", "<html><body>Game</body></html>"),
        ("copy", "game.css", "p { color: red; }"),
    ] {
        let path = assets.join(file);
        std::fs::write(&path, contents).unwrap();
        let key = AssetKey::project(file).unwrap();
        let id = AssetId::new();
        let request = ImportAnalyzeRequest::new(
            id,
            key.clone(),
            path.to_string_lossy(),
            assets.to_string_lossy(),
            acacia_asset::ImporterSettings::empty(),
            target.clone(),
            BTreeMap::from([(key, id)]),
        )
        .unwrap();
        let invocation =
            ImporterInvocation::new(1, importer, ImporterRequest::Analyze(request)).unwrap();
        let ImporterInvocationOutcome::Failed(failure) = runtime.invoke(invocation, &mut ()) else {
            panic!("{importer} accepted a game source outside its editor-folder scope");
        };
        assert_eq!(failure.kind(), ImportFailureKind::InvalidAction);
        assert!(failure.message().contains("scope"), "{failure}");
    }
}

#[test]
fn importers_reject_sources_inside_a_script_crate_even_when_invoked_by_id() {
    let project = tempfile::tempdir().unwrap();
    let assets = project.path().join("assets");
    for directory in ["scripts/rust/tests/editor", "scripts/rust/target"] {
        std::fs::create_dir_all(assets.join(directory)).unwrap();
    }
    let target = ImportTarget::editor();
    let crates = vec![AssetKey::project("scripts/rust").unwrap()];
    let initialization = WorkerInitialization::new(
        "acacia-test-engine",
        target.clone(),
        vec!["acacia-core".to_string(), "acacia-ui".to_string()],
        Vec::new(),
    )
    .unwrap()
    .with_script_crates(crates.clone());
    let runtime = WorkerRuntime::initialize(&initialization).unwrap();
    assert_eq!(runtime.catalog().script_crates(), crates);
    for (importer, file, contents, in_crate) in [
        (
            "ui-document",
            "scripts/rust/tests/editor/Stats.html",
            "<html><body>Stats</body></html>",
            true,
        ),
        ("copy", "scripts/rust/target/baseline.json", "{}", true),
        ("copy", "scripts/rust.json", "{}", false),
    ] {
        let path = assets.join(file);
        std::fs::write(&path, contents).unwrap();
        let key = AssetKey::project(file).unwrap();
        let id = AssetId::new();
        let request = ImportAnalyzeRequest::new(
            id,
            key.clone(),
            path.to_string_lossy(),
            assets.to_string_lossy(),
            acacia_asset::ImporterSettings::empty(),
            target.clone(),
            BTreeMap::from([(key, id)]),
        )
        .unwrap();
        let invocation =
            ImporterInvocation::new(1, importer, ImporterRequest::Analyze(request)).unwrap();
        match runtime.invoke(invocation, &mut ()) {
            ImporterInvocationOutcome::Failed(failure) => {
                assert!(in_crate, "{importer} rejected {file}: {failure}");
                assert_eq!(failure.kind(), ImportFailureKind::InvalidAction);
                assert!(failure.message().contains("scope"), "{failure}");
            }
            ImporterInvocationOutcome::Completed(_) => {
                assert!(
                    !in_crate,
                    "{importer} accepted {file} inside a script crate"
                );
            }
        }
    }
}
