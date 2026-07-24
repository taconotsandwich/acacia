#[cfg(feature = "editor-package-acacia-render3d")]
#[test]
fn create_primitive_mesh_asset_writes_mesh_and_imports() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();

    let (relative_path, asset_id) =
        create_primitive_mesh_asset(&mut state, "cube", "Block").unwrap();

    assert_eq!(relative_path, "assets/meshes/Block.mesh");
    assert!(!std::fs::read(project_dir.join(&relative_path))
        .unwrap()
        .is_empty());
    assert!(state.snapshot().assets.iter().any(|asset| {
        asset.id == asset_id.to_string()
            && asset.path == relative_path
            && asset.kind == "Mesh"
            && asset.lifecycle_state == AssetLifecycleState::Imported
    }));
}

#[cfg(any(
    feature = "editor-package-acacia-animation",
    feature = "editor-package-acacia-render2d"
))]
#[test]
fn create_data_asset_writes_typed_defaults_and_imports() {
    let (temp, mut state) = project_for_create(Some(CREATE_MANIFEST_FIXTURE));
    let project_dir = temp.path().join("sample-project");

    let (relative_path, asset_id) = create_data_asset(&mut state, "LootData", "Sword").unwrap();
    assert_eq!(relative_path, "assets/data/Sword.acaciadata");

    let body = std::fs::read_to_string(project_dir.join(&relative_path)).unwrap();
    // The header is the short type name; one line per field with a zero default.
    assert!(body.starts_with("type = \"LootData\"\n"));
    assert!(body.contains("label = \"\""));
    assert!(body.contains("value = 0\n"));
    assert!(body.contains("weight = 0.0\n"));
    assert!(body.contains("unique = false\n"));
    assert!(body.contains("offset = [0.0, 0.0, 0.0]\n"));
    // Enum seeds the first variant; array seeds an empty list.
    assert!(body.contains("rarity = \"Common\""));
    assert!(body.contains("tags = []\n"));

    // The defaults are valid TOML and the type header round-trips back to the
    // same schema, so the new file is inspectable as an editable data asset.
    let table: acacia_binary::Table = toml::from_str(&body).unwrap();
    assert_eq!(
        table.get("type").and_then(acacia_binary::Value::as_str),
        Some("LootData")
    );
    let rows = inspector_rows_for(&state, &asset_id.to_string());
    assert!(rows
        .iter()
        .any(|f| f.group == "LootData" && f.field_key == "value"));
}

#[cfg(any(
    feature = "editor-package-acacia-animation",
    feature = "editor-package-acacia-render2d"
))]
#[test]
fn create_data_asset_accepts_fully_qualified_type_name() {
    let (_temp, mut state) = project_for_create(Some(CREATE_MANIFEST_FIXTURE));
    // The long name resolves to the same schema; the file header is still short.
    let (relative_path, _id) =
        create_data_asset(&mut state, "Game.Scripts.LootData", "Chest").unwrap();
    assert_eq!(relative_path, "assets/data/Chest.acaciadata");
}

#[test]
fn create_data_asset_rejects_unknown_type() {
    let (_temp, mut state) = project_for_create(Some(CREATE_MANIFEST_FIXTURE));
    let err = create_data_asset(&mut state, "ArmorData", "Plate").unwrap_err();
    assert!(matches!(err, EditorProjectError::UnknownDataType(_)));
}

#[test]
fn create_data_asset_rejects_when_no_manifest() {
    // A never-built project has no schema, so every type is unknown.
    let (_temp, mut state) = project_for_create(None);
    let err = create_data_asset(&mut state, "LootData", "Sword").unwrap_err();
    assert!(matches!(err, EditorProjectError::UnknownDataType(_)));
}

#[cfg(any(
    feature = "editor-package-acacia-animation",
    feature = "editor-package-acacia-render2d"
))]
#[test]
fn create_data_asset_rejects_name_collision() {
    let (_temp, mut state) = project_for_create(Some(CREATE_MANIFEST_FIXTURE));
    create_data_asset(&mut state, "LootData", "Sword").unwrap();
    // A second create at the same stem reports the existing path, matching the
    // material creation flow.
    let err = create_data_asset(&mut state, "LootData", "Sword").unwrap_err();
    assert!(matches!(err, EditorProjectError::AssetPathExists(_)));
}

#[test]
fn create_data_asset_rejects_invalid_name() {
    let (_temp, mut state) = project_for_create(Some(CREATE_MANIFEST_FIXTURE));
    let err = create_data_asset(&mut state, "LootData", "bad/name").unwrap_err();
    assert!(matches!(err, EditorProjectError::InvalidAssetName(_)));
}

