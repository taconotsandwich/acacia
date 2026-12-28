extern crate acacia_persistence_editor;

use acacia_editor_play::backend_contract::minimal_world;
use acacia_editor_play::{PlayModeBackend, PlaySessionStart};
use acacia_editor_runtime::RuntimePlayBackend;

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(acacia_persistence_editor::register);
}

#[test]
fn enter_rejects_invalid_persistence_fields_and_scope() {
    initialize_editor_registry();
    for (path, contents, expected) in [
        (
            "settings/player/persistence.acaciadata",
            "max_save_slots = 2\nunexpected = true\n",
            "unknown field",
        ),
        (
            "settings/project/persistence.acaciadata",
            "max_save_slots = 2\n",
            "no registered settings provider owns that key",
        ),
    ] {
        let project = tempfile::tempdir().unwrap();
        std::fs::write(
            project.path().join("test-project.acaprj"),
            "[engine.packages]\nenabled = [\"acacia-persistence\"]\n",
        )
        .unwrap();
        let mut write = acacia_asset::ProjectImportStore::begin_write(project.path()).unwrap();
        let _ = write.manifest_mut(&acacia_asset::ImportTarget::editor());
        write.commit().unwrap();
        let setting = project.path().join(path);
        std::fs::create_dir_all(setting.parent().unwrap()).unwrap();
        std::fs::write(setting, contents).unwrap();
        let user_paths = acacia_paths::AcaciaPaths::from_root(project.path().with_extension("user"));
        let mut backend = RuntimePlayBackend::new(&["acacia-persistence"]).with_user_paths(user_paths);
        let error = backend
            .enter(PlaySessionStart::new(&minimal_world(), project.path()))
            .unwrap_err();
        assert!(error.to_string().contains(expected), "{path}: {error}");
    }
}
