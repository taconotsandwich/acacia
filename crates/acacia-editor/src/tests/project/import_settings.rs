fn importer_setting_rows(state: &EditorState, asset_id: &str) -> Vec<InspectorField> {
    state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.id == asset_id)
        .expect("asset is present")
        .inspector_fields
        .iter()
        .filter(|field| field.group == "Import" && field.editable)
        .cloned()
        .collect()
}

fn importer_setting_leaf_count(setting_type: &acacia_asset::ImporterSettingType) -> usize {
    match setting_type {
        acacia_asset::ImporterSettingType::Object { fields } => fields
            .values()
            .map(importer_setting_leaf_count)
            .sum(),
        _ => 1,
    }
}

fn import_generation_count(project_dir: &Path) -> usize {
    std::fs::read_dir(project_dir.join(".acacia/imports/generations"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|file_type| file_type.is_dir()))
        .count()
}

fn current_import_generation(project_dir: &Path) -> acacia_asset::Sha256Digest {
    acacia_asset::ProjectImportStore::open(project_dir)
        .unwrap()
        .generation_sha256()
        .expect("project has a committed import generation")
        .clone()
}

fn current_importer_settings(
    project_dir: &Path,
    asset_id: &str,
) -> acacia_asset::ImporterSettings {
    let store = acacia_asset::ProjectImportStore::open(project_dir).unwrap();
    store
        .registry()
        .lookup(asset_id.parse::<AssetId>().unwrap())
        .expect("asset is registered")
        .importer()
        .expect("asset has an importer binding")
        .settings()
        .clone()
}

fn current_import_action(
    project_dir: &Path,
    asset_id: &str,
) -> acacia_asset::ImportActionIdentity {
    let store = acacia_asset::ProjectImportStore::open(project_dir).unwrap();
    store
        .manifest(&ImportTarget::default())
        .expect("default-target manifest exists")
        .record_for_output(asset_id.parse::<AssetId>().unwrap())
        .expect("asset has an import record")
        .action
        .clone()
}

#[test]
fn image_import_settings_render_complete_catalog_defaults() {
    let (temp, state, service, asset_id, _source_file) =
        project_with_source("sprites/settings.png", b"png");
    let project_dir = temp.path().join("sample-project");
    let rows = importer_setting_rows(&state, &asset_id);
    let store = acacia_asset::ProjectImportStore::open(&project_dir).unwrap();
    let entry = store
        .registry()
        .lookup(asset_id.parse::<AssetId>().unwrap())
        .unwrap();
    let binding = entry.importer().unwrap();
    let catalog = service.catalog_snapshot().unwrap();
    let catalog_entry = catalog
        .importers()
        .iter()
        .find(|entry| entry.metadata().id == binding.importer_id())
        .unwrap();
    let expected_row_count = catalog_entry
        .settings_schema()
        .fields()
        .values()
        .map(|field| importer_setting_leaf_count(field.setting_type()))
        .sum::<usize>();

    assert_eq!(rows.len(), expected_row_count);
    let max_size = rows
        .iter()
        .find(|field| field.field_key == "/texture/max_size")
        .expect("image max-size setting is rendered");
    assert_eq!(max_size.name, "Texture / Max Size");
    assert_eq!(max_size.value, "4096");
    assert_eq!(max_size.editor_kind, "int");

    let snapshot = state.snapshot();
    let fields = &snapshot
        .assets
        .iter()
        .find(|asset| asset.id == asset_id)
        .unwrap()
        .inspector_fields;
    let state_index = fields
        .iter()
        .position(|field| field.group == "Import" && field.name == "State")
        .unwrap();
    assert!(fields[state_index + 1].field_key.starts_with('/'));
}

#[test]
fn importer_setting_edit_preserves_settings_and_publishes_one_generation() {
    let (temp, mut state, service, asset_id, source_file) =
        project_with_source("sprites/settings-edit.png", b"png");
    let project_dir = temp.path().join("sample-project");
    import_project_asset(
        &service,
        &mut state,
        "assets/sprites/settings-edit.png",
        false,
    )
    .unwrap();

    let before_generation = current_import_generation(&project_dir);
    let before_generation_count = import_generation_count(&project_dir);
    let before_settings = current_importer_settings(&project_dir, &asset_id);
    let before_action = current_import_action(&project_dir, &asset_id);

    let operation = set_project_asset_field_journaled(
        &service,
        &mut state,
        &asset_id,
        "/texture/max_size",
        "1024",
    )
    .unwrap();

    let after_generation = current_import_generation(&project_dir);
    let after_settings = current_importer_settings(&project_dir, &asset_id);
    let after_action = current_import_action(&project_dir, &asset_id);
    let mut expected_values = before_settings.values().clone();
    *expected_values
        .get_mut("texture")
        .and_then(acacia_asset::ImporterSettingValue::as_table_mut)
        .and_then(|texture| texture.get_mut("max_size"))
        .expect("image settings contain texture.max_size") =
        acacia_asset::ImporterSettingValue::Integer(1024);
    let expected_settings = acacia_asset::ImporterSettings::new(expected_values).unwrap();

    assert_ne!(before_generation, after_generation);
    assert_eq!(operation.before_generation_sha256, before_generation);
    assert_eq!(operation.after_generation_sha256, after_generation);
    assert_eq!(
        import_generation_count(&project_dir),
        before_generation_count + 1
    );
    assert_eq!(after_settings, expected_settings);
    assert_eq!(after_action.settings(), &after_settings);
    assert_ne!(before_action.sha256(), after_action.sha256());
    assert_eq!(
        importer_setting_rows(&state, &asset_id)
            .iter()
            .find(|field| field.field_key == "/texture/max_size")
            .unwrap()
            .value,
        "1024"
    );

    std::fs::write(source_file, b"invalid image after committed edit").unwrap();
    operation.undo(&service).unwrap();
    assert_eq!(
        current_import_generation(&project_dir),
        operation.before_generation_sha256
    );
    operation.redo(&service).unwrap();
    assert_eq!(
        current_import_generation(&project_dir),
        operation.after_generation_sha256
    );
    assert_eq!(
        import_generation_count(&project_dir),
        before_generation_count + 1
    );
}

