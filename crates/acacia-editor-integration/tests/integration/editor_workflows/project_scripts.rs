use super::*;

#[test]
fn project_script_attach_save_reopen_workflow() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    enable_test_engine_package(&project_dir, "acacia-script-cs");

    let (created, path) = session.create_script_asset("PlayerController");
    assert!(created.is_success());
    assert_eq!(path.as_deref(), Some("assets/scripts/csharp/PlayerController.cs"));
    write_behavior_manifest(&project_dir, "Game.PlayerController", "PlayerController");

    let (mut session, _) = EditorSession::open_project(&project_dir, None).unwrap();
    let root_id = session.snapshot().nodes[0].id.clone();

    session.select_node(&root_id);
    assert!(
        session
            .attach_script_to_selected_node("Game.PlayerController")
            .is_success()
    );
    session.save_world();

    let (reopened, _) = EditorSession::open_project(&project_dir, None).unwrap();
    let root = &reopened.snapshot().nodes[0];

    assert!(project_dir.join("assets/scripts/csharp/PlayerController.cs").exists());
    assert!(root.scripts.contains_key("Game.PlayerController"));
    assert!(
        reopened
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/scripts/csharp/PlayerController.cs")
    );
}