#[test]
fn refresh_populates_cached_data_asset_type_names() {
    let (_temp, state) = project_for_create(Some(CREATE_MANIFEST_FIXTURE));
    assert_eq!(
        state.snapshot().data_asset_types,
        vec!["LootData".to_string()]
    );
}

#[cfg(any(
    feature = "editor-package-acacia-animation",
    feature = "editor-package-acacia-render2d"
))]
#[test]
fn empty_field_set_writes_header_only() {
    let manifest = r#"{
        "schemaVersion": 1,
        "types": [{ "fullName": "G.MarkerData", "name": "MarkerData", "typeId": 1, "fields": [] }]
    }"#;
    let (temp, mut state) = project_for_create(Some(manifest));
    let project_dir = temp.path().join("sample-project");
    let (relative_path, _id) = create_data_asset(&mut state, "MarkerData", "Spawn").unwrap();
    let body = std::fs::read_to_string(project_dir.join(&relative_path)).unwrap();
    assert_eq!(body, "type = \"MarkerData\"\n");
}

// ---- Import-settings sidecar editing (sprite/texture + audio) ----

/// Create a project plus a registered source asset at `assets/<rel>` with the
/// given placeholder bytes, returning the project dir, state, the asset id,
/// and the absolute source file path.
fn project_with_source(
    rel: &str,
    bytes: &[u8],
) -> (tempfile::TempDir, EditorState, String, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();
    // The default scaffold enables only `acacia-render3d`; a wav source needs
    // the audio package so the strict importer catalog owns the extension and
    // the edit path can reimport it.
    if rel.ends_with(".wav") {
        enable_test_engine_package(&project_dir, "acacia-audio");
    }
    let abs = project_dir.join("assets").join(rel);
    std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
    let source_bytes = match bytes {
        b"png" => valid_test_png_bytes(),
        b"wav" => valid_test_wav_bytes(),
        _ => bytes.to_vec(),
    };
    std::fs::write(&abs, source_bytes).unwrap();
    register_project_asset(&mut state, &format!("assets/{rel}")).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == format!("assets/{rel}"))
        .unwrap()
        .id
        .clone();
    (temp, state, asset_id, abs)
}

fn valid_test_png_bytes() -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(1, 1, image::Rgba([255, 255, 255, 255]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("encode test PNG");
    bytes.into_inner()
}

fn valid_test_wav_bytes() -> Vec<u8> {
    vec![
        b'R', b'I', b'F', b'F', 38, 0, 0, 0, b'W', b'A', b'V', b'E', b'f', b'm', b't', b' ', 16, 0,
        0, 0, 1, 0, 1, 0, 64, 31, 0, 0, 128, 62, 0, 0, 2, 0, 16, 0, b'd', b'a', b't', b'a', 2, 0,
        0, 0, 0, 0,
    ]
}

fn import_rows(state: &EditorState, asset_id: &str) -> Vec<InspectorField> {
    state
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.id == asset_id)
        .unwrap()
        .inspector_fields
        .into_iter()
        .filter(|field| field.group == "Import" && field.editable)
        .collect()
}

#[cfg(feature = "editor-package-acacia-video")]
#[test]
fn video_clip_asset_exposes_read_only_preview_metadata() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path();
    let source_dir = project_dir.join("assets/videos");
    std::fs::create_dir_all(&source_dir).unwrap();
    std::fs::write(source_dir.join("clip.gif"), tiny_gif_bytes()).unwrap();

    let fields = video_inspector_fields(project_dir, "assets/videos/clip.gif", "VideoClip");
    let row = |name: &str| {
        fields
            .iter()
            .find(|field| field.group == "Video Preview" && field.name == name)
            .unwrap_or_else(|| panic!("missing Video Preview/{name} row"))
    };

    assert_eq!(row("Status").value, "Ready");
    assert_eq!(row("Codec").value, "Gif");
    assert_eq!(row("Resolution").value, "4 x 4");
    assert_eq!(row("Frames").value, "2");
    assert_eq!(row("Audio").value, "No");
    assert!(fields.iter().all(|field| !field.editable));
}

