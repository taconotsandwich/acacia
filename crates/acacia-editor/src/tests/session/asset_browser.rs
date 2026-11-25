use super::*;
use crate::session::AssetCreation;

#[test]
fn create_gesture_reveals_selects_and_preserves_the_previous_asset() {
    let temp = tempfile::tempdir().unwrap();
    let (mut session, _) =
        EditorSession::create_project(temp.path().join("project"), None).unwrap();
    enable_test_engine_package(&temp.path().join("project"), "acacia-script-cs");
    session.reload_package_refresh_state().unwrap();
    let first = session.create_and_select_asset(AssetCreation::Script);
    assert!(first.is_success(), "{first:?}");
    let snapshot = session.snapshot();
    assert_eq!(snapshot.asset_browser_folder, "scripts");
    let original = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .unwrap();
    let original_path = std::path::Path::new(&snapshot.project_path).join(&original.path);
    let original_bytes = std::fs::read(&original_path).unwrap();
    assert_eq!(snapshot.inspector_target_id, original.id);
    let second = session.create_and_select_asset(AssetCreation::Script);
    assert!(second.is_success(), "{second:?}");
    let after = session.snapshot();
    assert_ne!(after.selected_asset_id, original.id);
    assert_eq!(std::fs::read(&original_path).unwrap(), original_bytes);
    let selected = after
        .assets
        .iter()
        .find(|asset| asset.id == after.selected_asset_id)
        .unwrap();
    assert!(
        std::path::Path::new(&after.project_path)
            .join(&selected.path)
            .is_file()
    );
    assert!(second.refresh_hints.contains(&EditorRefreshHint::Inspector));
    assert!(second.refresh_hints.contains(&EditorRefreshHint::Assets));

    let failed = session.create_and_select_asset(AssetCreation::Data("MissingDataType"));
    assert!(!failed.is_success());
    let after_failure = session.snapshot();
    assert_eq!(after_failure.selected_asset_id, after.selected_asset_id);
    assert_eq!(
        after_failure.asset_browser_folder,
        after.asset_browser_folder
    );
}

#[test]
fn create_folder_gesture_uses_the_active_browser_folder() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    let (mut session, _) = EditorSession::create_project(&project, None).unwrap();
    session.set_asset_browser_folder("textures");
    let result = session.create_and_select_asset_folder();
    assert!(result.is_success(), "{result:?}");
    let folder = session.snapshot().asset_browser_folder;
    assert!(folder.starts_with("textures/"));
    assert!(project.join("assets").join(folder).is_dir());
}

#[test]
fn unavailable_asset_packages_leave_the_browser_and_assets_unchanged() {
    let mut session = EditorSession::new();
    session.set_asset_browser_folder("textures");
    let before = session.snapshot();
    let requests = [
        (
            cfg!(feature = "editor-package-acacia-graph"),
            AssetCreation::Graph("acacia.shader.template.unlit"),
        ),
        (
            cfg!(feature = "editor-package-acacia-ui"),
            AssetCreation::UiDocument,
        ),
        (
            cfg!(feature = "editor-package-acacia-animation3d"),
            AssetCreation::AnimationClip,
        ),
        // acacia-timeline-editor and acacia-tweening-editor register these
        // kinds, and these tests do not link them.
        (false, AssetCreation::Timeline),
        (false, AssetCreation::Tween),
    ];
    for (_, request) in requests.into_iter().filter(|(available, _)| !available) {
        let result = session.create_and_select_asset(request);
        assert!(!result.is_success(), "{result:?}");
        assert!(
            result
                .message
                .contains("This editor build does not include")
        );
        let after = session.snapshot();
        assert_eq!(after.assets, before.assets);
        assert_eq!(after.selected_asset_id, before.selected_asset_id);
        assert_eq!(after.asset_browser_folder, before.asset_browser_folder);
    }
}
