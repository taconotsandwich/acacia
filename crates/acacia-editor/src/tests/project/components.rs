/// A manifest exercising every default-bearing field kind the creation flow can
/// emit: scalars (string/int/float/bool), a fixed-arity vector, a quaternion,
/// an enum, and an array. The short name `LootData` is what the created file's header carries.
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
            { "name": "facing", "tomlKey": "facing", "type": { "kind": "quat" } },
            { "name": "rarity", "tomlKey": "rarity", "type": { "kind": "enum", "variants": ["Common", "Rare", "Epic"] } },
            { "name": "tags", "tomlKey": "tags", "type": { "kind": "array", "element": { "kind": "string" } } }
        ]
    }]
}"#;

fn project_for_create(
    manifest: Option<&str>,
) -> (
    tempfile::TempDir,
    EditorState,
    acacia_import::ProjectImportService,
) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    write_data_manifest(&project_dir, manifest);
    refresh_project_assets(&service, &mut state).unwrap();
    (temp, state, service)
}

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[test]
fn create_primitive_mesh_asset_writes_mesh_and_imports() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    let (relative_path, asset_id) =
        create_primitive_mesh_asset(&service, &mut state, "cube", "Block").unwrap();

    assert_eq!(relative_path, "assets/meshes/Block.mesh");
    assert!(!std::fs::read(project_dir.join(&relative_path))
        .unwrap()
        .is_empty());
    assert!(state.snapshot().assets.iter().any(|asset| {
        asset.id == asset_id.to_string()
            && asset.path == relative_path
            && asset.kind == "acacia.mesh.mesh"
            && asset.lifecycle_state == AssetLifecycleState::Imported
    }));
}

#[cfg(any(
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-rendering2d"
))]
#[test]
fn create_data_asset_writes_typed_defaults_and_imports() {
    let (temp, mut state, service) = project_for_create(Some(CREATE_MANIFEST_FIXTURE));
    let project_dir = temp.path().join("sample-project");

    let (relative_path, asset_id) =
        create_data_asset(&service, &mut state, "LootData", "Sword").unwrap();
    assert_eq!(relative_path, "assets/data/Sword.acaciadata");

    let body = std::fs::read_to_string(project_dir.join(&relative_path)).unwrap();
    // The header is the short type name; one line per field with a zero default.
    assert!(body.starts_with("type = \"LootData\"\n"));
    assert!(body.contains("label = \"\""));
    assert!(body.contains("value = 0\n"));
    assert!(body.contains("weight = 0.0\n"));
    assert!(body.contains("unique = false\n"));
    assert!(body.contains("offset = [0.0, 0.0, 0.0]\n"));
    // A zero quaternion is not a rotation and fails to load; seed the identity.
    assert!(body.contains("facing = [0.0, 0.0, 0.0, 1.0]\n"));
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
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-rendering2d"
))]
#[test]
fn create_data_asset_accepts_fully_qualified_type_name() {
    let (_temp, mut state, service) = project_for_create(Some(CREATE_MANIFEST_FIXTURE));
    // The long name resolves to the same schema; the file header is still short.
    let (relative_path, _id) =
        create_data_asset(&service, &mut state, "Game.Scripts.LootData", "Chest").unwrap();
    assert_eq!(relative_path, "assets/data/Chest.acaciadata");
}

#[test]
fn create_data_asset_rejects_unknown_type() {
    let (_temp, mut state, service) = project_for_create(Some(CREATE_MANIFEST_FIXTURE));
    let err = create_data_asset(&service, &mut state, "ArmorData", "Plate").unwrap_err();
    assert!(matches!(err, EditorProjectError::UnknownDataType(_)));
}

#[test]
fn create_data_asset_rejects_when_no_manifest() {
    // A never-built project has no schema, so every type is unknown.
    let (_temp, mut state, service) = project_for_create(None);
    let err = create_data_asset(&service, &mut state, "LootData", "Sword").unwrap_err();
    assert!(matches!(err, EditorProjectError::UnknownDataType(_)));
}

#[cfg(any(
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-rendering2d"
))]
#[test]
fn create_data_asset_seeds_the_defaults_of_a_built_in_engine_type() {
    let (temp, mut state, service) = project_for_create(None);
    let project_dir = temp.path().join("sample-project");

    let (relative_path, _id) =
        create_data_asset(&service, &mut state, "AcaciaRendererAsset3D", "Renderer").unwrap();

    let body = std::fs::read_to_string(project_dir.join(&relative_path)).unwrap();
    assert!(body.starts_with("type = \"AcaciaRendererAsset3D\"\n"));
    // The engine's default path, deferred, rather than the zero, forward.
    assert!(body.contains("rendering_path = 2\n"));
}