#[test]
fn sprite_asset_exposes_editable_import_section() {
    let (_temp, state, asset_id, _file) = project_with_source("sprites/hero.png", b"png");
    let rows = import_rows(&state, &asset_id);
    // One editable row per sprite import descriptor.
    assert_eq!(
        rows.len(),
        crate::import_fields::sprite_import_fields().len()
    );
    // Section is "Import", NOT "Asset" (the shell auto-promotes "Asset").
    assert!(rows.iter().all(|field| field.group == "Import"));
    // With no sidecar, every effective value is the inherited default (empty).
    assert!(rows.iter().all(|field| field.value.is_empty()));
    let filter = rows.iter().find(|f| f.field_key == "filter").unwrap();
    assert_eq!(filter.editor_kind, "enum");
    assert!(filter
        .enum_variants
        .iter()
        .any(|variant| variant == "nearest"));
    // Max Size is an unsigned import field, so it renders through the
    // digit-only integer widget rather than the free-text field.
    let max_size = rows.iter().find(|f| f.field_key == "max_size").unwrap();
    assert_eq!(max_size.editor_kind, "int");
}

#[cfg(feature = "editor-package-acacia-audio")]
#[test]
fn audio_asset_exposes_editable_import_section() {
    let (_temp, state, asset_id, _file) = project_with_source("audio/music.wav", b"wav");
    let rows = import_rows(&state, &asset_id);
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|field| field.group == "Import"));
    let load_type = rows.iter().find(|f| f.field_key == "load_type").unwrap();
    assert_eq!(load_type.editor_kind, "enum");
    assert_eq!(
        load_type.enum_variants,
        vec!["buffer".to_string(), "streaming".to_string()]
    );
}

#[test]
fn import_section_shows_effective_value_from_existing_sidecar() {
    let (_temp, state, asset_id, source_file) = project_with_source("sprites/hero.png", b"png");
    // Author a sidecar with one explicit override and re-snapshot.
    std::fs::write(
        source_file.with_file_name("hero.png.spriteimport"),
        "[texture]\nmax_size = 2048\ncompression = \"bc7\"\n",
    )
    .unwrap();
    let mut state = state;
    // Re-load the registry so the inspector re-reads the sidecar.
    let project_dir = source_file.ancestors().nth(3).unwrap().to_path_buf();
    state.set_assets(load_asset_registry(&project_dir).unwrap());

    let rows = import_rows(&state, &asset_id);
    let max_size = rows.iter().find(|f| f.field_key == "max_size").unwrap();
    assert_eq!(max_size.value, "2048");
    let compression = rows.iter().find(|f| f.field_key == "compression").unwrap();
    assert_eq!(compression.value, "bc7");
    // Unset fields stay inherited (empty).
    let filter = rows.iter().find(|f| f.field_key == "filter").unwrap();
    assert!(filter.value.is_empty());
}

#[test]
fn edit_sprite_field_creates_sidecar_with_only_the_explicit_key() {
    let (_temp, mut state, asset_id, source_file) = project_with_source("sprites/hero.png", b"png");
    let sidecar = source_file.with_file_name("hero.png.spriteimport");
    assert!(!sidecar.exists());

    let op = set_project_asset_field_journaled(&mut state, &asset_id, "max_size", "1024").unwrap();
    assert!(op.has_effect());
    assert!(sidecar.exists());

    let written = std::fs::read_to_string(&sidecar).unwrap();
    assert!(written.contains("max_size = 1024"));
    assert!(written.contains("[texture]"));
    // Only the explicit key is pinned; nothing else is.
    assert!(!written.contains("filter"));
    assert!(!written.contains("[sprite]"));
    assert!(!written.contains("platform"));
}

#[test]
fn edit_sprite_field_updates_existing_sidecar_preserving_other_keys() {
    let (_temp, mut state, asset_id, source_file) = project_with_source("sprites/hero.png", b"png");
    let sidecar = source_file.with_file_name("hero.png.spriteimport");
    std::fs::write(
        &sidecar,
        "[texture]\ncompression = \"bc7\"\n\n[sprite]\nmode = \"single\"\n",
    )
    .unwrap();

    set_project_asset_field_journaled(&mut state, &asset_id, "max_size", "512").unwrap();

    let written = std::fs::read_to_string(&sidecar).unwrap();
    // The new key lands in [texture]; pre-existing keys survive.
    assert!(written.contains("max_size = 512"));
    assert!(written.contains("compression = \"bc7\""));
    assert!(written.contains("mode = \"single\""));
}

#[test]
fn edit_sprite_field_writes_into_the_sprite_table() {
    let (_temp, mut state, asset_id, source_file) = project_with_source("sprites/hero.png", b"png");
    let sidecar = source_file.with_file_name("hero.png.spriteimport");

    set_project_asset_field_journaled(&mut state, &asset_id, "pixels_per_unit", "32").unwrap();

    let parsed: SpriteImportSettings =
        toml::from_str(&std::fs::read_to_string(&sidecar).unwrap()).unwrap();
    assert_eq!(parsed.sprite.pixels_per_unit, Some(32.0));
    assert!(parsed.texture.is_empty());
}

