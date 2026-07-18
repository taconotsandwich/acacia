#[test]
fn set_asset_field_rejects_non_material_asset() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
    std::fs::write(
        project_dir.join("assets/custom/player.node_asset"),
        "node_asset",
    )
    .unwrap();
    register_project_asset(&mut state, "assets/custom/player.node_asset").unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.node_asset")
        .unwrap()
        .id
        .clone();

    let err = set_project_asset_field_journaled(&mut state, &asset_id, "base_color", "1, 1, 1, 1")
        .unwrap_err();
    assert!(matches!(err, EditorProjectError::NotEditableMaterial(_)));
}

// ---- Data-asset (.acaciadata) typed inspector + editing ----

/// A data manifest fixture covering scalar, enum, array, and asset-ref data
/// fields. The short type name (`WeaponStatsData`) is what the file's `type`
/// header carries. `icon` is a typed `AssetRef<TextureAsset>` emitted with
/// the canonical `Texture` catalog key.
const DATA_MANIFEST_FIXTURE: &str = r#"{
    "schemaVersion": 1,
    "types": [
        {
            "fullName": "Game.Scripts.WeaponStatsData",
            "name": "WeaponStatsData",
            "typeId": 12237972924346918120,
            "fields": [
                { "name": "kind", "tomlKey": "kind", "type": { "kind": "string" } },
                { "name": "level", "tomlKey": "level", "type": { "kind": "i32" } },
                { "name": "power", "tomlKey": "power", "type": { "kind": "i32" } },
                {
                    "name": "icon",
                    "tomlKey": "icon",
                    "type": {
                        "kind": "assetRef",
                        "asset_type": {
                            "id": "ca8a3842-6b76-5869-93c2-15a943395265",
                            "key": "Texture"
                        }
                    }
                }
            ]
        },
        {
            "fullName": "Game.Scripts.DialogData",
            "name": "DialogData",
            "typeId": 14433825520200229556,
            "fields": [
                { "name": "kind", "tomlKey": "kind", "type": { "kind": "string" } },
                {
                    "name": "lines",
                    "tomlKey": "lines",
                    "type": { "kind": "array", "element": { "kind": "string" } }
                }
            ]
        }
    ]
}"#;

/// Write the data manifest fixture into the project's scripts-native output so
/// `load_data_asset_manifest` finds it. Pass `None` to skip writing (simulates
/// a never-built project).
fn write_data_manifest(project_dir: &Path, json: Option<&str>) {
    let out_dir = project_dir.join(EDITOR_SCRIPT_OUTPUT_DIR);
    std::fs::create_dir_all(&out_dir).unwrap();
    if let Some(json) = json {
        std::fs::write(out_dir.join(crate::data_fields::DATA_MANIFEST_FILE), json).unwrap();
    }
}

/// Create a project, write the data manifest fixture (unless `manifest` is
/// `None`), and register a `.acaciadata` data file with the given `type` header
/// and body. Returns the project dir, state, asset id, and the source file path.
fn project_with_data_asset(
    manifest: Option<&str>,
    rel: &str,
    contents: &str,
) -> (tempfile::TempDir, EditorState, String, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();
    write_data_manifest(&project_dir, manifest);

    let abs = project_dir.join(rel);
    std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
    std::fs::write(&abs, contents).unwrap();
    register_project_asset(&mut state, rel).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == rel)
        .unwrap()
        .id
        .clone();
    (temp, state, asset_id, abs)
}

fn inspector_rows_for(state: &EditorState, asset_id: &str) -> Vec<InspectorField> {
    asset_entry_for(state, asset_id).inspector_fields
}

fn asset_entry_for(state: &EditorState, asset_id: &str) -> crate::state::AssetEntry {
    state
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.id == asset_id)
        .unwrap()
}

#[test]
fn data_kind_label_collapses_self_typed_registry_kind() {
    // Game data assets register under their concrete type name; the label
    // must not repeat it ("WeaponStatsData (WeaponStatsData)").
    assert_eq!(
        data_kind_label("WeaponStatsData", Some("WeaponStatsData")),
        "WeaponStatsData (Data)"
    );
    assert_eq!(
        data_kind_label("Data", Some("WeaponStatsData")),
        "WeaponStatsData (Data)"
    );
    assert_eq!(data_kind_label("Texture", None), "Texture");
}

