use super::*;

#[test]
fn opening_refreshes_an_old_ui_importer_without_changing_authored_source() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("old-ui-import");
    std::fs::create_dir_all(project.join("assets/ui")).unwrap();
    std::fs::write(
        acacia_project::manifest::find_project_manifest(std::path::Path::new(&project)).unwrap(),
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
        project.join("ignore-scan.acaprj"),
        "[project]\n[engine.packages]\nenabled = []\n",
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
    let keep_id = state
        .assets()
        .iter()
        .find(|a| a.path == "assets/scripts/csharp/Keep.cs")
        .expect("keep entry")
        .id
        .clone();
    std::fs::write(project.join(".acaciaignore"), "assets/scripts/csharp/Keep.cs\n").unwrap();
    rescan_project_assets(&service, &mut state, None).unwrap();
    assert!(!paths(&state).contains(&"assets/scripts/csharp/Keep.cs".to_string()));
    assert!(paths(&state).contains(&"assets/scratch/Drop.cs".to_string()));
    assert!(
        get_project_asset_by_path(&service, &state, "assets/scripts/csharp/Keep.cs")
            .unwrap()
            .is_none()
    );

    // Un-ignoring restores Keep.cs with the exact same id.
    std::fs::write(project.join(".acaciaignore"), "").unwrap();
    rescan_project_assets(&service, &mut state, None).unwrap();
    let restored = state
        .assets()
        .iter()
        .find(|a| a.path == "assets/scripts/csharp/Keep.cs")
        .expect("restored keep entry");
    assert_eq!(restored.id, keep_id);
}

#[test]
fn ignore_and_wildcard_preserve_ids_subassets_and_labels_across_reopen() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("ignore-preserve-ids");
    std::fs::create_dir_all(project.join("assets")).unwrap();
    std::fs::write(
        project.join("ignore-preserve.acaprj"),
        "[project]\n[engine.packages]\nenabled = [\"acacia-rendering2d\"]\n",
    )
    .unwrap();
    image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]))
        .save(project.join("assets/hero.png"))
        .expect("write png");
    std::fs::write(
        project.join("assets/buttons.spriteatlas"),
        "[[atlas.sources]]\npath = \"hero.png\"\n",
    )
    .unwrap();

    let mut state = EditorState::default();
    let (_, mut service) = open_project_into_state(&mut state, &project, None).unwrap();
    service.import_all().unwrap();
    rescan_project_assets(&service, &mut state, None).unwrap();

    // Record primary id, generated subasset id, and set labels on primary.
    let mut write = acacia_asset::ProjectImportStore::begin_write(&project).unwrap();
    let primary_id = write
        .registry()
        .lookup_by_path("assets/buttons.spriteatlas")
        .expect("primary entry")
        .id();
    let subasset_entry = write
        .registry()
        .all_entries()
        .iter()
        .find(|entry| entry.path().starts_with("assets/buttons.spriteatlas#"))
        .expect("spriteatlas import generates a subasset")
        .clone();
    let subasset_path = subasset_entry.path().to_owned();
    let subasset_id = subasset_entry.id();
    write
        .registry_mut()
        .replace_labels(primary_id, vec!["characters".to_string(), "hero".to_string()])
        .unwrap();
    write.commit().unwrap();
    rescan_project_assets(&service, &mut state, None).unwrap();

    for pattern in ["assets/buttons.spriteatlas\n", "*\n"] {
        std::fs::write(project.join(".acaciaignore"), pattern).unwrap();
        service.import_all().unwrap();
        rescan_project_assets(&service, &mut state, None).unwrap();
        assert!(
            state
                .assets()
                .iter()
                .all(|a| a.id != primary_id.to_string() && a.id != subasset_id.to_string()),
            "ignored asset and subasset must be hidden from editor list for pattern {pattern:?}"
        );

        // Close and reopen the project while still ignored.
        drop(state);
        drop(service);
        let mut reopened = EditorState::default();
        let (_, reopened_service) = open_project_into_state(&mut reopened, &project, None).unwrap();
        assert!(
            reopened
                .assets()
                .iter()
                .all(|a| a.id != primary_id.to_string() && a.id != subasset_id.to_string()),
            "ignored assets stay hidden across reopen"
        );

        // Un-ignore, import, rescan: both ids and labels must be preserved.
        std::fs::write(project.join(".acaciaignore"), "").unwrap();
        reopened_service.import_all().unwrap();
        rescan_project_assets(&reopened_service, &mut reopened, None).unwrap();

        let primary = reopened
            .assets()
            .iter()
            .find(|a| a.path == "assets/buttons.spriteatlas")
            .expect("primary restored");
        assert_eq!(primary.id, primary_id.to_string());
        assert_eq!(primary.labels, vec!["characters".to_string(), "hero".to_string()]);
        let subasset = reopened
            .assets()
            .iter()
            .find(|a| a.path == subasset_path)
            .expect("subasset restored");
        assert_eq!(subasset.id, subasset_id.to_string());

        state = reopened;
        service = reopened_service;
    }
}