#[test]
fn invalid_importer_setting_edits_leave_generation_unchanged() {
    let (temp, mut state, service, asset_id, _source_file) =
        project_with_source("sprites/settings-invalid.png", b"png");
    let project_dir = temp.path().join("sample-project");
    let before_generation = current_import_generation(&project_dir);
    let before_settings = current_importer_settings(&project_dir, &asset_id);

    for (pointer, value) in [
        ("/texture/max_size", "0"),
        ("/asset_kind", "unsupported"),
        ("/sprite/frames", "[invalid"),
        ("/texture/~2invalid", "1"),
    ] {
        assert!(set_project_asset_field_journaled(
            &service,
            &mut state,
            &asset_id,
            pointer,
            value,
        )
        .is_err());
        assert_eq!(
            current_import_generation(&project_dir),
            before_generation,
            "{pointer}"
        );
        assert_eq!(
            current_importer_settings(&project_dir, &asset_id),
            before_settings,
            "{pointer}"
        );
    }
}

#[test]
fn stale_importer_setting_history_does_not_replace_a_newer_generation() {
    let (temp, mut state, service, asset_id, _source_file) =
        project_with_source("sprites/settings-history.png", b"png");
    let project_dir = temp.path().join("sample-project");
    let first = set_project_asset_field_journaled(
        &service,
        &mut state,
        &asset_id,
        "/texture/max_size",
        "1024",
    )
    .unwrap();
    let second = set_project_asset_field_journaled(
        &service,
        &mut state,
        &asset_id,
        "/texture/max_size",
        "512",
    )
    .unwrap();
    let current_generation = current_import_generation(&project_dir);
    let current_settings = current_importer_settings(&project_dir, &asset_id);

    assert_eq!(current_generation, second.after_generation_sha256);
    assert!(first.undo(&service).is_err());
    assert_eq!(
        current_import_generation(&project_dir),
        current_generation
    );
    assert_eq!(
        current_importer_settings(&project_dir, &asset_id),
        current_settings
    );
}

#[cfg(feature = "editor-package-acacia-import-aseprite")]
#[test]
fn aseprite_catalog_renders_all_authoritative_settings() {
    let (_temp, state, _service, asset_id, _source_file) =
        project_with_aseprite_source(b"invalid-aseprite");
    let rows = importer_setting_rows(&state, &asset_id);

    assert_eq!(
        rows.iter()
            .map(|field| field.field_key.as_str())
            .collect::<Vec<_>>(),
        [
            "/atlas_padding",
            "/color_space",
            "/filter",
            "/generate_mips",
            "/pixels_per_unit",
            "/premultiply",
            "/wrap",
        ]
    );
    assert_eq!(
        rows.iter()
            .find(|field| field.field_key == "/atlas_padding")
            .unwrap()
            .value,
        "1"
    );
}

#[cfg(feature = "editor-package-acacia-import-aseprite")]
#[test]
fn failed_aseprite_setting_import_keeps_exact_base_generation() {
    let (temp, mut state, service, asset_id, _source_file) =
        project_with_aseprite_source(b"invalid-aseprite");
    let project_dir = temp.path().join("sample-project");
    let before_generation = current_import_generation(&project_dir);
    let before_generation_count = import_generation_count(&project_dir);
    let before_settings = current_importer_settings(&project_dir, &asset_id);

    assert!(set_project_asset_field_journaled(
        &service,
        &mut state,
        &asset_id,
        "/atlas_padding",
        "4",
    )
    .is_err());
    assert_eq!(
        current_import_generation(&project_dir),
        before_generation
    );
    assert_eq!(
        current_importer_settings(&project_dir, &asset_id),
        before_settings
    );
    assert_eq!(
        import_generation_count(&project_dir),
        before_generation_count
    );
}