#[test]
fn data_asset_entry_surfaces_data_type_name_and_kind_label() {
    let (_temp, state, asset_id, _file) = project_with_data_asset(
        Some(DATA_MANIFEST_FIXTURE),
        "assets/data/sword.acaciadata",
        "type = \"WeaponStatsData\"\n\nkind = \"sword\"\nlevel = 3\npower = 7\n",
    );
    // The entry carries the data type's short name for the shell's header, and
    // the read-only Kind meta row reads "WeaponStatsData (Data)" so the asset
    // shows as its concrete ScriptableObject-style type rather than bare "Data".
    let entry = asset_entry_for(&state, &asset_id);
    assert_eq!(entry.data_type_name.as_deref(), Some("WeaponStatsData"));
    assert_eq!(entry.kind, "Data");
    let kind_row = entry
        .inspector_fields
        .iter()
        .find(|f| f.group == "Asset" && f.name == "Kind")
        .unwrap();
    assert_eq!(kind_row.value, "WeaponStatsData (Data)");
}

#[test]
fn non_data_asset_entry_has_no_data_type_and_plain_kind_label() {
    let (_temp, state, asset_id, _file) = project_with_data_asset(
        Some(DATA_MANIFEST_FIXTURE),
        // A `.acacia` node file is not a data asset: no data type, plain kind.
        "assets/worlds/level.acacia",
        "[node]\nname = \"Level\"\n",
    );
    let entry = asset_entry_for(&state, &asset_id);
    assert_eq!(entry.data_type_name, None);
    let kind_row = entry
        .inspector_fields
        .iter()
        .find(|f| f.group == "Asset" && f.name == "Kind")
        .unwrap();
    assert_eq!(kind_row.value, entry.kind);
}

#[test]
fn data_asset_exposes_editable_typed_section() {
    let (_temp, state, asset_id, _file) = project_with_data_asset(
        Some(DATA_MANIFEST_FIXTURE),
        "assets/data/sword.acaciadata",
        "type = \"WeaponStatsData\"\n\nkind = \"sword\"\nlevel = 3\npower = 7\n",
    );
    let rows = inspector_rows_for(&state, &asset_id);
    let data_rows = rows
        .iter()
        .filter(|field| field.group == "WeaponStatsData")
        .collect::<Vec<_>>();
    // One row per schema field (3 scalars + the `icon` asset ref), all
    // editable, grouped under the type name (NOT "Asset", which the shell
    // auto-promotes).
    assert_eq!(data_rows.len(), 4);
    assert!(data_rows.iter().all(|field| field.editable));
    assert!(data_rows.iter().all(|field| field.group != "Asset"));

    let kind = data_rows.iter().find(|f| f.field_key == "kind").unwrap();
    assert_eq!(kind.editor_kind, "text");
    assert_eq!(kind.value, "sword");
    let level = data_rows.iter().find(|f| f.field_key == "level").unwrap();
    assert_eq!(level.value, "3");
    let icon = data_rows.iter().find(|f| f.field_key == "icon").unwrap();
    assert_eq!(icon.editor_kind, "asset");
}

#[test]
fn data_asset_missing_field_renders_empty_default() {
    let (_temp, state, asset_id, _file) = project_with_data_asset(
        Some(DATA_MANIFEST_FIXTURE),
        "assets/data/bare.acaciadata",
        // Only `kind` is set; `level`/`power` are absent from the file.
        "type = \"WeaponStatsData\"\n\nkind = \"club\"\n",
    );
    let rows = inspector_rows_for(&state, &asset_id);
    let power = rows.iter().find(|f| f.field_key == "power").unwrap();
    // A scalar field absent from the file renders an empty editable value.
    assert_eq!(power.value, "");
    assert!(power.editable);
}

