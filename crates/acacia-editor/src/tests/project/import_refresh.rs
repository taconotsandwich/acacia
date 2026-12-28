use super::*;

#[test]
fn opening_refreshes_an_old_ui_importer_without_changing_authored_source() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("old-ui-import");
    std::fs::create_dir_all(project.join("assets/ui")).unwrap();
    std::fs::write(
        project.join("acacia.toml"),
        "[engine.packages]\nenabled = [\"acacia-ui\"]\n",
    )
    .unwrap();
    let source = project.join("assets/ui/main.html");
    let markup = "<!DOCTYPE html><html><body><label>Hello</label></body></html>";
    std::fs::write(&source, markup).unwrap();
    let mut state = EditorState::default();
    open_project_into_state(&mut state, &project, None).unwrap();
    let target = acacia_asset::ImportTarget::default();
    let key = acacia_asset::AssetKey::project("assets/ui/main.html").unwrap();
    let mut write = acacia_asset::ProjectImportStore::begin_write(&project).unwrap();
    let mut record = write.manifest(&target).unwrap().get(&key).unwrap().clone();
    let current = record.action.clone();
    let mut stale = serde_json::to_value(&record.action).unwrap();
    stale["importer"]["algorithm_version"] = serde_json::json!("source-composition-1");
    stale["importer"]["action_variant"] = serde_json::json!("source-composition-1");
    record.action = serde_json::from_value(stale).unwrap();
    assert_ne!(record.action, current);
    write.manifest_mut(&target).upsert(record).unwrap();
    write.commit().unwrap();

    open_project_into_state(&mut state, &project, None).unwrap();
    let store = acacia_asset::ProjectImportStore::open(&project).unwrap();
    assert_eq!(store.manifest(&target).unwrap().get(&key).unwrap().action, current);
    assert_eq!(std::fs::read_to_string(source).unwrap(), markup);
    assert!(
        state
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("Refreshed 1 outdated asset import"))
    );
    let generation = store.generation_sha256().cloned();
    drop(store);
    let mut state = EditorState::default();
    open_project_into_state(&mut state, &project, None).unwrap();
    assert_eq!(
        acacia_asset::ProjectImportStore::open(&project)
            .unwrap()
            .generation_sha256(),
        generation.as_ref()
    );
    assert!(
        !state
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("outdated asset import"))
    );
}

#[test]
fn asset_registry_scan_skips_files_matched_by_acaciaignore() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("ignore-scan");
    std::fs::create_dir_all(project.join("assets/scripts/csharp")).unwrap();
    std::fs::create_dir_all(project.join("assets/scratch")).unwrap();
    std::fs::write(
        project.join("acacia.toml"),
        "[project]\nname = \"ignore-scan\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    std::fs::write(project.join(".acaciaignore"), "assets/scratch/\n").unwrap();
    std::fs::write(project.join("assets/scripts/csharp/Keep.cs"), "class Keep {}").unwrap();
    std::fs::write(project.join("assets/scratch/Drop.cs"), "class Drop {}").unwrap();

    let mut state = EditorState::default();
    let (_, service) = open_project_into_state(&mut state, &project, None).unwrap();
    let paths = |state: &EditorState| -> Vec<String> { state.assets().iter().map(|a| a.path.clone()).collect() };
    assert!(paths(&state).contains(&"assets/scripts/csharp/Keep.cs".to_string()));
    assert!(!paths(&state).contains(&"assets/scratch/Drop.cs".to_string()));

    // Newly ignored asset leaves the list on rescan; newly allowed asset joins it.
    std::fs::write(project.join(".acaciaignore"), "assets/scripts/csharp/Keep.cs\n").unwrap();
    rescan_project_assets(&service, &mut state, None).unwrap();
    assert!(!paths(&state).contains(&"assets/scripts/csharp/Keep.cs".to_string()));
    assert!(paths(&state).contains(&"assets/scratch/Drop.cs".to_string()));
}
