use super::*;
use acacia_asset::ImportTarget;

#[test]
fn only_the_editor_adds_ui_to_worker_package_requirements() {
    for role in [ImportRole::Editor, ImportRole::Client, ImportRole::Server] {
        let target = if role == ImportRole::Editor {
            ImportTarget::editor()
        } else {
            ImportTarget::standard("linux", role).unwrap()
        };
        let initialization = WorkerInitialization::new(
            "test-engine",
            target,
            vec!["acacia-core".to_string()],
            Vec::new(),
        )
        .unwrap();
        let packages = required_engine_packages(&initialization);
        assert_eq!(
            packages.iter().any(|package| package == "acacia-ui"),
            role == ImportRole::Editor
        );
        assert_eq!(initialization.engine_packages(), ["acacia-core"]);
    }
}