#[test]
fn data_asset_array_field_is_read_only() {
    let (_temp, state, asset_id, _file) = project_with_data_asset(
        Some(DATA_MANIFEST_FIXTURE),
        "assets/data/intro.acaciadata",
        "type = \"DialogData\"\n\nkind = \"intro\"\nlines = [\"hi\", \"bye\"]\n",
    );
    let rows = inspector_rows_for(&state, &asset_id);
    let lines = rows.iter().find(|f| f.field_key == "lines").unwrap();
    // Arrays fall back to a read-only row showing the formatted value.
    assert!(!lines.editable);
    assert_eq!(lines.editor_kind, "none");
}

#[test]
fn data_asset_without_manifest_shows_build_hint() {
    let (_temp, state, asset_id, _file) = project_with_data_asset(
        None,
        "assets/data/sword.acaciadata",
        "type = \"WeaponStatsData\"\n\nkind = \"sword\"\nlevel = 3\n",
    );
    let rows = inspector_rows_for(&state, &asset_id);
    let hint = rows.iter().find(|f| f.group == DATA_HINT_GROUP).unwrap();
    assert!(!hint.editable);
    assert!(hint.value.contains("Build Scripts"));
    // No editable typed rows when the schema was never built.
    assert!(!rows.iter().any(|f| f.group == "WeaponStatsData"));
}

#[test]
fn data_asset_unknown_type_shows_unknown_hint() {
    let (_temp, state, asset_id, _file) = project_with_data_asset(
        Some(DATA_MANIFEST_FIXTURE),
        "assets/data/mystery.acaciadata",
        "type = \"ArmorStatsData\"\n\nkind = \"plate\"\n",
    );
    let rows = inspector_rows_for(&state, &asset_id);
    let hint = rows.iter().find(|f| f.group == DATA_HINT_GROUP).unwrap();
    assert!(hint.value.contains("Unknown data type 'ArmorStatsData'"));
}

#[test]
fn data_asset_engine_type_shows_engine_hint_not_build_prompt() {
    // An engine-defined data type (Acacia.Engine namespace) is never harvested
    // into the project's script manifest, so the "Build Scripts" advice would
    // never clear. It must show the engine-type hint instead, even when scripts
    // HAVE been built (a non-empty manifest that simply does not list it).
    let (_temp, state, asset_id, _file) = project_with_data_asset(
        Some(DATA_MANIFEST_FIXTURE),
        "assets/data/input.acaciadata",
        "type = \"Acacia.Engine.InputSettings\"\n",
    );
    let rows = inspector_rows_for(&state, &asset_id);
    let hint = rows.iter().find(|f| f.group == DATA_HINT_GROUP).unwrap();
    assert!(
        hint.value.contains("engine-defined data type"),
        "engine type hint, got: {}",
        hint.value
    );
    // The misleading script-build prompt must NOT appear for an engine type.
    assert!(!hint.value.contains("Build Scripts"));
}

#[test]
fn data_asset_engine_type_skips_build_prompt_even_with_empty_manifest() {
    // The engine-type hint wins regardless of whether scripts were ever built:
    // a build can never resolve an engine type, so it must not be advertised.
    let (_temp, state, asset_id, _file) = project_with_data_asset(
        None,
        "assets/data/physics.acaciadata",
        "type = \"Acacia.Engine.Physics2DSettings\"\n",
    );
    let rows = inspector_rows_for(&state, &asset_id);
    let hint = rows.iter().find(|f| f.group == DATA_HINT_GROUP).unwrap();
    assert!(hint.value.contains("engine-defined data type"));
    assert!(!hint.value.contains("Build Scripts"));
}

#[test]
fn renderer_asset_uses_builtin_engine_schema_without_script_manifest() {
    let (_temp, state, asset_id, _file) = project_with_data_asset(
        None,
        "assets/rendering/default_renderer.acaciadata",
        "type = \"AcaciaRenderer3DAsset\"\nrendering_path = 2\nrender_scale = 1.0\nsample_count = 1\nfeature_assets = []\n",
    );
    let rows = inspector_rows_for(&state, &asset_id);

    assert!(rows
        .iter()
        .any(|field| field.group == "AcaciaRenderer3DAsset"
            && field.name == "rendering_path"
            && field.editable));
    assert!(rows
        .iter()
        .any(|field| field.group == "AcaciaRenderer3DAsset"
            && field.name == "feature_assets"
            && !field.editable));
    assert!(!rows
        .iter()
        .any(|field| field.value.contains("Build Scripts")));
    assert!(!rows
        .iter()
        .any(|field| field.value.contains("Unknown data type")));
}