#[cfg(feature = "editor-package-acacia-audio")]
#[test]
fn edit_audio_field_creates_root_sidecar() {
    let (_temp, mut state, asset_id, source_file) = project_with_source("audio/music.wav", b"wav");
    let sidecar = source_file.with_file_name("music.wav.audioimport");
    assert!(!sidecar.exists());

    set_project_asset_field_journaled(&mut state, &asset_id, "load_type", "streaming").unwrap();

    let parsed: AudioImportSettings =
        toml::from_str(&std::fs::read_to_string(&sidecar).unwrap()).unwrap();
    assert_eq!(
        parsed.load_type,
        Some(acacia_import::audio_importer::AudioImportLoadType::Streaming)
    );
    assert_eq!(parsed.streaming_threshold_seconds, None);
}

#[test]
fn undo_deletes_a_freshly_created_sidecar() {
    let (_temp, mut state, asset_id, source_file) = project_with_source("sprites/hero.png", b"png");
    let sidecar = source_file.with_file_name("hero.png.spriteimport");

    let op = set_project_asset_field_journaled(&mut state, &asset_id, "max_size", "1024").unwrap();
    assert!(sidecar.exists());

    op.undo().unwrap();
    // A sidecar that did not exist before is removed on undo.
    assert!(!sidecar.exists());

    op.redo().unwrap();
    assert!(sidecar.exists());
    assert!(std::fs::read_to_string(&sidecar)
        .unwrap()
        .contains("max_size = 1024"));
}

#[test]
fn undo_restores_prior_sidecar_bytes() {
    let (_temp, mut state, asset_id, source_file) = project_with_source("sprites/hero.png", b"png");
    let sidecar = source_file.with_file_name("hero.png.spriteimport");
    std::fs::write(&sidecar, "[texture]\ncompression = \"bc7\"\n").unwrap();
    let before = std::fs::read(&sidecar).unwrap();

    let op = set_project_asset_field_journaled(&mut state, &asset_id, "max_size", "1024").unwrap();
    let after_edit = std::fs::read(&sidecar).unwrap();
    assert_ne!(after_edit, before);

    op.undo().unwrap();
    assert_eq!(std::fs::read(&sidecar).unwrap(), before);

    op.redo().unwrap();
    assert_eq!(std::fs::read(&sidecar).unwrap(), after_edit);
}

#[test]
fn edit_import_field_rejects_invalid_value() {
    let (_temp, mut state, asset_id, source_file) = project_with_source("sprites/hero.png", b"png");
    let sidecar = source_file.with_file_name("hero.png.spriteimport");

    // max_size is a U32; a non-numeric value is rejected.
    let err =
        set_project_asset_field_journaled(&mut state, &asset_id, "max_size", "huge").unwrap_err();
    assert!(matches!(
        err,
        EditorProjectError::InvalidImportFieldValue { .. }
    ));
    // An out-of-grammar enum value is rejected.
    let err =
        set_project_asset_field_journaled(&mut state, &asset_id, "filter", "fuzzy").unwrap_err();
    assert!(matches!(
        err,
        EditorProjectError::InvalidImportFieldValue { .. }
    ));
    // An unknown field key is rejected.
    let err =
        set_project_asset_field_journaled(&mut state, &asset_id, "bogus_field", "1").unwrap_err();
    assert!(matches!(err, EditorProjectError::UnknownImportField { .. }));
    // No sidecar was created by any rejected edit.
    assert!(!sidecar.exists());
}

#[cfg(feature = "editor-package-acacia-audio")]
#[test]
fn edit_audio_field_validates_enum_grammar() {
    let (_temp, mut state, asset_id, _file) = project_with_source("audio/music.wav", b"wav");
    let err =
        set_project_asset_field_journaled(&mut state, &asset_id, "load_type", "lazy").unwrap_err();
    assert!(matches!(
        err,
        EditorProjectError::InvalidImportFieldValue { .. }
    ));
    // A valid token is accepted.
    set_project_asset_field_journaled(&mut state, &asset_id, "load_type", "buffer").unwrap();
}

#[test]
fn clearing_an_enum_field_removes_the_key() {
    let (_temp, mut state, asset_id, source_file) = project_with_source("sprites/hero.png", b"png");
    let sidecar = source_file.with_file_name("hero.png.spriteimport");
    std::fs::write(&sidecar, "[texture]\nfilter = \"nearest\"\n").unwrap();

    set_project_asset_field_journaled(&mut state, &asset_id, "filter", "").unwrap();

    let parsed: SpriteImportSettings =
        toml::from_str(&std::fs::read_to_string(&sidecar).unwrap()).unwrap();
    assert_eq!(parsed.texture.filter, None);
}