#[cfg(any(
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-rendering2d"
))]
#[test]
fn create_data_asset_rejects_name_collision() {
    let (_temp, mut state, service) = project_for_create(Some(CREATE_MANIFEST_FIXTURE));
    create_data_asset(&service, &mut state, "LootData", "Sword").unwrap();
    // A second create at the same stem reports the existing path, matching the
    // material creation flow.
    let err = create_data_asset(&service, &mut state, "LootData", "Sword").unwrap_err();
    assert!(matches!(err, EditorProjectError::AssetPathExists(_)));
}

#[test]
fn create_data_asset_rejects_invalid_name() {
    let (_temp, mut state, service) = project_for_create(Some(CREATE_MANIFEST_FIXTURE));
    let err = create_data_asset(&service, &mut state, "LootData", "bad/name").unwrap_err();
    assert!(matches!(err, EditorProjectError::InvalidAssetName(_)));
}

#[test]
fn refresh_populates_cached_data_asset_type_names() {
    let (_temp, state, _service) = project_for_create(Some(CREATE_MANIFEST_FIXTURE));
    assert_eq!(
        state.snapshot().data_asset_types,
        vec!["LootData".to_string()]
    );
}

#[cfg(any(
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-rendering2d"
))]
#[test]
fn empty_field_set_writes_header_only() {
    let manifest = r#"{
        "schemaVersion": 1,
        "types": [{ "fullName": "G.MarkerData", "name": "MarkerData", "typeId": 1, "fields": [] }]
    }"#;
    let (temp, mut state, service) = project_for_create(Some(manifest));
    let project_dir = temp.path().join("sample-project");
    let (relative_path, _id) =
        create_data_asset(&service, &mut state, "MarkerData", "Spawn").unwrap();
    let body = std::fs::read_to_string(project_dir.join(&relative_path)).unwrap();
    assert_eq!(body, "type = \"MarkerData\"\n");
}

// ---- Registry-backed importer settings ----

/// Create a project plus a registered source asset at `assets/<rel>` with the
/// given bytes, returning the state, asset id, and absolute source path.
fn project_with_source(
    rel: &str,
    bytes: &[u8],
) -> (
    tempfile::TempDir,
    EditorState,
    acacia_import::ProjectImportService,
    String,
    PathBuf,
) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    // The default scaffold enables only `acacia-rendering3d`; a wav source needs
    // the audio package so the strict importer catalog owns the extension and
    // the edit path can reimport it.
    if rel.ends_with(".wav") {
        enable_test_engine_package(&project_dir, "acacia-audio");
        service.reload_importers().unwrap();
    }
    let abs = project_dir.join("assets").join(rel);
    std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
    let source_bytes = match bytes {
        b"png" => valid_test_png_bytes(),
        b"wav" => valid_test_wav_bytes(),
        _ => bytes.to_vec(),
    };
    std::fs::write(&abs, source_bytes).unwrap();
    register_project_asset(&service, &mut state, &format!("assets/{rel}")).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == format!("assets/{rel}"))
        .unwrap()
        .id
        .clone();
    (temp, state, service, asset_id, abs)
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

fn assert_catalog_default_binding(
    service: &acacia_import::ProjectImportService,
    project_dir: &Path,
    asset_id: &str,
    source_file: &Path,
) {
    let registry = read_test_registry(project_dir);
    let entry = registry
        .lookup(asset_id.parse::<AssetId>().unwrap())
        .unwrap();
    let importers = service.catalog_snapshot().unwrap();
    let expected = importers.default_binding_for_source(source_file).unwrap();
    assert_eq!(entry.importer(), Some(&expected));
}

#[cfg(feature = "editor-package-acacia-video")]
#[test]
fn video_clip_asset_exposes_read_only_preview_metadata() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path();
    let source_dir = project_dir.join("assets/videos");
    std::fs::create_dir_all(&source_dir).unwrap();
    std::fs::write(source_dir.join("clip.gif"), tiny_gif_bytes()).unwrap();

    let fields = video_inspector_fields(
        project_dir,
        "assets/videos/clip.gif",
        "acacia.video.videoclip",
    );
    let row = |name: &str| {
        fields
            .iter()
            .find(|field| field.group == "Video Preview" && field.name == name)
            .unwrap_or_else(|| panic!("missing Video Preview/{name} row"))
    };

    assert_eq!(row("Status").value, "Ready");
    assert_eq!(row("Codec").value, "gif");
    assert!(row("Container").value.contains("gif"));
    assert_eq!(row("Resolution").value, "4 x 4");
    assert!(matches!(row("Frames").value.as_str(), "2" | "Unknown"));
    assert_eq!(row("Audio").value, "No");
    assert!(fields.iter().all(|field| !field.editable));
}