#[test]
fn renderer_feature_asset_uses_builtin_engine_schema_without_script_manifest() {
    let (_temp, state, asset_id, _file) = project_with_data_asset(
        None,
        "assets/rendering/features/bloom.acaciadata",
        "type = \"AcaciaBloomFeature\"\norder = 7\nthreshold = 1.0\nintensity = 0.8\nscatter = 0.7\nmax_iterations = 6\n",
    );
    let rows = inspector_rows_for(&state, &asset_id);

    assert!(rows.iter().any(|field| field.group == "AcaciaBloomFeature"
        && field.name == "enabled"
        && field.editable));
    assert!(rows.iter().any(|field| field.group == "AcaciaBloomFeature"
        && field.name == "threshold"
        && field.editable));
    assert!(!rows
        .iter()
        .any(|field| field.value.contains("Build Scripts")));
    assert!(!rows
        .iter()
        .any(|field| field.value.contains("Unknown data type")));
}

#[test]
fn renderer_feature_builtin_schema_field_is_editable() {
    let (_temp, mut state, asset_id, source_file) = project_with_data_asset(
        None,
        "assets/rendering/features/bloom.acaciadata",
        "type = \"AcaciaBloomFeature\"\norder = 7\nthreshold = 1.0\nintensity = 0.8\nscatter = 0.7\nmax_iterations = 6\n",
    );

    set_project_asset_field_journaled(&mut state, &asset_id, "threshold", "1.5").unwrap();
    let text = std::fs::read_to_string(source_file).unwrap();
    assert!(text.contains("threshold = 1.5"));
}

#[test]
fn set_data_field_rewrites_file_and_journals_undo_bytes() {
    let (_temp, mut state, asset_id, source_file) = project_with_data_asset(
        Some(DATA_MANIFEST_FIXTURE),
        "assets/data/sword.acaciadata",
        "type = \"WeaponStatsData\"\n\nkind = \"sword\"\nlevel = 3\npower = 7\n",
    );
    let before = std::fs::read_to_string(&source_file).unwrap();

    let op = set_project_asset_field_journaled(&mut state, &asset_id, "level", "9").unwrap();
    assert!(op.has_effect());

    let after = std::fs::read_to_string(&source_file).unwrap();
    // The edited key is rewritten; the type header and untouched keys survive.
    assert!(after.contains("level = 9"));
    assert!(after.contains("type = \"WeaponStatsData\""));
    assert!(after.contains("power = 7"));

    // Undo restores the original bytes exactly.
    op.undo().unwrap();
    assert_eq!(std::fs::read_to_string(&source_file).unwrap(), before);
    // Redo reapplies the edit.
    op.redo().unwrap();
    assert!(std::fs::read_to_string(&source_file)
        .unwrap()
        .contains("level = 9"));
}

#[test]
fn set_data_field_can_set_absent_key() {
    let (_temp, mut state, asset_id, source_file) = project_with_data_asset(
        Some(DATA_MANIFEST_FIXTURE),
        "assets/data/sword.acaciadata",
        "type = \"WeaponStatsData\"\n\nkind = \"sword\"\n",
    );
    assert!(!std::fs::read_to_string(&source_file)
        .unwrap()
        .contains("power"));

    set_project_asset_field_journaled(&mut state, &asset_id, "power", "5").unwrap();
    assert!(std::fs::read_to_string(&source_file)
        .unwrap()
        .contains("power = 5"));
}

#[test]
fn set_data_field_rejects_unparseable_value() {
    let (_temp, mut state, asset_id, _file) = project_with_data_asset(
        Some(DATA_MANIFEST_FIXTURE),
        "assets/data/sword.acaciadata",
        "type = \"WeaponStatsData\"\n\nlevel = 1\n",
    );
    let err = set_project_asset_field_journaled(&mut state, &asset_id, "level", "not-an-int")
        .unwrap_err();
    assert!(matches!(
        err,
        EditorProjectError::InvalidDataFieldValue { .. }
    ));
}

