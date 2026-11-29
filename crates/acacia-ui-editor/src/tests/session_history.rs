use crate::session::CssEditing;
use acacia_editor::session::{EditorCommandStatus, EditorSession};
fn enable_test_engine_package(project: &std::path::Path, package: &str) {
    let file = project.join("acacia.toml");
    let mut manifest = std::fs::read_to_string(&file)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .unwrap()
        .push(package);
    std::fs::write(file, manifest.to_string()).unwrap();
}
#[test]
fn asset_undo_returns_replay_metadata_for_document_reload() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    // An open resolves the project to its canonical directory, which on macOS
    // is not the symlinked temp path the test hands in, and the replay reports
    // paths under the resolved one.
    let project_dir = temp.path().canonicalize().unwrap().join("sample-project");
    let (mut service, _) = EditorSession::create_project(&project_dir, None).unwrap();
    enable_test_engine_package(&project_dir, "acacia-ui");
    service.reload_packages().unwrap();
    let css_file = project_dir.join("assets/ui/theme.css");
    std::fs::create_dir_all(css_file.parent().unwrap()).unwrap();
    std::fs::write(&css_file, ".panel { color: white; }\n").unwrap();
    service.refresh_assets();
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/ui/theme.css")
        .unwrap()
        .id
        .clone();

    let edited = service.set_css_stylesheet_field(&asset_id, "decl:0:0", "#aaa");
    assert_eq!(edited.status, EditorCommandStatus::Succeeded);

    let undone = service.undo();
    let replay = undone.history_replay.unwrap();
    assert_eq!(
        replay.label,
        format!("Edit CSS stylesheet {asset_id}.decl:0:0")
    );
    assert_eq!(replay.affected_asset_ids, vec![asset_id.parse().unwrap()]);
    assert!(replay.affected_paths.contains(&css_file));
    assert!(
        std::fs::read_to_string(&css_file)
            .unwrap()
            .contains("white")
    );

    let redone = service.redo();
    let redo_replay = redone.history_replay.unwrap();
    assert_eq!(redo_replay.transaction_id, replay.transaction_id);
    assert_eq!(redo_replay.affected_asset_ids, replay.affected_asset_ids);
    assert_eq!(redo_replay.affected_paths, replay.affected_paths);
    assert!(std::fs::read_to_string(&css_file).unwrap().contains("#aaa"));
}