#[test]
fn image_registration_persists_catalog_default_settings() {
    let (temp, _state, service, asset_id, source_file) =
        project_with_source("sprites/hero.png", b"png");
    assert_catalog_default_binding(
        &service,
        &temp.path().join("sample-project"),
        &asset_id,
        &source_file,
    );
}

#[cfg(feature = "editor-package-acacia-audio")]
#[test]
fn audio_registration_persists_catalog_default_settings() {
    let (temp, _state, service, asset_id, source_file) =
        project_with_source("audio/music.wav", b"wav");
    assert_catalog_default_binding(
        &service,
        &temp.path().join("sample-project"),
        &asset_id,
        &source_file,
    );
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
        "render_layers",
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
    scope.file(dir, None, key).unwrap()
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
                        asset_type: Some("AcaciaRendererAsset3D".to_string()),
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

#[test]
fn player_window_size_reads_the_players_settings_as_the_player_does() {
    let temp = tempfile::tempdir().unwrap();
    let player = acacia_app::PlayerConfig::default();
    let default = (player.default_width, player.default_height);
    assert_eq!(player_settings_file(Path::new("")), None);
    assert_eq!(player_window_size(None), default);
    let path = settings_path(temp.path(), "player");
    assert_eq!(player_settings_file(temp.path()).as_ref(), Some(&path));
    assert_eq!(player_window_size(Some(&path)), default);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "default_width = 640\ndefault_height = 360\n").unwrap();
    assert_eq!(player_window_size(Some(&path)), (640, 360));
    std::fs::write(&path, "default_width = 800\n").unwrap();
    assert_eq!(player_window_size(Some(&path)), (800, default.1));
    std::fs::write(&path, "default_width = \n").unwrap();
    assert_eq!(player_window_size(Some(&path)), default);
}

#[cfg(feature = "editor-package-acacia-rendering")]
#[test]
fn new_builtin_renderer_features_compile_with_the_engines_defaults() {
    use acacia_render::config::{authored_feature_catalog, compile_authored_renderer, AuthoredFeatureDomain};
    let (temp, mut state, service) = project_for_create(None);
    let project = temp.path().join("sample-project");
    for descriptor in authored_feature_catalog() {
        let name = descriptor.authored_type;
        let (path, _) = create_data_asset(&service, &mut state, name, name).unwrap();
        let body = std::fs::read_to_string(project.join(path)).unwrap();
        let seeded: acacia_binary::Table = toml::from_str(&body).unwrap();
        let renderer = if descriptor.domain == AuthoredFeatureDomain::Renderer2D {
            "AcaciaRendererAsset2D"
        } else {
            "AcaciaRendererAsset3D"
        };
        let renderer: acacia_binary::Table = toml::from_str(&format!(
            "type = \"{renderer}\"\nfeature_assets = [\"feature\"]\n"
        )).unwrap();
        let minimal: acacia_binary::Table = toml::from_str(&format!("type = \"{name}\"\n")).unwrap();
        let expected = compile_authored_renderer(&renderer, |_| Ok(minimal.clone())).unwrap();
        let actual = compile_authored_renderer(&renderer, |_| Ok(seeded.clone()))
            .unwrap_or_else(|error| panic!("new {name} must compile with engine defaults: {error}"));
        assert_eq!(actual.features[0].enabled, expected.features[0].enabled, "{name}");
        assert_eq!(actual.features[0].settings, expected.features[0].settings, "{name}");
    }
}

#[cfg(feature = "editor-package-acacia-rendering")]
#[test]
fn a_new_renderer2d_keeps_the_engines_default_isometric_angle() {
    let (temp, mut state, service) = project_for_create(None);
    let (path, _) = create_data_asset(&service, &mut state, "AcaciaRendererAsset2D", "Renderer2D").unwrap();
    let source = std::fs::read_to_string(temp.path().join("sample-project").join(path)).unwrap();
    let table: acacia_binary::Table = toml::from_str(&source).unwrap();
    let config = acacia_render::config::compile_authored_renderer(&table, |_| unreachable!()).unwrap();
    assert_eq!(config.isometric_angle, Some(45.0));
}