#[test]
fn set_data_field_rejects_unknown_field() {
    let (_temp, mut state, asset_id, _file) = project_with_data_asset(
        Some(DATA_MANIFEST_FIXTURE),
        "assets/data/sword.acaciadata",
        "type = \"WeaponStatsData\"\n\nlevel = 1\n",
    );
    let err = set_project_asset_field_journaled(&mut state, &asset_id, "bogus", "1").unwrap_err();
    assert!(matches!(err, EditorProjectError::UnknownDataField { .. }));
}

#[test]
fn set_data_field_rejects_array_field() {
    let (_temp, mut state, asset_id, _file) = project_with_data_asset(
        Some(DATA_MANIFEST_FIXTURE),
        "assets/data/intro.acaciadata",
        "type = \"DialogData\"\n\nlines = [\"hi\"]\n",
    );
    let err =
        set_project_asset_field_journaled(&mut state, &asset_id, "lines", "a, b").unwrap_err();
    assert!(matches!(
        err,
        EditorProjectError::InvalidDataFieldValue { .. }
    ));
}

#[test]
fn set_data_asset_ref_field_stores_uuid() {
    let (_temp, mut state, asset_id, source_file) = project_with_data_asset(
        Some(DATA_MANIFEST_FIXTURE),
        "assets/data/sword.acaciadata",
        "type = \"WeaponStatsData\"\n\nkind = \"sword\"\n",
    );
    // A picked reference stores the asset's UUID string verbatim.
    set_project_asset_field_journaled(
        &mut state,
        &asset_id,
        "icon",
        "11111111-2222-3333-4444-555555555555",
    )
    .unwrap();
    assert!(std::fs::read_to_string(&source_file)
        .unwrap()
        .contains("icon = \"11111111-2222-3333-4444-555555555555\""));
}

#[test]
fn clearing_data_asset_ref_field_removes_key() {
    let (_temp, mut state, asset_id, source_file) = project_with_data_asset(
        Some(DATA_MANIFEST_FIXTURE),
        "assets/data/sword.acaciadata",
        "type = \"WeaponStatsData\"\n\nicon = \"11111111-2222-3333-4444-555555555555\"\n",
    );
    // An empty committed value unsets the reference: the key is removed from
    // the document rather than persisting as an empty string.
    set_project_asset_field_journaled(&mut state, &asset_id, "icon", "").unwrap();
    let after = std::fs::read_to_string(&source_file).unwrap();
    assert!(
        !after.contains("icon"),
        "icon key should be removed, got: {after}"
    );
}

#[test]
fn data_asset_ref_inspector_row_is_asset_kind_with_asset_type() {
    let (_temp, state, asset_id, _file) = project_with_data_asset(
        Some(DATA_MANIFEST_FIXTURE),
        "assets/data/sword.acaciadata",
        "type = \"WeaponStatsData\"\n\nicon = \"11111111-2222-3333-4444-555555555555\"\n",
    );
    let rows = inspector_rows_for(&state, &asset_id);
    let icon = rows
        .iter()
        .find(|f| f.group == "WeaponStatsData" && f.name == "icon")
        .unwrap();
    // The AssetRef row drives the reference picker: "asset" editor kind, and
    // the descriptor key so the picker filters by asset kind.
    assert_eq!(icon.editor_kind, "asset");
    assert_eq!(icon.asset_type.as_deref(), Some("Texture"));
    assert_eq!(icon.value, "11111111-2222-3333-4444-555555555555");
}

#[test]
fn absent_data_asset_ref_field_displays_empty_without_error() {
    let (_temp, state, asset_id, _file) = project_with_data_asset(
        Some(DATA_MANIFEST_FIXTURE),
        // No `icon` key in the file: the row must still render, with an empty
        // value (an unset reference), not an error.
        "assets/data/sword.acaciadata",
        "type = \"WeaponStatsData\"\n\nkind = \"sword\"\n",
    );
    let rows = inspector_rows_for(&state, &asset_id);
    let icon = rows
        .iter()
        .find(|f| f.group == "WeaponStatsData" && f.name == "icon")
        .unwrap();
    assert_eq!(icon.editor_kind, "asset");
    assert_eq!(icon.value, "");
    assert_eq!(icon.asset_type.as_deref(), Some("Texture"));
}

