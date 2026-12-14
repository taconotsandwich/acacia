#[test]
fn rename_project_script_asset_renames_matching_csharp_class() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) =
        create_project_into_state(&mut state, &project_dir, Some("sample-2d-minimal".to_string()))
            .unwrap();
    enable_test_engine_package(&project_dir, "acacia-script-cs");
    create_project_script_asset(&service, &mut state, "PlayerController").unwrap();
    state.mark_scripts_saved();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/scripts/csharp/PlayerController.cs")
        .unwrap()
        .id
        .clone();

    let operation =
        rename_project_asset_journaled(&service, &mut state, &asset_id, "HeroController.cs")
            .unwrap();

    let renamed_path = project_dir.join("assets/scripts/csharp/HeroController.cs");
    let renamed = std::fs::read_to_string(&renamed_path).unwrap();
    assert!(renamed.contains("class HeroController"));
    assert!(!renamed.contains("class PlayerController"));
    assert!(state.snapshot().are_scripts_dirty);
    assert!(state.snapshot().console_entries.iter().any(|entry| {
        entry.source == "scripting"
            && entry
                .message
                .contains("Renamed C# class PlayerController to HeroController")
    }));

    operation.undo(&service).unwrap();
    let restored_path = project_dir.join("assets/scripts/csharp/PlayerController.cs");
    let restored = std::fs::read_to_string(&restored_path).unwrap();
    assert!(restored.contains("class PlayerController"));
    assert!(!renamed_path.exists());

    operation.redo(&service).unwrap();
    let redone = std::fs::read_to_string(&renamed_path).unwrap();
    assert!(redone.contains("class HeroController"));
    assert!(!restored_path.exists());
}

#[test]
fn rename_project_script_asset_warns_when_class_rewrite_is_unsafe() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) =
        create_project_into_state(&mut state, &project_dir, Some("sample-2d-minimal".to_string()))
            .unwrap();
    std::fs::create_dir_all(project_dir.join("assets/scripts/csharp")).unwrap();
    std::fs::write(
        project_dir.join("assets/scripts/csharp/PlayerController.cs"),
        "public class DifferentName {}",
    )
    .unwrap();
    register_project_asset(&service, &mut state, "assets/scripts/csharp/PlayerController.cs").unwrap();
    state.mark_scripts_saved();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/scripts/csharp/PlayerController.cs")
        .unwrap()
        .id
        .clone();

    rename_project_asset_journaled(&service, &mut state, &asset_id, "HeroController.cs").unwrap();

    let renamed =
        std::fs::read_to_string(project_dir.join("assets/scripts/csharp/HeroController.cs")).unwrap();
    assert!(renamed.contains("class DifferentName"));
    assert!(state.snapshot().are_scripts_dirty);
    assert!(state.snapshot().console_entries.iter().any(|entry| {
        entry.source == "scripting" && entry.message.contains("left the C# class unchanged")
    }));
}

#[test]
fn rename_project_script_asset_skips_line_comments_when_scanning_class_uses() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) =
        create_project_into_state(&mut state, &project_dir, Some("sample-2d-minimal".to_string())).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/scripts/csharp")).unwrap();
    std::fs::write(
        project_dir.join("assets/scripts/csharp/PlayerController.cs"),
        "// PlayerController note\npublic class PlayerController {}\n",
    )
    .unwrap();
    register_project_asset(&service, &mut state, "assets/scripts/csharp/PlayerController.cs").unwrap();
    state.mark_scripts_saved();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/scripts/csharp/PlayerController.cs")
        .unwrap()
        .id
        .clone();

    rename_project_asset_journaled(&service, &mut state, &asset_id, "HeroController.cs").unwrap();

    let renamed = std::fs::read_to_string(project_dir.join("assets/scripts/csharp/HeroController.cs")).unwrap();
    assert!(renamed.contains("// PlayerController note"), "{renamed}");
    assert!(renamed.contains("public class HeroController"), "{renamed}");
    assert!(!renamed.contains("class PlayerController"), "{renamed}");
}