// -- Project-settings write path --------------------------------------

use crate::settings_fields::SettingsCategory;
use acacia_app::{
    SettingsFieldDef, SettingsFieldType, SettingsRange, SettingsSchema, SettingsScope,
    SettingsSection,
};

fn field(
    key: &str,
    field_type: SettingsFieldType,
    range: Option<SettingsRange>,
) -> SettingsFieldDef {
    SettingsFieldDef {
        key: key.to_string(),
        label: key.to_string(),
        field_type,
        tooltip: None,
        range,
        variants: None,
    }
}

/// A project state with `player` (int with a range, bool) and `layers`
/// (CSV string) settings categories, rooted at a fresh temp dir. No
/// `settings/project/` files exist yet.
fn state_with_settings() -> (tempfile::TempDir, EditorState) {
    let temp = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();
    state.set_project("Sample", temp.path().to_string_lossy().to_string(), "ready");
    let player = SettingsCategory::new(
        "player",
        "Player",
        SettingsSchema {
            sections: vec![SettingsSection {
                title: "Window".to_string(),
                fields: vec![
                    field(
                        "default_width",
                        SettingsFieldType::Int,
                        Some(SettingsRange {
                            min: 320.0,
                            max: 7680.0,
                        }),
                    ),
                    field("vsync", SettingsFieldType::Bool, None),
                ],
            }],
        },
    )
    .with_scope(SettingsScope::Player);
    let layers = SettingsCategory::new(
        "layers",
        "Layers",
        SettingsSchema {
            sections: vec![SettingsSection {
                title: "Layers".to_string(),
                fields: vec![field("layer_names", SettingsFieldType::String, None)],
            }],
        },
    );
    state.set_settings_categories(vec![player, layers]);
    (temp, state)
}

fn settings_path(dir: &Path, key: &str) -> PathBuf {
    let scope = if key == "player" {
        SettingsScope::Player
    } else {
        SettingsScope::Project
    };
    scope.file(dir, key)
}

#[test]
fn set_project_setting_creates_file_and_writes_value() {
    let (temp, mut state) = state_with_settings();
    let path = settings_path(temp.path(), "player");
    assert!(!path.exists());

    let op = set_project_setting_journaled(&mut state, "player/default_width", "2560").unwrap();
    assert!(op.has_effect());

    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("default_width = 2560"));
    // The history recorded the matching label.
    assert_eq!(
        state.next_undo_label(),
        Some("Edit setting player/default_width")
    );
}

#[test]
fn set_project_setting_creates_typed_settings_file() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();
    state.set_project("Sample", temp.path().to_string_lossy().to_string(), "ready");
    let graphics = SettingsCategory::new(
        "render_pipeline",
        "Graphics",
        SettingsSchema {
            sections: vec![SettingsSection {
                title: "Camera Renderers".to_string(),
                fields: vec![field(
                    "default_camera3d_renderer",
                    SettingsFieldType::AssetRef {
                        asset_type: Some("AcaciaRenderer3DAsset".to_string()),
                    },
                    None,
                )],
            }],
        },
    )
    .with_type_name("AcaciaRenderPipelineAsset");
    state.set_settings_categories(vec![graphics]);

    let path = settings_path(temp.path(), "render_pipeline");
    let renderer_id = "5bcf2407-0b96-4645-a772-41bda47a668d";
    set_project_setting_journaled(
        &mut state,
        "render_pipeline/default_camera3d_renderer",
        renderer_id,
    )
    .unwrap();

    let text = std::fs::read_to_string(&path).unwrap();
    let document = toml::from_str::<acacia_binary::Table>(&text).unwrap();
    assert_eq!(
        document.get("type").and_then(acacia_binary::Value::as_str),
        Some("AcaciaRenderPipelineAsset")
    );
    assert_eq!(
        document
            .get("default_camera3d_renderer")
            .and_then(acacia_binary::Value::as_str),
        Some(renderer_id)
    );
}

#[test]
fn set_project_setting_preserves_unrelated_keys() {
    let (temp, mut state) = state_with_settings();
    let path = settings_path(temp.path(), "player");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "default_width = 1280\nvsync = true\n").unwrap();

    set_project_setting_journaled(&mut state, "player/default_width", "1920").unwrap();

    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("default_width = 1920"));
    // The untouched key survives.
    assert!(text.contains("vsync = true"));
}