#[test]
fn data_asset_with_unbuilt_schema_is_not_editable() {
    let (_temp, mut state, asset_id, _file) = project_with_data_asset(
        None,
        "assets/data/sword.acaciadata",
        "type = \"WeaponStatsData\"\n\nlevel = 1\n",
    );
    let err = set_project_asset_field_journaled(&mut state, &asset_id, "level", "2").unwrap_err();
    assert!(matches!(err, EditorProjectError::NotEditableDataAsset(_)));
}

#[cfg(feature = "editor-package-acacia-render")]
#[test]
fn material_header_wins_over_data_dispatch() {
    // A `.acaciadata` whose header is a material variant is edited through the
    // material path even when a data manifest is present, and shows no data
    // rows. The data manifest here also (absurdly) lists the material type, to
    // prove the material guard fires before the manifest lookup.
    let manifest = r#"{
        "schemaVersion": 1,
        "types": [{
            "fullName": "X.acacia.material.unlit",
            "name": "acacia.material.unlit",
            "typeId": 1,
            "fields": [{ "name": "base_color", "tomlKey": "base_color", "type": { "kind": "string" } }]
        }]
    }"#;
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();
    write_data_manifest(&project_dir, Some(manifest));
    let (relative_path, asset_id) =
        create_material_asset(&mut state, "metal", [1.0, 1.0, 1.0, 1.0]).unwrap();
    let source_file = project_dir.join(&relative_path);
    let asset_id = asset_id.to_string();

    // Inspector: a "Material" section, no "acacia.material.unlit" data section.
    let rows = inspector_rows_for(&state, &asset_id);
    assert!(rows.iter().any(|f| f.group == "Material"));
    assert!(!rows.iter().any(|f| f.group == "acacia.material.unlit"));

    // Edit: routes through the material path (Color parsing), not data
    // (which would reject "1, 0, 0, 1" as a string-keyed write).
    set_project_asset_field_journaled(&mut state, &asset_id, "base_color", "1, 0, 0, 1").unwrap();
    assert!(std::fs::read_to_string(&source_file)
        .unwrap()
        .contains("base_color = [1.0, 0.0, 0.0, 1.0]"));
}

// ---- New Data Asset creation ----

/// A manifest exercising every default-bearing field kind the creation flow can
/// emit: scalars (string/int/float/bool), a fixed-arity vector, an enum, and an
/// array. The short name `LootData` is what the created file's header carries.
const CREATE_MANIFEST_FIXTURE: &str = r#"{
    "schemaVersion": 1,
    "types": [{
        "fullName": "Game.Scripts.LootData",
        "name": "LootData",
        "typeId": 99,
        "fields": [
            { "name": "label", "tomlKey": "label", "type": { "kind": "string" } },
            { "name": "value", "tomlKey": "value", "type": { "kind": "i32" } },
            { "name": "weight", "tomlKey": "weight", "type": { "kind": "f32" } },
            { "name": "unique", "tomlKey": "unique", "type": { "kind": "bool" } },
            { "name": "offset", "tomlKey": "offset", "type": { "kind": "vec3" } },
            { "name": "rarity", "tomlKey": "rarity", "type": { "kind": "enum", "variants": ["Common", "Rare", "Epic"] } },
            { "name": "tags", "tomlKey": "tags", "type": { "kind": "array", "element": { "kind": "string" } } }
        ]
    }]
}"#;

/// Create a project and write a data manifest fixture (or skip it for a
/// never-built project), returning the project dir and state ready for a create.
fn project_for_create(manifest: Option<&str>) -> (tempfile::TempDir, EditorState) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();
    write_data_manifest(&project_dir, manifest);
    // Refresh so the cached type-name list (used by the snapshot) is populated.
    refresh_project_assets(&mut state).unwrap();
    (temp, state)
}

