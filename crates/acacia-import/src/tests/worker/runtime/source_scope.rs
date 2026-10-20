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
