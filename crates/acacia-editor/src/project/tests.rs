use super::*;
use crate::state::{ConsoleLevel, EditorState, EditorStateError, Node, ScriptAttachRule};
use crate::ui_document::html_spans::InsertPosition;
use acacia_api_desc::{DescriptorValue, FieldType};
use acacia_asset::ManifestEntry;
#[cfg(feature = "editor-package-acacia-audio")]
use acacia_import::audio_importer::AudioImportSettings;
use acacia_import::sprite_settings::SpriteImportSettings;
use acacia_node::{NodeData, NodeHeader, NodeSettings};
#[cfg(feature = "editor-package-acacia-video")]
use image::codecs::gif::{GifEncoder, Repeat};
#[cfg(feature = "editor-package-acacia-video")]
use image::{Delay, Frame, Rgba, RgbaImage};
use uuid::Uuid;

fn write_alias_script_metadata(project_dir: &Path) {
    fn write_string(bytes: &mut Vec<u8>, value: &str) {
        bytes.extend_from_slice(&(value.len() as u16).to_le_bytes());
        bytes.extend_from_slice(value.as_bytes());
    }

    let scripts_dir = project_dir.join(EDITOR_SCRIPT_OUTPUT_DIR);
    std::fs::create_dir_all(&scripts_dir).unwrap();
    let mut bytes = b"ACSF".to_vec();
    bytes.extend_from_slice(&5u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&15625471676420460344u64.to_le_bytes());
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.extend_from_slice(&4u32.to_le_bytes());
    bytes.extend_from_slice(&4u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.push(0);
    bytes.extend_from_slice(&0u16.to_le_bytes());
    write_string(&mut bytes, "Speed");
    bytes.extend_from_slice(&1u16.to_le_bytes());
    write_string(&mut bytes, "OldSpeed");
    bytes.extend_from_slice(&0u16.to_le_bytes());
    let defaults = br#"{"Speed":1.0}"#;
    bytes.extend_from_slice(&(defaults.len() as u32).to_le_bytes());
    bytes.extend_from_slice(defaults);
    std::fs::write(scripts_dir.join("field_map.bin"), bytes).unwrap();
    std::fs::write(
        scripts_dir.join(BEHAVIOR_MANIFEST_FILE),
        r#"{"schemaVersion":1,"behaviors":[{"fullName":"Game.Player","name":"Player","typeId":15625471676420460344,"callbackMask":0,"dimension":"general"}]}"#,
    )
    .unwrap();
}

#[test]
fn animation_and_timeline_project_modules_are_package_split() {
    let project_src = include_str!("../project.rs");
    let animation_src = include_str!("animation.rs");
    let timeline_src = include_str!("timeline.rs");
    let lifecycle_src = include_str!("asset_lifecycle.rs");

    assert!(
        project_src.contains(
            "#[cfg(feature = \"editor-package-acacia-animation\")]\n#[path = \"project/animation.rs\"]\nmod animation;"
        ) && project_src.contains(
            "#[cfg(feature = \"editor-package-acacia-timeline\")]\n#[path = \"project/timeline.rs\"]\nmod timeline;"
        ),
        "project Animation and Timeline modules must compile behind separate package features"
    );
    for token in [
        "create_animation_clip_asset",
        "animation_clip2d_set_sample_rate",
        "animation_clip3d_set_sample_rate",
        "animation_clip_inspector_fields",
        "selected_animation_view",
    ] {
        assert!(
            animation_src.contains(token),
            "project Animation module must own `{token}`"
        );
        assert!(
            !timeline_src.contains(token),
            "project Timeline module must not own Animation token `{token}`"
        );
    }
    assert!(
        timeline_src.contains("create_timeline_asset")
            && timeline_src.contains("timeline_add_track")
            && timeline_src.contains("selected_timeline_view")
            && !animation_src.contains("selected_timeline_view"),
        "project Timeline module must own Timeline creation, edits, and selection"
    );
    assert!(
        lifecycle_src.contains("use super::animation::animation_clip_inspector_fields;")
            && lifecycle_src.contains("use super::timeline::timeline_inspector_fields;"),
        "asset lifecycle must source Animation and Timeline inspector rows from their owning modules"
    );
}

#[test]
fn project_lifecycle_is_split_from_project_facade() {
    let project_src = include_str!("../project.rs");
    let lifecycle_src = include_str!("lifecycle.rs");

    assert!(
        project_src.contains("#[path = \"project/lifecycle.rs\"]\nmod lifecycle;"),
        "project facade must declare the focused lifecycle module"
    );
    for token in [
        "open_project_into_state",
        "create_project_into_state",
        "save_project_world_from_state",
        "load_project_world_file",
    ] {
        assert!(
            lifecycle_src.contains(&format!("pub fn {token}(")),
            "project lifecycle module must own `{token}`"
        );
        assert!(
            !project_src.contains(&format!("pub fn {token}(")),
            "project facade must not own lifecycle function `{token}`"
        );
    }
    assert!(
        lifecycle_src.contains("pub struct LoadedProjectInfo"),
        "project lifecycle module must own LoadedProjectInfo"
    );
    assert!(
        !project_src.contains("pub struct LoadedProjectInfo"),
        "project facade must not own LoadedProjectInfo"
    );
}

#[cfg(feature = "editor-package-acacia-animation")]
#[test]
fn animation_view_is_split_from_animation_authoring() {
    let animation_src = include_str!("animation.rs");
    let view_src = include_str!("animation/view.rs");

    assert!(
        animation_src.contains("#[path = \"animation/view.rs\"]\nmod view;"),
        "animation module must keep inspector and panel shaping in a focused submodule"
    );
    assert!(
        animation_src.contains("pub(super) use view::animation_clip_inspector_fields;")
            && animation_src.contains("pub(crate) use view::selected_animation_view;"),
        "animation module must re-export view entry points through the existing API"
    );
    for token in [
        "pub(in crate::project) fn animation_clip_inspector_fields(",
        "pub(crate) fn selected_animation_view(",
        "fn animation_clip3d_lanes(",
        "fn selected_animation_clip2d_view(",
        "fn selected_animation_node_view(",
    ] {
        assert!(
            view_src.contains(token),
            "animation view module must own `{token}`"
        );
        assert!(
            !animation_src.contains(token),
            "animation authoring module must not own view token `{token}`"
        );
    }
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn timeline_sampling_is_split_from_timeline_authoring() {
    let timeline_src = include_str!("timeline.rs");
    let sampling_src = include_str!("timeline/sampling.rs");

    assert!(
        timeline_src.contains("#[path = \"timeline/sampling.rs\"]\nmod sampling;"),
        "timeline module must keep scrub sampling in a focused submodule"
    );
    assert!(
        timeline_src.contains(
            "pub(crate) use sampling::{apply_timeline_sample, sample_selected_timeline};"
        ),
        "timeline module must re-export sampler entry points through the existing API"
    );
    for token in [
        "pub(in crate::project) fn sample_timeline_table(",
        "pub(crate) fn sample_selected_timeline(",
        "pub(crate) fn apply_timeline_sample(",
        "struct TimelineSampleClip",
        "struct TimelineVec3Pool",
        "struct TimelineQuatPool",
    ] {
        assert!(
            sampling_src.contains(token),
            "timeline sampler module must own `{token}`"
        );
        assert!(
            !timeline_src.contains(token),
            "timeline authoring module must not own sampler token `{token}`"
        );
    }
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn timeline_view_is_split_from_timeline_authoring() {
    let timeline_src = include_str!("timeline.rs");
    let view_src = include_str!("timeline/view.rs");

    assert!(
        timeline_src.contains("#[path = \"timeline/view.rs\"]\nmod view;"),
        "timeline module must keep panel and inspector shaping in a focused submodule"
    );
    assert!(
        timeline_src.contains("pub(crate) use view::selected_timeline_view;")
            && timeline_src.contains("pub(super) use view::timeline_inspector_fields;"),
        "timeline module must re-export view and inspector entry points through the existing API"
    );
    for token in [
        "pub(in crate::project) fn parse_timeline_tracks(",
        "pub(in crate::project) fn timeline_inspector_fields(",
        "pub(crate) fn selected_timeline_view(",
        "fn selected_timeline_asset_view(",
    ] {
        assert!(
            view_src.contains(token),
            "timeline view module must own `{token}`"
        );
        assert!(
            !timeline_src.contains(token),
            "timeline authoring module must not own view token `{token}`"
        );
    }
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn timeline_document_helpers_are_split_from_timeline_authoring() {
    let timeline_src = include_str!("timeline.rs");
    let document_src = include_str!("timeline/document.rs");

    assert!(
        timeline_src.contains("#[path = \"timeline/document.rs\"]\nmod document;"),
        "timeline module must keep TOML document editing in a focused submodule"
    );
    assert!(
        timeline_src.contains("pub(super) use document::set_project_timeline_field_journaled;"),
        "timeline module must re-export the asset-field edit entry point"
    );
    for token in [
        "pub(in crate::project) fn set_project_timeline_field_journaled(",
        "pub(super) fn edit_timeline_document_journaled(",
        "pub(super) fn timeline_array_of_tables",
        "pub(super) fn timeline_with_clip(",
        "pub(super) fn timeline_time_value(",
        "pub(super) fn timeline_duration_value(",
    ] {
        assert!(
            document_src.contains(token),
            "timeline document module must own `{token}`"
        );
        assert!(
            !timeline_src.contains(token),
            "timeline authoring module must not own document helper `{token}`"
        );
    }
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn timeline_default_authoring_is_split_from_timeline_commands() {
    let timeline_src = include_str!("timeline.rs");
    let defaults_src = include_str!("timeline/defaults.rs");

    assert!(
        timeline_src.contains("#[path = \"timeline/defaults.rs\"]\nmod defaults;"),
        "timeline module must keep default binding/keyframe authoring in a focused submodule"
    );
    for token in [
        "pub(super) fn timeline_default_binding_target(",
        "pub(super) fn timeline_scene_transforms(",
        "pub(super) fn timeline_ensure_binding_slot(",
        "pub(super) fn timeline_apply_default_keyframes(",
        "fn timeline_keyframe_inline(",
        "fn timeline_ramp_keyframes(",
    ] {
        assert!(
            defaults_src.contains(token),
            "timeline defaults module must own `{token}`"
        );
        assert!(
            !timeline_src.contains(token),
            "timeline command module must not own default authoring helper `{token}`"
        );
    }
}

#[test]
fn project_build_platform_path_is_split_from_script_build() {
    let build_src = include_str!("build.rs");
    let platform_src = include_str!("build/platform.rs");

    assert!(
        build_src.contains("#[path = \"build/platform.rs\"]\nmod platform;"),
        "project build module must keep platform-build subprocess orchestration in a focused submodule"
    );
    assert!(
        build_src.contains("pub use platform::{")
            && build_src.contains("run_platform_build_blocking")
            && build_src.contains("PlatformBuildParams"),
        "project build module must re-export platform build API through the existing facade"
    );
    for token in [
        "pub struct PlatformBuildParams",
        "pub struct PlatformBuildSummary",
        "pub enum PlatformBuildError",
        "pub fn prepare_platform_build_params(",
        "pub fn run_platform_build_blocking(",
        "pub(in crate::project) fn run_streaming_command(",
    ] {
        assert!(
            platform_src.contains(token),
            "platform build module must own `{token}`"
        );
        assert!(
            !build_src.contains(token),
            "script build module must not own platform helper `{token}`"
        );
    }
}

#[test]
fn project_build_process_helpers_are_split_from_script_workflow() {
    let build_src = include_str!("build.rs");
    let process_src = include_str!("build/process.rs");

    assert!(
        build_src.contains("#[path = \"build/process.rs\"]\nmod process;"),
        "project build module must keep cancellation/process helpers in a focused submodule"
    );
    assert!(
        build_src.contains("pub use process::BuildCancelHandle;"),
        "project build module must re-export the build cancel handle through the existing facade"
    );
    for token in [
        "pub struct BuildCancelHandle",
        "pub(in crate::project) fn isolate_process_group(",
        "pub(in crate::project) fn run_cancellable_command(",
        "fn drain_pipe_into",
    ] {
        assert!(
            process_src.contains(token),
            "build process module must own `{token}`"
        );
        assert!(
            !build_src.contains(token),
            "script build workflow must not own process helper `{token}`"
        );
    }
}

#[test]
fn project_build_managed_dotnet_helpers_are_split_from_script_workflow() {
    let build_src = include_str!("build.rs");
    let managed_src = include_str!("build/managed.rs");

    assert!(
        build_src.contains("#[path = \"build/managed.rs\"]\nmod managed;"),
        "project build module must keep managed .NET tooling in a focused submodule"
    );
    for token in [
        "pub(in crate::project) struct EditorDotnetTools",
        "pub(in crate::project) enum EditorDotnetToolSource",
        "pub(in crate::project) fn write_directory_build_props_if_available(",
        "pub(super) fn refresh_directory_build_props(",
        "pub(super) fn resolve_editor_dotnet_tools(",
        "pub(in crate::project) fn ensure_source_generator_dll(",
        "pub(in crate::project) fn ensure_weaver_dll(",
        "pub(super) fn ensure_editor_engine_dll(",
        "pub(super) fn run_field_scanner(",
        "fn managed_assembly_name(",
        "pub(in crate::project) fn workspace_root(",
    ] {
        assert!(
            managed_src.contains(token),
            "managed build module must own `{token}`"
        );
        assert!(
            !build_src.contains(token),
            "script build workflow must not own managed tooling `{token}`"
        );
    }
}

#[test]
fn project_asset_import_and_mesh_creation_are_split_from_facade() {
    let project_src = include_str!("../project.rs");
    let asset_import_src = include_str!("asset_import.rs");
    let asset_create_src = include_str!("asset_create.rs");
    let asset_lifecycle_src = include_str!("asset_lifecycle.rs");

    assert!(
        project_src.contains("#[path = \"project/asset_import.rs\"]\nmod asset_import;"),
        "project facade must keep high-level import/reimport orchestration in asset_import"
    );
    assert!(
        project_src.contains(
            "pub use asset_import::{\n    import_project_asset, import_project_asset_with_options, reimport_project_asset,"
        ),
        "project facade must re-export asset import API without owning its implementation"
    );
    for token in [
        "pub struct ProjectImportOptions",
        "pub struct ProjectImportOutcome",
        "pub fn import_project_asset(",
        "pub fn import_project_asset_with_options(",
        "pub fn reimport_project_asset(",
        "pub fn reimport_stale_project_assets(",
    ] {
        assert!(
            asset_import_src.contains(token),
            "asset_import module must own `{token}`"
        );
        assert!(
            !project_src.contains(token),
            "project facade must not own asset import token `{token}`"
        );
    }
    assert!(
        asset_lifecycle_src
            .contains("use super::asset_import::{ProjectImportOptions, ProjectImportOutcome};"),
        "asset lifecycle must depend on the import module for import API types"
    );
    assert!(
        asset_create_src.contains("pub fn create_primitive_mesh_asset("),
        "asset creation module must own primitive mesh creation"
    );
    assert!(
        !project_src.contains("pub fn create_primitive_mesh_asset("),
        "project facade must not own primitive mesh creation"
    );
}

#[test]
fn project_script_asset_creation_is_split_into_scripts_module() {
    let project_src = include_str!("../project.rs");
    let scripts_src = include_str!("scripts.rs");

    assert!(
        project_src.contains("pub use scripts::create_project_script_asset;"),
        "project facade must re-export script creation through the scripts module"
    );
    assert!(
        scripts_src.contains("pub fn create_project_script_asset("),
        "scripts module must own script asset creation"
    );
    assert!(
        !project_src.contains("pub fn create_project_script_asset("),
        "project facade must not own script asset creation"
    );
    for token in [
        "normalize_script_class_name",
        "project_script_namespace",
        "script_template",
    ] {
        assert!(
            scripts_src.contains(token),
            "scripts module must use script path helper `{token}`"
        );
    }
}

#[test]
fn project_engine_data_type_classifiers_are_split_from_facade() {
    let project_src = include_str!("../project.rs");
    let data_types_src = include_str!("data_types.rs");

    assert!(
        project_src.contains("#[path = \"project/data_types.rs\"]\nmod data_types;"),
        "project facade must keep engine data type classifiers in a focused module"
    );
    for token in [
        "pub(super) const TIMELINE_DATA_TYPE",
        "pub(super) const ANIMATION_CLIP_2D_DATA_TYPE",
        "pub(super) const ANIMATION_CLIP_3D_DATA_TYPE",
        "pub(super) fn is_timeline_type(",
        "pub(super) fn is_animation_clip_data_type(",
    ] {
        assert!(
            data_types_src.contains(token),
            "data_types module must own `{token}`"
        );
    }
    for token in [
        "const TIMELINE_DATA_TYPE",
        "const ANIMATION_CLIP_2D_DATA_TYPE",
        "const ANIMATION_CLIP_3D_DATA_TYPE",
        "fn is_timeline_type(",
        "fn is_animation_clip_data_type(",
    ] {
        assert!(
            !project_src.contains(token),
            "project facade must not own data type token `{token}`"
        );
    }
}

#[test]
fn project_asset_stem_validation_lives_in_paths_module() {
    let project_src = include_str!("../project.rs");
    let paths_src = include_str!("paths.rs");

    assert!(
        paths_src.contains("pub(super) fn normalize_asset_stem("),
        "project path module must own asset stem validation"
    );
    assert!(
        !project_src.contains("fn normalize_asset_stem("),
        "project facade must not own asset stem validation"
    );
}

#[test]
fn player_build_args_maps_options_to_cli_flags() {
    // Defaults: dev profile, host target, not headless.
    assert_eq!(
        player_build_args("/proj", &PlayerBuildOptions::default()),
        vec!["build", "--project", "/proj", "--profile", "dev"],
    );

    // Every option set maps to its flag, in order.
    let full = player_build_args(
        "/proj",
        &PlayerBuildOptions {
            profile: "release".to_string(),
            target: Some("linux".to_string()),
            headless: true,
        },
    );
    assert_eq!(
        full,
        vec![
            "build",
            "--project",
            "/proj",
            "--profile",
            "release",
            "--target",
            "linux",
            "--headless",
        ],
    );
}

fn input_fingerprint_for_source(project_dir: &Path, source_file: &Path) -> String {
    let active_profile = PlatformProfile::default();
    let importers = ImporterRegistry::with_profile(active_profile.clone());
    let importer = importers.get_for_file(source_file);
    let input_files = importer.input_files_for(source_file, project_dir);
    compute_input_fingerprint(
        source_file,
        &input_files,
        importer.version(),
        &active_profile,
    )
    .unwrap()
}

#[cfg(feature = "editor-package-acacia-video")]
fn tiny_gif_bytes() -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut bytes);
        encoder.set_repeat(Repeat::Infinite).unwrap();
        for color in [Rgba([10, 20, 30, 255]), Rgba([200, 100, 50, 255])] {
            let image = RgbaImage::from_pixel(4, 4, color);
            let frame = Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(100, 1));
            encoder.encode_frame(frame).unwrap();
        }
    }
    bytes
}

#[test]
fn open_created_project_populates_world_and_assets() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let snapshot = state.snapshot();

    assert_eq!(snapshot.project_name, "sample-project");
    assert_eq!(snapshot.project_path, project_dir.display().to_string());
    // The default 3D template seeds a camera and a light alongside the root so
    // a fresh project renders and plays without manual setup.
    let node_names: Vec<&str> = snapshot.nodes.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(node_names, ["Root", "Camera", "Directional Light"]);
    assert!(!snapshot.assets.is_empty());
    assert_eq!(snapshot.viewport_status, "Loaded startup world: main");
}

#[test]
fn open_accepts_manifest_path() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    scaffold::create_project(
        &project_dir,
        "sample-project",
        scaffold::ScaffoldOptions::default(),
    )
    .unwrap();
    let mut state = EditorState::default();

    let info = open_project_into_state(&mut state, project_dir.join("acacia.toml")).unwrap();

    assert_eq!(state.snapshot().project_name, "sample-project");
    assert_eq!(info.project_dir, project_dir);
}

#[test]
fn script_manifest_console_level_is_info_without_scripts() {
    let err = EditorProjectError::BehaviorManifestUnavailable("missing".to_string());
    assert_eq!(
        script_manifest_console_level(false, &err),
        ConsoleLevel::Info
    );
}

#[test]
fn script_manifest_console_level_is_warn_with_scripts() {
    let err = EditorProjectError::BehaviorManifestUnavailable("missing".to_string());
    assert_eq!(
        script_manifest_console_level(true, &err),
        ConsoleLevel::Warn
    );
}

#[test]
fn script_manifest_console_level_is_error_for_other_variants() {
    let invalid = EditorProjectError::BehaviorManifestInvalid("bad json".to_string());
    assert_eq!(
        script_manifest_console_level(true, &invalid),
        ConsoleLevel::Error
    );
    assert_eq!(
        script_manifest_console_level(false, &invalid),
        ConsoleLevel::Error
    );
}

/// Write a behaviour manifest JSON under a fresh project dir and parse it
/// through `load_script_behavior_manifest`, returning the loaded entries.
fn load_behavior_manifest_json(json: &str) -> Result<Vec<ScriptBehaviorEntry>, EditorProjectError> {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().to_path_buf();
    let scripts_dir = project_dir.join(EDITOR_SCRIPT_OUTPUT_DIR);
    std::fs::create_dir_all(&scripts_dir).unwrap();
    write_fieldless_behavior_metadata(&scripts_dir, json);
    load_script_behavior_manifest(&project_dir).map(|(behaviors, _status)| behaviors)
}

fn write_fieldless_behavior_metadata(scripts_dir: &Path, json: &str) {
    let mut manifest = serde_json::from_str::<serde_json::Value>(json).unwrap();
    let behaviors = manifest
        .get_mut("behaviors")
        .and_then(serde_json::Value::as_array_mut)
        .unwrap();
    let mut type_ids = Vec::with_capacity(behaviors.len());
    for behavior in behaviors {
        let behavior = behavior.as_object_mut().unwrap();
        let full_name = behavior
            .get("fullName")
            .and_then(serde_json::Value::as_str)
            .unwrap();
        let type_id = xxhash_rust::xxh64::xxh64(full_name.as_bytes(), 0);
        behavior.insert("typeId".to_string(), serde_json::Value::from(type_id));
        type_ids.push(type_id);
    }

    let mut field_map = b"ACSF".to_vec();
    field_map.extend_from_slice(&5u16.to_le_bytes());
    field_map.extend_from_slice(&(type_ids.len() as u16).to_le_bytes());
    for type_id in type_ids {
        field_map.extend_from_slice(&type_id.to_le_bytes());
        field_map.extend_from_slice(&0u16.to_le_bytes());
        field_map.extend_from_slice(&0u32.to_le_bytes());
        field_map.extend_from_slice(&1u32.to_le_bytes());
        field_map.extend_from_slice(&0u16.to_le_bytes());
        field_map.extend_from_slice(&0u16.to_le_bytes());
        field_map.extend_from_slice(&2u32.to_le_bytes());
        field_map.extend_from_slice(b"{}");
    }
    std::fs::write(scripts_dir.join("field_map.bin"), field_map).unwrap();
    std::fs::write(
        scripts_dir.join(BEHAVIOR_MANIFEST_FILE),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
}

#[test]
fn behavior_manifest_loader_rejects_swapped_name_id_pairing() {
    let temp = tempfile::tempdir().unwrap();
    let scripts_dir = temp.path().join(EDITOR_SCRIPT_OUTPUT_DIR);
    std::fs::create_dir_all(&scripts_dir).unwrap();
    write_fieldless_behavior_metadata(
        &scripts_dir,
        r#"{"schemaVersion":1,"behaviors":[
            {"fullName":"Game.First","name":"First","typeId":1,"callbackMask":0,"dimension":"general"},
            {"fullName":"Game.Second","name":"Second","typeId":2,"callbackMask":0,"dimension":"general"}
        ]}"#,
    );
    let first_id = xxhash_rust::xxh64::xxh64(b"Game.First", 0);
    let second_id = xxhash_rust::xxh64::xxh64(b"Game.Second", 0);
    std::fs::write(
        scripts_dir.join(BEHAVIOR_MANIFEST_FILE),
        format!(
            r#"{{"schemaVersion":1,"behaviors":[
                {{"fullName":"Game.First","name":"First","typeId":{second_id},"callbackMask":0,"dimension":"general"}},
                {{"fullName":"Game.Second","name":"Second","typeId":{first_id},"callbackMask":0,"dimension":"general"}}
            ]}}"#
        ),
    )
    .unwrap();

    let error = load_script_behavior_manifest(temp.path()).unwrap_err();
    assert!(matches!(
        error,
        EditorProjectError::BehaviorManifestInvalid(message)
            if message.contains("canonical xxHash64 ID")
    ));
}

#[test]
fn behavior_manifest_requires_dimension() {
    let json = r#"{
        "schemaVersion": 1,
        "behaviors": [
            { "fullName": "Game.Stale", "name": "Stale", "typeId": 1, "callbackMask": 0 }
        ]
    }"#;
    assert!(matches!(
        load_behavior_manifest_json(json),
        Err(EditorProjectError::BehaviorManifestInvalid(_))
    ));
}

#[test]
fn behavior_manifest_general_dimension_attaches_anywhere() {
    let json = r#"{
        "schemaVersion": 1,
        "behaviors": [
            {
                "fullName": "Game.Logic", "name": "Logic", "typeId": 2,
                "callbackMask": 0, "dimension": "general"
            }
        ]
    }"#;
    let behaviors = load_behavior_manifest_json(json).unwrap();
    assert_eq!(behaviors[0].dimension, ScriptDimension::General);
    assert_eq!(behaviors[0].attach_rule(), ScriptAttachRule::Anywhere);
}

#[test]
fn behavior_manifest_2d_dimension_requires_2d() {
    let json = r#"{
        "schemaVersion": 1,
        "behaviors": [
            {
                "fullName": "Game.Mover2D", "name": "Mover2D", "typeId": 3,
                "callbackMask": 0, "dimension": "2d"
            }
        ]
    }"#;
    let behaviors = load_behavior_manifest_json(json).unwrap();
    assert_eq!(behaviors[0].dimension, ScriptDimension::D2);
    assert_eq!(behaviors[0].attach_rule(), ScriptAttachRule::Requires2D);
}

#[test]
fn behavior_manifest_3d_dimension_requires_3d() {
    let json = r#"{
        "schemaVersion": 1,
        "behaviors": [
            {
                "fullName": "Game.Mover3D", "name": "Mover3D", "typeId": 4,
                "callbackMask": 0, "dimension": "3d"
            }
        ]
    }"#;
    let behaviors = load_behavior_manifest_json(json).unwrap();
    assert_eq!(behaviors[0].dimension, ScriptDimension::D3);
    assert_eq!(behaviors[0].attach_rule(), ScriptAttachRule::Requires3D);
}

#[test]
fn behavior_manifest_rejects_unknown_dimension_string() {
    let json = r#"{
        "schemaVersion": 1,
        "behaviors": [
            {
                "fullName": "Game.Weird", "name": "Weird", "typeId": 5,
                "callbackMask": 0, "dimension": "unknown"
            }
        ]
    }"#;
    assert!(matches!(
        load_behavior_manifest_json(json),
        Err(EditorProjectError::BehaviorManifestInvalid(_))
    ));
}

#[test]
fn behavior_manifest_missing_error_uses_project_relative_path() {
    // A brand-new project has no scripts-native output directory at all, so
    // the manifest lookup fails before ever reading a file. The error text
    // must name the manifest's location relative to the project root, not
    // leak the host's absolute temp-dir path (finding N17).
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().to_path_buf();

    let err = load_script_behavior_manifest(&project_dir).unwrap_err();
    let EditorProjectError::BehaviorManifestUnavailable(message) = err else {
        panic!("expected BehaviorManifestUnavailable, got {err:?}");
    };
    let expected_relative = Path::new(EDITOR_SCRIPT_OUTPUT_DIR)
        .join(BEHAVIOR_MANIFEST_FILE)
        .display()
        .to_string();
    assert!(
        message.starts_with(&expected_relative),
        "expected message to start with the project-relative manifest path, got: {message}"
    );
    assert!(
        !message.contains(project_dir.to_str().unwrap()),
        "message must not leak the absolute project directory: {message}"
    );
}

#[test]
fn behavior_manifest_rejects_unsupported_schema_version() {
    let json = r#"{
        "schemaVersion": 99,
        "behaviors": [
            {
                "fullName": "Game.Unsupported", "name": "Unsupported", "typeId": 6,
                "callbackMask": 0, "dimension": "3d"
            }
        ]
    }"#;
    assert!(matches!(
        load_behavior_manifest_json(json),
        Err(EditorProjectError::BehaviorManifestInvalid(_))
    ));
}

#[test]
fn behavior_manifest_rejects_subzero_schema_version() {
    let json = r#"{
        "schemaVersion": 0,
        "behaviors": [
            { "fullName": "Game.Old", "name": "Old", "typeId": 7, "callbackMask": 0 }
        ]
    }"#;
    assert!(matches!(
        load_behavior_manifest_json(json),
        Err(EditorProjectError::BehaviorManifestInvalid(_))
    ));
}

#[test]
fn parses_script_field_descriptors_keyed_by_full_name() {
    // A descriptor manifest as `FieldScanner` writes it: one `script://`-keyed
    // entry per script, carrying typed fields with defaults; engine component
    // descriptors (non-`script://` keys) are ignored.
    let json = r#"{
        "schemaVersion": 1,
        "components": [
            {
                "id": "00000000-0000-0000-0000-000000000001",
                "key": "script://GameAssembly/Game.Mover",
                "name": "Mover",
                "displayName": "Mover",
                "category": "scripting",
                "classification": {"authoring": true, "runtimeOnly": false, "hidden": false, "serializable": true, "scriptVisible": true},
                "fields": [
                    {"name": "speed", "displayName": "Speed", "ty": {"kind": "f32"}, "defaultValue": 3.5, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}},
                    {"name": "mode", "displayName": "Mode", "ty": {"kind": "enum", "variants": ["Idle", "Run"]}, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}}
                ]
            },
            {
                "id": "00000000-0000-0000-0000-000000000002",
                "key": "acacia.core.Transform3D",
                "name": "Transform3D",
                "displayName": "Transform3D",
                "category": "core",
                "classification": {"authoring": true, "runtimeOnly": false, "hidden": false, "serializable": true, "scriptVisible": true},
                "fields": []
            }
        ]
    }"#;
    let by_name = parse_script_field_descriptors(json);
    assert_eq!(by_name.len(), 1, "only the script:// entry is harvested");
    let fields = by_name.get("Game.Mover").expect("Game.Mover fields");
    assert_eq!(fields.len(), 2);
    assert_eq!(fields[0].name, "speed");
    assert_eq!(fields[0].ty, FieldType::F32);
    assert_eq!(fields[0].default_value, Some(DescriptorValue::new(3.5_f64)));
    assert_eq!(
        fields[1].ty,
        FieldType::Enum {
            variants: vec!["Idle".to_string(), "Run".to_string()]
        }
    );
}

#[test]
fn parse_script_field_descriptors_skips_undecodable_field_keeps_rest() {
    // A future field-type kind the editor cannot decode must drop only that
    // field, not the whole script (forward compatibility without a schema bump).
    let json = r#"{
        "schemaVersion": 1,
        "components": [{
            "id": "00000000-0000-0000-0000-000000000001",
            "key": "script://GameAssembly/Game.Mover",
            "name": "Mover", "displayName": "Mover", "category": "scripting",
            "classification": {"authoring": true, "runtimeOnly": false, "hidden": false, "serializable": true, "scriptVisible": true},
            "fields": [
                {"name": "ok", "displayName": "Ok", "ty": {"kind": "i32"}, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}},
                {"name": "future", "displayName": "Future", "ty": {"kind": "hypercube"}, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}}
            ]
        }]
    }"#;
    let by_name = parse_script_field_descriptors(json);
    let fields = by_name.get("Game.Mover").expect("Game.Mover fields");
    assert_eq!(fields.len(), 1, "undecodable field is skipped");
    assert_eq!(fields[0].name, "ok");
}

#[test]
fn parse_script_field_descriptors_tolerates_malformed_manifest() {
    assert!(parse_script_field_descriptors("not json").is_empty());
    assert!(parse_script_field_descriptors("{}").is_empty());
}

#[test]
fn load_script_behavior_manifest_attaches_descriptor_fields_by_full_name() {
    // End to end: both manifests present in the scripts-native dir. The loaded
    // behaviour entry carries the descriptor fields matched by full name.
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().to_path_buf();
    let scripts_dir = project_dir.join(EDITOR_SCRIPT_OUTPUT_DIR);
    std::fs::create_dir_all(&scripts_dir).unwrap();
    write_fieldless_behavior_metadata(
        &scripts_dir,
        r#"{"schemaVersion": 1, "behaviors": [
            {"fullName": "Game.Mover", "name": "Mover", "typeId": 1, "callbackMask": 0, "dimension": "general"}
        ]}"#,
    );
    std::fs::write(
        scripts_dir.join(DESCRIPTOR_MANIFEST_FILE),
        r#"{"schemaVersion": 1, "components": [{
            "id": "00000000-0000-0000-0000-000000000001",
            "key": "script://GameAssembly/Game.Mover",
            "name": "Mover", "displayName": "Mover", "category": "scripting",
            "classification": {"authoring": true, "runtimeOnly": false, "hidden": false, "serializable": true, "scriptVisible": true},
            "fields": [
                {"name": "speed", "displayName": "Speed", "ty": {"kind": "f32"}, "defaultValue": 1.0, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}}
            ]
        }]}"#,
    )
    .unwrap();

    let (behaviors, status) = load_script_behavior_manifest(&project_dir).unwrap();
    assert_eq!(status, DescriptorManifestStatus::Loaded);
    assert_eq!(behaviors.len(), 1);
    assert_eq!(behaviors[0].fields.len(), 1);
    assert_eq!(behaviors[0].fields[0].name, "speed");
}

#[test]
fn load_script_behavior_manifest_without_descriptor_manifest_leaves_fields_empty() {
    // A behaviour manifest with no sibling descriptor manifest still loads:
    // every script simply has no inspector fields.
    let behaviors = load_behavior_manifest_json(
        r#"{"schemaVersion": 1, "behaviors": [
            {"fullName": "Game.Mover", "name": "Mover", "typeId": 1, "callbackMask": 0, "dimension": "general"}
        ]}"#,
    )
    .unwrap();
    assert_eq!(behaviors.len(), 1);
    assert!(behaviors[0].fields.is_empty());
}

#[test]
fn load_script_field_descriptors_reports_absent_when_no_manifest() {
    // No descriptor_manifest.json next to the behaviour manifest: the load is
    // tolerant (empty map) but the status records *why* so the caller can warn.
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().to_path_buf();
    std::fs::create_dir_all(project_dir.join(EDITOR_SCRIPT_OUTPUT_DIR)).unwrap();
    let (fields, status) = load_script_field_descriptors(&project_dir);
    assert!(fields.is_empty());
    assert_eq!(status, DescriptorManifestStatus::Absent);
}

#[test]
fn load_script_field_descriptors_reports_broken_when_manifest_unparseable() {
    // An unparseable descriptor manifest must surface as Broken (not silently
    // empty), naming the path so the user can act.
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().to_path_buf();
    let scripts_dir = project_dir.join(EDITOR_SCRIPT_OUTPUT_DIR);
    std::fs::create_dir_all(&scripts_dir).unwrap();
    std::fs::write(
        scripts_dir.join(DESCRIPTOR_MANIFEST_FILE),
        "{ this is not valid json",
    )
    .unwrap();
    let (fields, status) = load_script_field_descriptors(&project_dir);
    assert!(fields.is_empty());
    assert!(matches!(status, DescriptorManifestStatus::Broken(_)));
}

#[test]
fn descriptor_status_console_is_silent_when_loaded() {
    assert!(descriptor_status_console(&DescriptorManifestStatus::Loaded, true).is_none());
}

#[test]
fn descriptor_status_console_absent_is_silent_without_behaviours() {
    // A never-built project (no behaviours) has nothing to warn about yet.
    assert!(descriptor_status_console(&DescriptorManifestStatus::Absent, false).is_none());
}

#[test]
fn descriptor_status_console_absent_warns_with_behaviours() {
    // Behaviours but no descriptors = stale/partial build -> Warn + remedy.
    let (level, message) =
        descriptor_status_console(&DescriptorManifestStatus::Absent, true).unwrap();
    assert_eq!(level, ConsoleLevel::Warn);
    assert!(message.contains("Build Scripts"));
    assert!(message.contains("descriptor_manifest.json"));
}

#[test]
fn descriptor_status_console_broken_errors_naming_path() {
    let path = PathBuf::from("/proj/scripts-native/descriptor_manifest.json");
    let (level, message) =
        descriptor_status_console(&DescriptorManifestStatus::Broken(path.clone()), true).unwrap();
    assert_eq!(level, ConsoleLevel::Error);
    assert!(message.contains(&path.display().to_string()));
    assert!(message.contains("Build Scripts"));
}

fn open_first_project(project_dir: &Path) -> EditorState {
    let mut state = EditorState::default();
    open_project_into_state(&mut state, project_dir).unwrap();
    state
}

fn scripting_console_levels(state: &EditorState) -> Vec<ConsoleLevel> {
    state
        .snapshot()
        .console_entries
        .iter()
        .filter(|entry| entry.source == "scripting")
        .map(|entry| entry.level)
        .collect()
}

#[test]
fn open_fresh_project_with_scripts_reports_manifest_as_warning() {
    // A freshly scaffolded project ships SampleBehaviour.cs but has never run
    // Build Scripts, so the manifest is missing. That is actionable but not a
    // fault: the console line should be a warning, never an error.
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    scaffold::create_project(
        &project_dir,
        "sample-project",
        scaffold::ScaffoldOptions::default(),
    )
    .unwrap();

    let state = open_first_project(&project_dir);

    assert!(
        state
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.kind == "Script"),
        "fresh scaffold should register at least one Script asset",
    );
    let levels = scripting_console_levels(&state);
    assert!(
        levels.contains(&ConsoleLevel::Warn),
        "expected a Warn scripting entry, got {levels:?}",
    );
    assert!(
        !levels.contains(&ConsoleLevel::Error),
        "manifest-missing must not be reported as an error, got {levels:?}",
    );
}

#[test]
fn open_fresh_project_without_scripts_reports_manifest_as_info() {
    // Remove the scaffold's C# sources before the first open. The registry
    // intentionally preserves the stable asset entry as SourceMissing, but a
    // missing source is not a live script, so the missing manifest is purely
    // informational.
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    scaffold::create_project(
        &project_dir,
        "sample-project",
        scaffold::ScaffoldOptions::default(),
    )
    .unwrap();
    for entry in walk_cs_files(&project_dir.join("assets")) {
        std::fs::remove_file(&entry).unwrap();
    }

    let state = open_first_project(&project_dir);
    let snapshot = state.snapshot();
    let script_assets = snapshot
        .assets
        .iter()
        .filter(|asset| asset.kind == "Script")
        .collect::<Vec<_>>();

    assert!(
        !script_assets.is_empty()
            && script_assets
                .iter()
                .all(|asset| asset.lifecycle_state == AssetLifecycleState::SourceMissing),
        "removed .cs files must remain registry tombstones, not live Script assets",
    );
    let levels = scripting_console_levels(&state);
    assert!(
        levels.contains(&ConsoleLevel::Info),
        "expected an Info scripting entry, got {levels:?}",
    );
    assert!(
        !levels.contains(&ConsoleLevel::Error) && !levels.contains(&ConsoleLevel::Warn),
        "no-scripts manifest-missing must stay informational, got {levels:?}",
    );
}

fn walk_cs_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                out.extend(walk_cs_files(&path));
            } else if path.extension().and_then(|e| e.to_str()) == Some("cs") {
                out.push(path);
            }
        }
    }
    out
}

#[test]
fn open_rejects_startup_world_outside_project() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    scaffold::create_project(
        &project_dir,
        "sample-project",
        scaffold::ScaffoldOptions::default(),
    )
    .unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "sample-project"

[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[build]
startup_world = "../outside.acacia"
"#,
    )
    .unwrap();
    let mut state = EditorState::default();

    let result = open_project_into_state(&mut state, &project_dir);

    assert!(matches!(
        result,
        Err(EditorProjectError::InvalidProjectRelativePath(_))
    ));
}

#[cfg(unix)]
#[test]
fn open_rejects_startup_world_symlink_outside_project() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    scaffold::create_project(
        &project_dir,
        "sample-project",
        scaffold::ScaffoldOptions::default(),
    )
    .unwrap();
    let outside_world = temp.path().join("outside.acacia");
    std::fs::write(&outside_world, "outside").unwrap();
    std::os::unix::fs::symlink(
        &outside_world,
        project_dir.join("assets/worlds/outside-link.acacia"),
    )
    .unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "sample-project"

[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[build]
startup_world = "assets/worlds/outside-link.acacia"
"#,
    )
    .unwrap();
    let mut state = EditorState::default();

    let result = open_project_into_state(&mut state, &project_dir);

    assert!(matches!(
        result,
        Err(EditorProjectError::InvalidProjectRelativePath(_))
    ));
}

#[test]
fn create_rejects_manifest_path() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();

    let result = create_project_into_state(&mut state, temp.path().join("acacia.toml"), None);

    assert!(matches!(result, Err(EditorProjectError::InvalidPath(_))));
}

#[test]
fn create_default_template_scaffolds_csharp_scripts() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("DefaultGame");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();

    assert!(
        project_dir
            .join("assets/scripts/DefaultGame.csproj")
            .exists(),
        "Default template must scaffold a .csproj"
    );
    assert!(
        project_dir
            .join("assets/scripts/SampleBehaviour.cs")
            .exists(),
        "Default template must scaffold SampleBehaviour.cs"
    );
}

#[test]
fn create_2d_template_skips_csharp_scripts() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("TwoDGame");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, Some("2d".to_string())).unwrap();

    assert!(
        !project_dir.join("assets/scripts/TwoDGame.csproj").exists(),
        "2D template must not scaffold a .csproj"
    );
    assert!(
        !project_dir
            .join("assets/scripts/SampleBehaviour.cs")
            .exists(),
        "2D template must not scaffold SampleBehaviour.cs"
    );
    // The 2D manifest opts into the 2D plugin group so the project still
    // opens cleanly after scaffolding.
    assert_eq!(state.snapshot().project_name, "TwoDGame");
}

#[test]
fn editor_load_and_save_canonicalize_script_field_aliases() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path();
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "AliasEditor"
[engine]
version = "0.1.0"
[engine.packages]
enabled = []
[build]
startup_world = "assets/worlds/main.acacia"
"#,
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        r#"[node_file]
id = "10000000-0000-0000-0000-000000000001"
name = "AliasWorld"
format_version = 1

[[node]]
id = "20000000-0000-0000-0000-000000000001"
name = "Root"
order = 0
dimension = "general"

[node.scripts."Game.Player"]
OldSpeed = 3.5
Unknown = 9
"#,
    )
    .unwrap();
    write_alias_script_metadata(project_dir);

    let mut state = EditorState::default();
    open_project_into_state(&mut state, project_dir).unwrap();
    let snapshot = state.snapshot();
    let script = snapshot.nodes[0].scripts["Game.Player"].as_table().unwrap();
    assert_eq!(script["Speed"].as_float(), Some(3.5));
    assert_eq!(script["Unknown"].as_integer(), Some(9));
    assert!(!script.contains_key("OldSpeed"));

    save_project_world_from_state(&state).unwrap();
    let saved = std::fs::read_to_string(project_dir.join("assets/worlds/main.acacia")).unwrap();
    let saved: NodeFile = toml::from_str(&saved).unwrap();
    let script = saved.nodes[0].scripts["Game.Player"].as_table().unwrap();
    assert_eq!(script["Speed"].as_float(), Some(3.5));
    assert_eq!(script["Unknown"].as_integer(), Some(9));
    assert!(!script.contains_key("OldSpeed"));
}

#[test]
fn editor_rejects_ambiguous_script_field_aliases() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path();
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    write_alias_script_metadata(project_dir);
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        r#"[node_file]
id = "30000000-0000-0000-0000-000000000001"
name = "Ambiguous"
format_version = 1

[[node]]
id = "40000000-0000-0000-0000-000000000001"
name = "Root"
order = 0

[node.scripts."Game.Player"]
Speed = 3.5
OldSpeed = 3.5
"#,
    )
    .unwrap();

    let error = load_project_world_file(project_dir, "assets/worlds/main.acacia")
        .expect_err("canonical plus alias must be ambiguous even when values match");
    assert!(
        error.to_string().contains("appears more than once"),
        "unexpected error: {error}"
    );
}

#[test]
fn script_build_canonicalizes_already_open_authored_nodes() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path();
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "LateAliasMetadata"
[engine]
version = "0.1.0"
[engine.packages]
enabled = []
[build]
startup_world = "assets/worlds/main.acacia"
"#,
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        r#"[node_file]
id = "50000000-0000-0000-0000-000000000001"
name = "LateMetadata"
format_version = 1

[[node]]
id = "60000000-0000-0000-0000-000000000001"
name = "Root"
order = 0
dimension = "general"

[node.scripts."Game.Player"]
OldSpeed = 7.5
"#,
    )
    .unwrap();

    let mut state = EditorState::default();
    open_project_into_state(&mut state, project_dir).unwrap();
    assert!(state.snapshot().nodes[0].scripts["Game.Player"]
        .as_table()
        .unwrap()
        .contains_key("OldSpeed"));
    let root_id = state.snapshot().nodes[0].id.clone();
    state.select_node(&root_id);
    state.rename_selected_node("Edited Before Build").unwrap();
    assert!(state.snapshot().can_undo);

    write_alias_script_metadata(project_dir);
    let (behaviors, _) = load_script_behavior_manifest(project_dir).unwrap();
    state.set_script_behavior_manifest(behaviors, None);
    {
        let snapshot = state.snapshot();
        let script = snapshot.nodes[0].scripts["Game.Player"].as_table().unwrap();
        assert_eq!(script["Speed"].as_float(), Some(7.5));
        assert!(!script.contains_key("OldSpeed"));
        assert!(
            !snapshot.can_undo,
            "alias migration must discard history snapshots that contain old keys"
        );
    }
    state.undo();
    assert_eq!(state.snapshot().nodes[0].name, "Edited Before Build");
    save_project_world_from_state(&state).unwrap();
}

#[test]
fn script_build_recanonicalizes_cached_node_asset_sources() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path();
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/node-assets")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "CachedAliasMetadata"
[engine]
version = "0.1.0"
[engine.packages]
enabled = []
[build]
startup_world = "assets/worlds/main.acacia"
"#,
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/node-assets/scripted.acacia"),
        r#"[node_file]
id = "70000000-0000-0000-0000-000000000001"
name = "ScriptedAsset"
format_version = 1

[[node]]
id = "80000000-0000-0000-0000-000000000001"
name = "ScriptedRoot"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts."Game.Player"]
OldSpeed = 2.5
"#,
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        r#"[node_file]
id = "90000000-0000-0000-0000-000000000001"
name = "InstanceWorld"
format_version = 1

[[node]]
id = "a0000000-0000-0000-0000-000000000001"
name = "Instance"
order = 0
dimension = "3d"
instance = "assets/node-assets/scripted.acacia"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#,
    )
    .unwrap();

    let mut state = EditorState::default();
    open_project_into_state(&mut state, project_dir).unwrap();
    assert!(state.expanded_nodes()[0].scripts["Game.Player"]
        .as_table()
        .unwrap()
        .contains_key("OldSpeed"));

    write_alias_script_metadata(project_dir);
    let (behaviors, _) = load_script_behavior_manifest(project_dir).unwrap();
    state.set_script_behavior_manifest(behaviors, None);
    let script = state.expanded_nodes()[0].scripts["Game.Player"]
        .as_table()
        .unwrap();
    assert_eq!(script["Speed"].as_float(), Some(2.5));
    assert!(!script.contains_key("OldSpeed"));
}

#[test]
fn save_project_world_persists_node_edits() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let root_id = state.snapshot().nodes[0].id.clone();
    state.select_node(&root_id);
    state.rename_selected_node("Player").unwrap();
    save_project_world_from_state(&state).unwrap();

    let mut reopened = EditorState::default();
    open_project_into_state(&mut reopened, &project_dir).unwrap();

    assert_eq!(reopened.snapshot().nodes[0].name, "Player");
}

#[test]
fn save_project_world_rejects_missing_roots() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    state.set_nodes(vec![]);
    let result = save_project_world_from_state(&state);

    assert!(matches!(
        result,
        Err(EditorProjectError::State(
            EditorStateError::InvalidRootCount(0)
        ))
    ));
}

#[test]
fn save_project_world_rejects_escaped_world_document_path() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let header = NodeHeader {
        id: Uuid::new_v4(),
        name: "Escaped World".to_string(),
        format_version: 1,
        settings: NodeSettings::default(),
    };
    state.set_world_document("../outside.acacia", &header);
    let result = save_project_world_from_state(&state);

    assert!(matches!(
        result,
        Err(EditorProjectError::InvalidProjectRelativePath(_))
    ));
    assert!(!temp.path().join("outside.acacia").exists());
}

#[cfg(unix)]
#[test]
fn save_project_world_rejects_symlink_world_document_path() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let outside_world = temp.path().join("outside.acacia");
    std::fs::write(&outside_world, "outside").unwrap();
    std::os::unix::fs::symlink(
        &outside_world,
        project_dir.join("assets/worlds/outside-link.acacia"),
    )
    .unwrap();
    let header = NodeHeader {
        id: Uuid::new_v4(),
        name: "Escaped World".to_string(),
        format_version: 1,
        settings: NodeSettings::default(),
    };
    state.set_world_document("assets/worlds/outside-link.acacia", &header);
    let result = save_project_world_from_state(&state);

    assert!(matches!(
        result,
        Err(EditorProjectError::InvalidProjectRelativePath(_))
    ));
    assert_eq!(std::fs::read_to_string(outside_world).unwrap(), "outside");
}

#[test]
fn register_refresh_and_delete_project_asset_update_registry() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    register_project_asset(&mut state, "assets/custom/player.node_asset").unwrap();
    let registered = state
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == "assets/custom/player.node_asset")
        .unwrap();

    let mut reopened = EditorState::default();
    open_project_into_state(&mut reopened, &project_dir).unwrap();
    assert!(reopened
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/player.node_asset"));

    delete_project_asset(&mut reopened, &registered.id).unwrap();
    refresh_project_assets(&mut reopened).unwrap();

    assert!(!reopened
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/player.node_asset"));
}

#[test]
fn refresh_project_assets_registers_node_sources_with_canonical_type() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/node-assets")).unwrap();
    std::fs::write(
        project_dir.join("assets/node-assets/card.acacia"),
        "[node_file]\nid = \"11111111-1111-4111-8111-111111111111\"\nname = \"Card\"\nformat_version = 1\n",
    )
    .unwrap();

    refresh_project_assets(&mut state).unwrap();

    let registry = read_asset_registry(&project_dir.join("assets.registry")).unwrap();
    let entry = registry
        .lookup_by_path("assets/node-assets/card.acacia")
        .expect("Node asset is registered");
    assert_eq!(entry.type_name.as_deref(), Some("Node"));
    let asset = state
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == "assets/node-assets/card.acacia")
        .expect("Node asset appears in the browser");
    assert_eq!(asset.kind, "Node");
}

#[test]
fn refresh_project_assets_normalizes_untyped_node_source_entry() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/node-assets")).unwrap();
    std::fs::write(
        project_dir.join("assets/node-assets/card.acacia"),
        "[node_file]\nid = \"11111111-1111-4111-8111-111111111111\"\nname = \"Card\"\nformat_version = 1\n",
    )
    .unwrap();
    let mut registry = AssetRegistry::new();
    registry.register("assets/node-assets/card.acacia");
    write_asset_registry(&project_dir.join("assets.registry"), &registry).unwrap();

    refresh_project_assets(&mut state).unwrap();

    let registry = read_asset_registry(&project_dir.join("assets.registry")).unwrap();
    let entry = registry
        .lookup_by_path("assets/node-assets/card.acacia")
        .expect("Node asset remains registered");
    assert_eq!(entry.type_name.as_deref(), Some("Node"));
}

#[test]
fn refresh_project_assets_normalizes_node_source_entry_matched_by_key() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        "[node_file]\nid = \"11111111-1111-4111-8111-111111111111\"\nname = \"Main\"\nformat_version = 1\n",
    )
    .unwrap();
    let asset_id = AssetId::new();
    let registry = registry_from_entries(vec![RegistryEntry {
        id: asset_id,
        path: "worlds/main.acacia".to_string(),
        key: AssetKey::project("assets/worlds/main.acacia").ok(),
        type_name: Some("UIDocument".to_string()),
        labels: Vec::new(),
        file_id: None,
    }])
    .unwrap();
    write_asset_registry(&project_dir.join("assets.registry"), &registry).unwrap();

    refresh_project_assets(&mut state).unwrap();

    let registry = read_asset_registry(&project_dir.join("assets.registry")).unwrap();
    let entry = registry
        .lookup_by_path("assets/worlds/main.acacia")
        .expect("existing unprefixed path is canonicalized");
    assert_eq!(entry.id, asset_id);
    assert_eq!(entry.type_name.as_deref(), Some("Node"));
    assert!(registry.lookup_by_path("worlds/main.acacia").is_none());
}

#[test]
fn refresh_project_assets_skips_generated_and_hidden_source_dirs() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, Some("2d".to_string())).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/scripts/obj")).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/scripts/bin")).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/scripts/.cache")).unwrap();
    std::fs::write(
        project_dir.join("assets/scripts/Visible.cs"),
        "class Visible {}",
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/scripts/obj/Generated.cs"),
        "class Generated {}",
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/scripts/bin/Built.cs"),
        "class Built {}",
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/scripts/.cache/Hidden.cs"),
        "class Hidden {}",
    )
    .unwrap();

    refresh_project_assets(&mut state).unwrap();

    let asset_paths = state
        .snapshot()
        .assets
        .into_iter()
        .map(|asset| asset.path)
        .collect::<Vec<_>>();
    assert!(asset_paths.contains(&"assets/scripts/Visible.cs".to_string()));
    assert!(!asset_paths.contains(&"assets/scripts/obj/Generated.cs".to_string()));
    assert!(!asset_paths.contains(&"assets/scripts/bin/Built.cs".to_string()));
    assert!(!asset_paths.contains(&"assets/scripts/.cache/Hidden.cs".to_string()));
}

#[test]
fn register_project_asset_rejects_outside_paths() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let result = register_project_asset(&mut state, "../outside.asset");

    assert!(matches!(
        result,
        Err(EditorProjectError::InvalidAssetPath(_))
    ));
}

#[test]
fn register_project_asset_rejects_registry_unreadable_paths() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();

    assert!(matches!(
        register_project_asset(&mut state, "assets/.."),
        Err(EditorProjectError::InvalidAssetPath(_))
    ));
    assert!(matches!(
        register_project_asset(&mut state, "bad\u{7}path.asset"),
        Err(EditorProjectError::InvalidAssetPath(_))
    ));

    let mut reopened = EditorState::default();
    open_project_into_state(&mut reopened, &project_dir).unwrap();
}

#[test]
fn register_project_asset_normalizes_dot_prefixes_without_escape() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    register_project_asset(&mut state, ".//assets/foo.png").unwrap();
    register_project_asset(&mut state, ".///assets/bar.png").unwrap();
    let snapshot = state.snapshot();

    assert!(snapshot
        .assets
        .iter()
        .any(|asset| asset.path == "assets/foo.png"));
    assert!(snapshot
        .assets
        .iter()
        .any(|asset| asset.path == "assets/bar.png"));
    assert!(!snapshot
        .assets
        .iter()
        .any(|asset| asset.path.starts_with('/')));
}

#[test]
fn register_project_asset_rejects_absolute_like_prefixes() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();

    assert!(matches!(
        register_project_asset(&mut state, "/tmp/foo.png"),
        Err(EditorProjectError::InvalidAssetPath(_))
    ));
    assert!(matches!(
        register_project_asset(&mut state, "C:/foo.png"),
        Err(EditorProjectError::InvalidAssetPath(_))
    ));
}

#[test]
fn delete_selected_project_asset_clears_stale_selection_status() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    register_project_asset(&mut state, "assets/custom/player.node_asset").unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.node_asset")
        .unwrap()
        .id
        .clone();

    state.select_asset(&asset_id);
    delete_project_asset(&mut state, &asset_id).unwrap();
    let snapshot = state.snapshot();

    assert!(snapshot.selected_asset_id.is_empty());
    assert_eq!(snapshot.viewport_status, "Asset selection cleared.");
}

#[test]
fn get_project_asset_by_path_uses_normalized_registry_path() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    register_project_asset(&mut state, ".//assets/custom/player.node_asset").unwrap();
    let asset = get_project_asset_by_path(&state, "assets/custom/player.node_asset")
        .unwrap()
        .unwrap();

    assert_eq!(asset.path, "assets/custom/player.node_asset");
    assert_eq!(asset.name, "player.node_asset");
}

#[test]
fn project_assets_report_import_lifecycle_state() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
    let asset_path = project_dir.join("assets/custom/player.txt");
    std::fs::write(&asset_path, "node_asset-v1").unwrap();
    register_project_asset(&mut state, "assets/custom/player.txt").unwrap();

    let registered = get_project_asset_by_path(&state, "assets/custom/player.txt")
        .unwrap()
        .unwrap();
    assert_eq!(registered.lifecycle_state, AssetLifecycleState::Registered);
    assert!(registered.inspector_fields.iter().any(|field| {
        field.group == "Import" && field.name == "State" && field.value == "Registered"
    }));

    let mut manifest = ImportManifest::new();
    manifest.update(ManifestEntry {
        asset_id: registered.id.parse().unwrap(),
        profile_name: "desktop".to_string(),
        input_fingerprint: input_fingerprint_for_source(&project_dir, &asset_path),
        output_hash: "cached-node_asset-v1".to_string(),
        dependencies: Vec::new(),
    });
    std::fs::create_dir_all(project_dir.join(".acacia-cache")).unwrap();
    std::fs::write(
        project_dir.join(".acacia-cache/import.manifest"),
        manifest.to_toml().unwrap(),
    )
    .unwrap();

    refresh_project_assets(&mut state).unwrap();
    let imported = get_project_asset_by_path(&state, "assets/custom/player.txt")
        .unwrap()
        .unwrap();
    assert_eq!(imported.lifecycle_state, AssetLifecycleState::Imported);

    std::fs::write(&asset_path, "node_asset-changed").unwrap();
    let mut reopened = EditorState::default();
    open_project_into_state(&mut reopened, &project_dir).unwrap();
    let fast_loaded = get_project_asset_by_path(&reopened, "assets/custom/player.txt")
        .unwrap()
        .unwrap();
    assert_eq!(fast_loaded.lifecycle_state, AssetLifecycleState::Imported);

    refresh_project_assets(&mut state).unwrap();
    let stale = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.txt")
        .unwrap()
        .clone();
    assert_eq!(stale.lifecycle_state, AssetLifecycleState::ImportStale);

    std::fs::remove_file(asset_path).unwrap();
    refresh_project_assets(&mut state).unwrap();
    let missing = get_project_asset_by_path(&state, "assets/custom/player.txt")
        .unwrap()
        .unwrap();
    assert_eq!(missing.lifecycle_state, AssetLifecycleState::SourceMissing);
}

#[test]
fn project_assets_prefer_imports_manifest_over_legacy_manifest() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
    let asset_path = project_dir.join("assets/custom/player.txt");
    std::fs::write(&asset_path, "node_asset-v1").unwrap();
    register_project_asset(&mut state, "assets/custom/player.txt").unwrap();
    let registered = get_project_asset_by_path(&state, "assets/custom/player.txt")
        .unwrap()
        .unwrap();

    let mut legacy_manifest = ImportManifest::new();
    legacy_manifest.update(ManifestEntry {
        asset_id: registered.id.parse().unwrap(),
        profile_name: "desktop".to_string(),
        input_fingerprint: "stale-fingerprint".to_string(),
        output_hash: "legacy-output".to_string(),
        dependencies: Vec::new(),
    });
    let mut imports_manifest = ImportManifest::new();
    imports_manifest.update(ManifestEntry {
        asset_id: registered.id.parse().unwrap(),
        profile_name: "desktop".to_string(),
        input_fingerprint: input_fingerprint_for_source(&project_dir, &asset_path),
        output_hash: "new-output".to_string(),
        dependencies: Vec::new(),
    });
    std::fs::create_dir_all(project_dir.join(".acacia-cache/imports")).unwrap();
    std::fs::write(
        project_dir.join(".acacia-cache/import.manifest"),
        legacy_manifest.to_toml().unwrap(),
    )
    .unwrap();
    std::fs::write(
        project_dir.join(".acacia-cache/imports/import.manifest"),
        imports_manifest.to_toml().unwrap(),
    )
    .unwrap();

    refresh_project_assets(&mut state).unwrap();
    let asset = get_project_asset_by_path(&state, "assets/custom/player.txt")
        .unwrap()
        .unwrap();

    assert_eq!(asset.lifecycle_state, AssetLifecycleState::Imported);
}

#[cfg(unix)]
#[test]
fn import_project_asset_rejects_symlink_source_outside_project() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let outside = temp.path().join("outside.txt");
    std::fs::write(&outside, "outside").unwrap();
    std::os::unix::fs::symlink(&outside, project_dir.join("assets/outside-link.txt")).unwrap();

    let result = import_project_asset(&mut state, "assets/outside-link.txt", false);

    assert!(matches!(
        result,
        Err(EditorProjectError::InvalidAssetPath(_))
    ));
}

#[test]
fn reimport_stale_project_assets_deduplicates_subasset_sources() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/multi.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "v1").unwrap();
    let primary_id = AssetId::new();
    let subasset_id = AssetId::new();
    let registry = registry_from_entries(vec![
        RegistryEntry {
            id: primary_id,
            path: "assets/custom/multi.txt".to_string(),
            key: AssetKey::project("assets/custom/multi.txt").ok(),
            type_name: Some("TextAsset".to_string()),
            labels: Vec::new(),
            file_id: None,
        },
        RegistryEntry {
            id: subasset_id,
            path: "assets/custom/multi.txt#child".to_string(),
            key: AssetKey::project("assets/custom/multi.txt#child").ok(),
            type_name: Some("SubAsset".to_string()),
            labels: Vec::new(),
            file_id: None,
        },
    ])
    .unwrap();
    write_asset_registry(&project_dir.join("assets.registry"), &registry).unwrap();
    let mut manifest = ImportManifest::new();
    for asset_id in [primary_id, subasset_id] {
        manifest.update(ManifestEntry {
            asset_id,
            profile_name: "desktop".to_string(),
            input_fingerprint: "stale-fingerprint".to_string(),
            output_hash: "old-output".to_string(),
            dependencies: Vec::new(),
        });
    }
    std::fs::create_dir_all(project_dir.join(".acacia-cache/imports")).unwrap();
    std::fs::write(
        project_dir.join(".acacia-cache/imports/import.manifest"),
        manifest.to_toml().unwrap(),
    )
    .unwrap();
    refresh_project_assets(&mut state).unwrap();

    let imported = reimport_stale_project_assets(&mut state).unwrap();

    assert_eq!(imported.len(), 1);
}

#[test]
fn project_assets_reject_unprefixed_paths() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::write(project_dir.join("assets/player.node_asset"), "node_asset").unwrap();

    assert!(matches!(
        register_project_asset(&mut state, "player.node_asset"),
        Err(EditorProjectError::InvalidAssetPath(_))
    ));
}

#[test]
fn import_project_asset_supports_forced_importer_selection() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/forced.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "forced").unwrap();

    let outcome = import_project_asset_with_options(
        &mut state,
        "assets/custom/forced.txt",
        ProjectImportOptions::new(false).with_importer("copy"),
    )
    .unwrap();

    assert_eq!(outcome.importer_id, "copy");
    assert!(state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/forced.txt"
            && asset.lifecycle_state == AssetLifecycleState::Imported));
}

#[test]
fn import_project_asset_rejects_unsupported_extension_without_registry_entry() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/unsupported.binpack");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "unsupported").unwrap();

    let result = import_project_asset(&mut state, "assets/custom/unsupported.binpack", false);

    assert!(matches!(
        result,
        Err(EditorProjectError::AssetRegistry(
            acacia_asset::AssetRegistryError::Import(_)
        ))
    ));
    let registry = read_asset_registry(&project_dir.join("assets.registry")).unwrap();
    assert!(registry
        .lookup_by_path("assets/custom/unsupported.binpack")
        .is_none());
}

#[test]
fn project_open_ignores_malformed_import_manifest_cache() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    scaffold::create_project(
        &project_dir,
        "sample-project",
        scaffold::ScaffoldOptions::default(),
    )
    .unwrap();
    std::fs::write(
        project_dir.join(".acacia-cache/import.manifest"),
        "not = [toml",
    )
    .unwrap();
    let mut state = EditorState::default();

    open_project_into_state(&mut state, &project_dir).unwrap();

    assert_eq!(state.snapshot().project_name, "sample-project");
}

#[test]
fn move_project_asset_moves_file_and_updates_registry() {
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

    move_project_asset(&mut state, &asset_id, "assets/custom/enemy.node_asset").unwrap();

    assert!(!project_dir.join("assets/custom/player.node_asset").exists());
    assert_eq!(
        std::fs::read_to_string(project_dir.join("assets/custom/enemy.node_asset")).unwrap(),
        "node_asset"
    );
    assert!(state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/enemy.node_asset"));

    let mut reopened = EditorState::default();
    open_project_into_state(&mut reopened, &project_dir).unwrap();
    assert!(reopened
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/enemy.node_asset"));
}

#[test]
fn move_project_asset_updates_same_source_subassets() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/multi.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "multi").unwrap();
    let primary_id = AssetId::new();
    let subasset_id = AssetId::new();
    let registry = registry_from_entries(vec![
        RegistryEntry {
            id: primary_id,
            path: "assets/custom/multi.txt".to_string(),
            key: AssetKey::project("assets/custom/multi.txt").ok(),
            type_name: Some("TextAsset".to_string()),
            labels: Vec::new(),
            file_id: None,
        },
        RegistryEntry {
            id: subasset_id,
            path: "assets/custom/multi.txt#child".to_string(),
            key: AssetKey::project("assets/custom/multi.txt#child").ok(),
            type_name: Some("GeneratedTextAsset".to_string()),
            labels: Vec::new(),
            file_id: None,
        },
    ])
    .unwrap();
    write_asset_registry(&project_dir.join("assets.registry"), &registry).unwrap();
    refresh_project_assets(&mut state).unwrap();

    move_project_asset_journaled(
        &mut state,
        &primary_id.to_string(),
        "assets/custom/renamed.txt",
    )
    .unwrap();

    assert!(!project_dir.join("assets/custom/multi.txt").exists());
    assert_eq!(
        std::fs::read_to_string(project_dir.join("assets/custom/renamed.txt")).unwrap(),
        "multi"
    );
    assert!(state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/renamed.txt"));
    assert!(state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/renamed.txt#child"));
    assert!(!state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/multi.txt#child"));
}

#[test]
fn move_project_asset_creates_missing_target_folders() {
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

    move_project_asset(&mut state, &asset_id, "assets/new-folder/enemy.node_asset").unwrap();

    assert!(!project_dir.join("assets/custom/player.node_asset").exists());
    assert_eq!(
        std::fs::read_to_string(project_dir.join("assets/new-folder/enemy.node_asset")).unwrap(),
        "node_asset"
    );
    assert!(state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/new-folder/enemy.node_asset"));
}

#[test]
fn move_project_asset_rejects_duplicate_target() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
    std::fs::write(
        project_dir.join("assets/custom/player.node_asset"),
        "player",
    )
    .unwrap();
    std::fs::write(project_dir.join("assets/custom/enemy.node_asset"), "enemy").unwrap();
    register_project_asset(&mut state, "assets/custom/player.node_asset").unwrap();
    register_project_asset(&mut state, "assets/custom/enemy.node_asset").unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.node_asset")
        .unwrap()
        .id
        .clone();

    let result = move_project_asset(&mut state, &asset_id, "assets/custom/enemy.node_asset");

    assert!(matches!(
        result,
        Err(EditorProjectError::AssetPathExists(_))
    ));
    assert_eq!(
        std::fs::read_to_string(project_dir.join("assets/custom/player.node_asset")).unwrap(),
        "player"
    );
}

#[test]
fn asset_file_move_batch_rolls_back_completed_moves_on_failure() {
    let temp = tempfile::tempdir().unwrap();
    let first_source = temp.path().join("first.txt");
    let first_target = temp.path().join("moved/first.txt");
    let second_source = temp.path().join("second.txt");
    let second_target = temp.path().join("existing.txt");
    std::fs::write(&first_source, "first").unwrap();
    std::fs::write(&second_source, "second").unwrap();
    std::fs::write(&second_target, "existing").unwrap();

    let result = apply_asset_file_moves([
        AssetFileMove {
            from: first_source.clone(),
            to: first_target.clone(),
        },
        AssetFileMove {
            from: second_source.clone(),
            to: second_target.clone(),
        },
    ]);

    assert!(matches!(
        result,
        Err(EditorProjectError::AssetPathExists(_))
    ));
    assert_eq!(std::fs::read_to_string(&first_source).unwrap(), "first");
    assert!(!first_target.exists());
    assert_eq!(std::fs::read_to_string(&second_source).unwrap(), "second");
    assert_eq!(std::fs::read_to_string(&second_target).unwrap(), "existing");
}

#[test]
fn rename_project_asset_keeps_parent_folder() {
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

    rename_project_asset(&mut state, &asset_id, "hero.node_asset").unwrap();

    assert!(project_dir.join("assets/custom/hero.node_asset").exists());
    assert!(state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/hero.node_asset"));
}

#[test]
fn rename_project_script_asset_renames_matching_csharp_class() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, Some("2d".to_string())).unwrap();
    create_project_script_asset(&mut state, "PlayerController").unwrap();
    state.mark_scripts_saved();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/scripts/PlayerController.cs")
        .unwrap()
        .id
        .clone();

    let operation =
        rename_project_asset_journaled(&mut state, &asset_id, "HeroController.cs").unwrap();

    let renamed_path = project_dir.join("assets/scripts/HeroController.cs");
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

    operation.undo().unwrap();
    let restored_path = project_dir.join("assets/scripts/PlayerController.cs");
    let restored = std::fs::read_to_string(&restored_path).unwrap();
    assert!(restored.contains("class PlayerController"));
    assert!(!renamed_path.exists());

    operation.redo().unwrap();
    let redone = std::fs::read_to_string(&renamed_path).unwrap();
    assert!(redone.contains("class HeroController"));
    assert!(!restored_path.exists());
}

#[test]
fn rename_project_script_asset_warns_when_class_rewrite_is_unsafe() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, Some("2d".to_string())).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/scripts")).unwrap();
    std::fs::write(
        project_dir.join("assets/scripts/PlayerController.cs"),
        "public class DifferentName {}",
    )
    .unwrap();
    register_project_asset(&mut state, "assets/scripts/PlayerController.cs").unwrap();
    state.mark_scripts_saved();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/scripts/PlayerController.cs")
        .unwrap()
        .id
        .clone();

    rename_project_asset_journaled(&mut state, &asset_id, "HeroController.cs").unwrap();

    let renamed =
        std::fs::read_to_string(project_dir.join("assets/scripts/HeroController.cs")).unwrap();
    assert!(renamed.contains("class DifferentName"));
    assert!(state.snapshot().are_scripts_dirty);
    assert!(state.snapshot().console_entries.iter().any(|entry| {
        entry.source == "scripting" && entry.message.contains("left the C# class unchanged")
    }));
}

#[test]
fn delete_project_asset_removes_file_when_present() {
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

    delete_project_asset(&mut state, &asset_id).unwrap();

    assert!(!project_dir.join("assets/custom/player.node_asset").exists());
    assert!(
        get_project_asset_by_path(&state, "assets/custom/player.node_asset")
            .unwrap()
            .is_none()
    );
}

#[test]
fn delete_project_asset_removes_same_source_subassets() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/multi.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "multi").unwrap();
    let primary_id = AssetId::new();
    let subasset_id = AssetId::new();
    let registry = registry_from_entries(vec![
        RegistryEntry {
            id: primary_id,
            path: "assets/custom/multi.txt".to_string(),
            key: AssetKey::project("assets/custom/multi.txt").ok(),
            type_name: Some("TextAsset".to_string()),
            labels: Vec::new(),
            file_id: None,
        },
        RegistryEntry {
            id: subasset_id,
            path: "assets/custom/multi.txt#child".to_string(),
            key: AssetKey::project("assets/custom/multi.txt#child").ok(),
            type_name: Some("GeneratedTextAsset".to_string()),
            labels: Vec::new(),
            file_id: None,
        },
    ])
    .unwrap();
    write_asset_registry(&project_dir.join("assets.registry"), &registry).unwrap();
    refresh_project_assets(&mut state).unwrap();

    let operation = delete_project_asset_journaled(&mut state, &primary_id.to_string()).unwrap();

    assert!(!asset_path.exists());
    assert!(!state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/multi.txt"));
    assert!(!state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/multi.txt#child"));

    operation.undo().unwrap();
    let reopened_registry = read_asset_registry(&project_dir.join("assets.registry")).unwrap();
    let paths = reopened_registry
        .all_entries()
        .iter()
        .map(|entry| entry.path.as_str())
        .collect::<Vec<_>>();
    assert!(asset_path.exists());
    assert!(paths.contains(&"assets/custom/multi.txt"));
    assert!(paths.contains(&"assets/custom/multi.txt#child"));
}

#[test]
fn create_project_script_asset_creates_file_and_registry_entry() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    create_project_script_asset(&mut state, "PlayerController").unwrap();
    let script_path = project_dir.join("assets/scripts/PlayerController.cs");

    assert!(script_path.exists());
    assert!(std::fs::read_to_string(&script_path)
        .unwrap()
        .contains("class PlayerController"));
    assert!(state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/scripts/PlayerController.cs"));
    assert!(state.snapshot().are_scripts_dirty);
}

#[test]
fn create_project_script_asset_rejects_invalid_name() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let result = create_project_script_asset(&mut state, "bad/name");

    assert!(matches!(
        result,
        Err(EditorProjectError::InvalidScriptName(_))
    ));
}

#[test]
fn create_project_script_asset_rejects_repeated_extension() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let result = create_project_script_asset(&mut state, "Player.cs.cs");

    assert!(matches!(
        result,
        Err(EditorProjectError::InvalidScriptName(_))
    ));
    assert!(!project_dir.join("assets/scripts/Player.cs").exists());
}

#[test]
fn create_project_script_asset_rejects_csharp_keywords() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let result = create_project_script_asset(&mut state, "class");

    assert!(matches!(
        result,
        Err(EditorProjectError::InvalidScriptName(_))
    ));
    assert!(!project_dir.join("assets/scripts/class.cs").exists());
}

#[test]
fn script_namespace_from_project_name_is_csharp_valid() {
    assert_eq!(project_script_namespace("123-project"), "Acacia123Project");
    assert_eq!(project_script_namespace("sample-project"), "SampleProject");
}

/// Create a project plus a single unlit material, returning the project dir,
/// state, the material's asset id, and the absolute material source file.
#[cfg(feature = "editor-package-acacia-render")]
fn project_with_material() -> (tempfile::TempDir, EditorState, String, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let (relative_path, asset_id) =
        create_material_asset(&mut state, "metal", [1.0, 1.0, 1.0, 1.0]).unwrap();
    let source_file = project_dir.join(&relative_path);
    assert!(source_file.exists());
    (temp, state, asset_id.to_string(), source_file)
}

#[cfg(feature = "editor-package-acacia-render")]
#[test]
fn material_asset_exposes_editable_material_section() {
    let (_temp, state, asset_id, _file) = project_with_material();
    let asset = state
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.id == asset_id)
        .unwrap();
    let material_rows = asset
        .inspector_fields
        .iter()
        .filter(|field| field.group == "Material")
        .collect::<Vec<_>>();
    // One editable row per unlit descriptor field.
    assert_eq!(material_rows.len(), 5);
    assert!(material_rows.iter().all(|field| field.editable));
    // Section group is "Material", NOT "Asset" (the shell auto-promotes "Asset").
    assert!(material_rows.iter().all(|field| field.group != "Asset"));
    let base_color = material_rows
        .iter()
        .find(|field| field.field_key == "base_color")
        .unwrap();
    assert_eq!(base_color.editor_kind, "color");
    assert_eq!(base_color.value, "1, 1, 1, 1");
    let albedo_texture = material_rows
        .iter()
        .find(|field| field.field_key == "albedo_texture")
        .unwrap();
    assert_eq!(albedo_texture.editor_kind, "asset");
    assert_eq!(albedo_texture.asset_type.as_deref(), Some("Texture"));
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn create_timeline_asset_exposes_timeline_inspector_section() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path = create_timeline_asset(&mut state, "Opening", 8.5).unwrap();
    assert_eq!(relative_path, "assets/timelines/Opening.acaciadata");
    let source = std::fs::read_to_string(project_dir.join(&relative_path)).unwrap();
    assert!(source.contains("type = \"Timeline\""));
    assert!(source.contains("duration = 8.5"));

    let asset = state
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == relative_path)
        .unwrap();
    assert_eq!(asset.kind, "Timeline");
    let rows = asset
        .inspector_fields
        .iter()
        .filter(|field| field.group == "Timeline")
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 6);
    let duration = rows
        .iter()
        .find(|field| field.field_key == "duration")
        .unwrap();
    assert!(duration.editable);
    assert_eq!(duration.value, "8.5");
}

#[test]
fn animation_clip2d_asset_exposes_engine_clip_section_not_data_hint() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let asset_path = project_dir.join("assets/sprites/idle.acaciadata");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(
        &asset_path,
        "type = \"AnimationClip2D\"\n\
         schema = \"acacia.animation_clip_2d.v1\"\n\
         name = \"idle\"\n\
         frame_duration = 0.125\n\
         loop_mode = \"Loop\"\n\
         direction = \"forward\"\n\n\
         [[frames]]\n\
         sprite = \"assets/sprites/hero.png#sprite/idle0\"\n\n\
         [[frames]]\n\
         sprite = \"assets/sprites/hero.png#sprite/idle1\"\n\
         duration = 0.25\n",
    )
    .unwrap();

    let clip_rows = animation_clip_inspector_fields(&project_dir, "assets/sprites/idle.acaciadata");
    assert_eq!(
        clip_rows
            .iter()
            .find(|field| field.name == "Status")
            .unwrap()
            .value,
        "Sprite clip"
    );
    assert_eq!(
        clip_rows
            .iter()
            .find(|field| field.name == "Frames")
            .unwrap()
            .value,
        "2"
    );
    assert_eq!(
        clip_rows
            .iter()
            .find(|field| field.name == "Duration")
            .unwrap()
            .value,
        "0.375 s"
    );
    assert!(clip_rows.iter().any(|field| {
        field.name == "Frame 1" && field.value == "assets/sprites/hero.png#sprite/idle1 (0.25 s)"
    }));

    let data_rows = data_inspector_fields(
        &project_dir,
        "assets/sprites/idle.acaciadata",
        &DataAssetManifest::default(),
    );
    assert!(
        data_rows.is_empty(),
        "engine clip types must not show the generic Build Scripts data hint"
    );
}

#[test]
fn animation_clip3d_asset_exposes_engine_clip_section() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let asset_path = project_dir.join("assets/animations/idle.acaciadata");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(
        &asset_path,
        "type = \"AnimationClip3D\"\n\
         schema = \"acacia.animation_clip_3d.v1\"\n\
         duration = 2.5\n\
         sample_rate = 24.0\n\
         loop_mode = \"Once\"\n",
    )
    .unwrap();

    let rows = animation_clip_inspector_fields(&project_dir, "assets/animations/idle.acaciadata");
    assert_eq!(
        rows.iter()
            .find(|field| field.name == "Status")
            .unwrap()
            .value,
        "Editable animation clip"
    );
    assert_eq!(
        rows.iter()
            .find(|field| field.name == "Duration")
            .unwrap()
            .value,
        "2.5 s"
    );
    assert_eq!(
        rows.iter()
            .find(|field| field.name == "Sample Rate")
            .unwrap()
            .value,
        "24 Hz"
    );
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn set_timeline_duration_rewrites_timeline_file() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let relative_path = create_timeline_asset(&mut state, "Opening", 2.0).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == relative_path)
        .unwrap()
        .id
        .clone();

    set_project_asset_field_journaled(&mut state, &asset_id, "duration", "12.25").unwrap();

    let source = std::fs::read_to_string(project_dir.join(relative_path)).unwrap();
    assert!(source.contains("duration = 12.25"));
    let asset = state
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.id == asset_id)
        .unwrap();
    let duration = asset
        .inspector_fields
        .iter()
        .find(|field| field.group == "Timeline" && field.field_key == "duration")
        .unwrap();
    assert_eq!(duration.value, "12.25");
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn selected_timeline_view_parses_tracks_and_clips() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();

    // No asset selected -> the Timeline panel shows its empty state.
    assert!(selected_timeline_view(&state).is_none());

    // Author a timeline `.acaciadata` with one muted track carrying two clips,
    // then import and select it.
    let relative_path = "assets/timelines/Shot.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
        "type = \"Timeline\"\n\
         duration = 4.0\n\n\
         [[tracks]]\n\
         id = \"t0\"\n\
         name = \"Hero Move\"\n\
         type = \"TransformPosition\"\n\
         binding = \"Hero\"\n\
         muted = true\n\n\
         [[tracks.clips]]\n\
         id = \"c0\"\n\
         start = 0.5\n\
         duration = 1.5\n\n\
         [[tracks.clips]]\n\
         id = \"c1\"\n\
         start = 2.0\n\
         duration = 1.0\n",
    )
    .unwrap();
    let asset_id = import_project_asset(&mut state, relative_path, false).unwrap();
    state.select_asset(&asset_id.to_string());

    let view = selected_timeline_view(&state).expect("selected timeline view");
    assert_eq!(view.asset_name, "Shot.acaciadata");
    assert_eq!(view.context_label, "Timeline Asset");
    assert!(view.editable);
    assert_eq!(view.duration, 4.0);
    assert_eq!(view.tracks.len(), 1);
    assert_eq!(view.tracks[0].id, "t0");
    assert_eq!(view.tracks[0].name, "Hero Move");
    assert_eq!(view.tracks[0].type_name, "TransformPosition");
    assert_eq!(view.tracks[0].binding, "Hero");
    assert_eq!(view.tracks[0].binding_label, "Bound: Hero");
    assert!(view.tracks[0].muted);
    assert!(!view.tracks[0].locked);
    assert_eq!(view.tracks[0].clip_count, 2);
    assert_eq!(view.clips.len(), 2);
    assert_eq!(view.clips[0].id, "c0");
    assert_eq!(view.clips[0].track_id, "t0");
    assert_eq!(view.clips[0].start, 0.5);
    assert_eq!(view.clips[0].duration, 1.5);
    assert_eq!(view.clips[1].id, "c1");
    assert_eq!(view.clips[1].start, 2.0);
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn selected_timeline_view_ignores_animation_clip3d() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path = create_animation_clip_asset(&mut state, "Idle", 2.5, 24.0).unwrap();
    let asset_id = get_project_asset_by_path(&state, &relative_path)
        .expect("asset lookup succeeds")
        .expect("registered animation clip asset")
        .id;
    state.select_asset(&asset_id);

    assert!(
        selected_timeline_view(&state).is_none(),
        "animation clips must not open as fake Timeline sequences"
    );
}

#[test]
fn selected_animation_view_opens_empty_animation_clip3d() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path = create_animation_clip_asset(&mut state, "Idle", 2.5, 24.0).unwrap();
    let asset_id = get_project_asset_by_path(&state, &relative_path)
        .expect("asset lookup succeeds")
        .expect("registered animation clip asset")
        .id;
    state.select_asset(&asset_id);

    let view = selected_animation_view(&state).expect("animation clip view");
    assert_eq!(view.asset_name, "Idle.acaciadata");
    assert_eq!(view.context_label, "Animation Clip3D");
    assert!(view.editable);
    assert_eq!(view.duration, 2.5);
    assert!(view.status_label.contains("0 bone tracks"));
    assert_eq!(view.sample_rate, 24.0);
    assert_eq!(view.clip_kind, "AnimationClip3D");
    assert_eq!(view.lanes.len(), 2);
    assert_eq!(view.lanes[0].group, "Skeleton");
    assert_eq!(view.lanes[0].name, "Bone Tracks");
    assert!(view.lanes[0].keys.is_empty());
    assert_eq!(view.lanes[1].group, "Curves");
}

#[cfg(feature = "editor-package-acacia-animation")]
#[test]
fn selected_animation_view_opens_animation_clip3d_curve_keys() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path = "assets/animations/Move.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
        "type = \"AnimationClip3D\"\n\
         schema = \"acacia.animation_clip_3d.v1\"\n\
         duration = 1.0\n\
         sample_rate = 30.0\n\
         loop_mode = \"Loop\"\n\n\
         [[tracks]]\n\
         bone_index = 0\n\n\
         [tracks.translations]\n\
         interpolation = \"Linear\"\n\n\
         [[tracks.translations.keyframes]]\n\
         time = 0.0\n\
         value = [0.0, 0.0, 0.0]\n\n\
         [[tracks.translations.keyframes]]\n\
         time = 1.0\n\
         value = [2.0, 0.0, 0.0]\n\n\
         [tracks.rotations]\n\
         interpolation = \"Linear\"\n\n\
         [[tracks.rotations.keyframes]]\n\
         time = 0.0\n\
         value = [0.0, 0.0, 0.0, 1.0]\n\n\
         [[tracks.rotations.keyframes]]\n\
         time = 1.0\n\
         value = [0.0, 0.0, 0.7071068, 0.7071068]\n\n\
         [tracks.scales]\n\
         interpolation = \"Step\"\n\n\
         [[tracks.scales.keyframes]]\n\
         time = 0.0\n\
         value = [1.0, 1.0, 1.0]\n\n\
         [[tracks.scales.keyframes]]\n\
         time = 1.0\n\
         value = [1.5, 1.5, 1.5]\n\n\
         [[morph_tracks]]\n\
         target_name = \"Smile\"\n\n\
         [morph_tracks.weights]\n\
         interpolation = \"Linear\"\n\n\
         [[morph_tracks.weights.keyframes]]\n\
         time = 0.0\n\
         value = 0.0\n\n\
         [[morph_tracks.weights.keyframes]]\n\
         time = 1.0\n\
         value = 1.0\n",
    )
    .unwrap();
    let asset_id = import_project_asset(&mut state, relative_path, false).unwrap();
    state.select_asset(&asset_id.to_string());

    let view = selected_animation_view(&state).expect("animation clip view");
    assert_eq!(view.context_label, "Animation Clip3D");
    assert!(view.editable);
    assert_eq!(view.lanes.len(), 4);
    assert_eq!(view.lanes[0].group, "Bone 0");
    assert_eq!(view.lanes[0].name, "Translation");
    assert_eq!(view.lanes[0].value_kind, "Vec3Curve");
    assert_eq!(view.lanes[0].summary, "2 keys");
    assert_eq!(view.lanes[0].keys[1].time, 1.0);
    assert_eq!(view.lanes[0].keys[1].value, "[2, 0, 0]");
    assert_eq!(view.lanes[3].group, "Morph Targets");
    assert_eq!(view.lanes[3].name, "Smile");
    assert_eq!(view.lanes[3].keys[1].value, "1");
    assert!(view.status_label.contains("8 keys"));
}

#[test]
fn selected_animation_view_opens_animation_clip2d_frames() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path = "assets/sprites/idle.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
        "type = \"AnimationClip2D\"\n\
         schema = \"acacia.animation_clip_2d.v1\"\n\
         name = \"idle\"\n\
         frame_duration = 0.125\n\
         loop_mode = \"Loop\"\n\
         direction = \"forward\"\n\n\
         [[frames]]\n\
         sprite = \"assets/sprites/hero.png#sprite/idle0\"\n\n\
         [[frames]]\n\
         sprite = \"assets/sprites/hero.png#sprite/idle1\"\n\
         duration = 0.25\n",
    )
    .unwrap();
    state.set_assets(vec![AssetEntry::new(
        "idle-clip",
        "idle.acaciadata",
        "AnimationClip2D",
        "assets/sprites/idle.acaciadata",
    )
    .with_data_type_name("AnimationClip2D")]);
    state.select_asset("idle-clip");

    let view = selected_animation_view(&state).expect("animation clip view");
    assert_eq!(view.asset_name, "idle.acaciadata");
    assert_eq!(view.context_label, "Animation Clip2D");
    assert!(view.editable);
    assert_eq!(view.duration, 0.375);
    assert_eq!(view.frame_duration, 0.125);
    assert_eq!(view.loop_mode, "Loop");
    assert_eq!(view.direction, "forward");
    assert_eq!(view.clip_kind, "AnimationClip2D");
    assert_eq!(view.lanes.len(), 1);
    assert_eq!(view.lanes[0].group, "SpriteRenderer2D");
    assert_eq!(view.lanes[0].name, "Sprite");
    assert_eq!(view.lanes[0].keys.len(), 2);
    assert_eq!(
        view.lanes[0].keys[0].source,
        "assets/sprites/hero.png#sprite/idle0"
    );
    assert_eq!(view.lanes[0].keys[0].value, "idle0");
    assert_eq!(view.lanes[0].keys[0].time, 0.0);
    assert_eq!(view.lanes[0].keys[1].time, 0.125);
    assert_eq!(view.lanes[0].keys[1].duration, 0.25);
}

#[test]
fn animation_clip2d_sample_rate_edit_rewrites_frame_duration() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path = "assets/sprites/idle.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
        "type = \"AnimationClip2D\"\n\
         schema = \"acacia.animation_clip_2d.v1\"\n\
         name = \"idle\"\n\
         frame_duration = 0.125\n\
         loop_mode = \"Loop\"\n\n\
         [[frames]]\n\
         sprite = \"assets/sprites/hero.png#sprite/idle0\"\n\n\
         [[frames]]\n\
         sprite = \"assets/sprites/hero.png#sprite/idle1\"\n",
    )
    .unwrap();
    let mut registry = AssetRegistry::new();
    let asset_id = registry
        .register_with_type(relative_path, ANIMATION_CLIP_2D_DATA_TYPE)
        .to_string();
    write_asset_registry(&project_dir.join("assets.registry"), &registry).unwrap();
    state.set_assets(load_asset_registry(&project_dir).unwrap());
    state.select_asset(&asset_id);

    let operation =
        animation_clip2d_set_sample_rate(&mut state, &asset_id, "10").expect("edit clip fps");

    assert!(operation.has_effect());
    let text = std::fs::read_to_string(&source).unwrap();
    assert!(text.contains("frame_duration = 0.1"));
    let view = selected_animation_view(&state).expect("animation view after edit");
    assert_eq!(view.sample_rate, 10.0);
    assert_eq!(view.lanes[0].keys[1].time, 0.1);
}

#[cfg(feature = "editor-package-acacia-animation")]
#[test]
fn animation_clip3d_sample_rate_edit_rewrites_sample_rate() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path = create_animation_clip_asset(&mut state, "Idle", 2.5, 24.0).unwrap();
    let asset_id = get_project_asset_by_path(&state, &relative_path)
        .expect("asset lookup succeeds")
        .expect("registered animation clip asset")
        .id;
    state.select_asset(&asset_id);

    let operation =
        animation_clip3d_set_sample_rate(&mut state, &asset_id, "60").expect("edit clip hz");

    assert!(operation.has_effect());
    let text = std::fs::read_to_string(project_dir.join(relative_path)).unwrap();
    assert!(text.contains("sample_rate = 60.0"));
    let view = selected_animation_view(&state).expect("animation view after edit");
    assert_eq!(view.sample_rate, 60.0);
}

#[test]
fn animation_clip3d_sample_rate_edit_rolls_back_when_reimport_fails() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path = "assets/animations/broken.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
        "type = \"AnimationClip3D\"\n\
         schema = \"acacia.animation_clip_3d.v1\"\n\
         duration = 1.0\n\
         sample_rate = 24.0\n\
         loop_mode = \"Loop\"\n\n\
         [[tracks]]\n\
         bone_index = 0\n\n\
         [tracks.translations]\n\
         interpolation = \"Linear\"\n\n\
         [[tracks.translations.keyframes]]\n\
         time = 0.0\n\
         value = [0.0, 0.0, 0.0]\n",
    )
    .unwrap();
    let mut registry = AssetRegistry::new();
    let asset_id = registry
        .register_with_type(relative_path, ANIMATION_CLIP_3D_DATA_TYPE)
        .to_string();
    write_asset_registry(&project_dir.join("assets.registry"), &registry).unwrap();
    state.set_assets(load_asset_registry(&project_dir).unwrap());

    let err = animation_clip3d_set_sample_rate(&mut state, &asset_id, "60").unwrap_err();

    assert!(matches!(err, EditorProjectError::AssetRegistry(_)));
    let text = std::fs::read_to_string(&source).unwrap();
    assert!(text.contains("sample_rate = 24.0"));
    assert!(!text.contains("sample_rate = 60.0"));
}

#[test]
fn animation_clip2d_key_duration_edit_rewrites_frame_table() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path = "assets/sprites/idle.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
        "type = \"AnimationClip2D\"\n\
         schema = \"acacia.animation_clip_2d.v1\"\n\
         name = \"idle\"\n\
         frame_duration = 0.125\n\
         loop_mode = \"Loop\"\n\n\
         [[frames]]\n\
         sprite = \"assets/sprites/hero.png#sprite/idle0\"\n\n\
         [[frames]]\n\
         sprite = \"assets/sprites/hero.png#sprite/idle1\"\n",
    )
    .unwrap();
    let mut registry = AssetRegistry::new();
    let asset_id = registry
        .register_with_type(relative_path, ANIMATION_CLIP_2D_DATA_TYPE)
        .to_string();
    write_asset_registry(&project_dir.join("assets.registry"), &registry).unwrap();
    state.set_assets(load_asset_registry(&project_dir).unwrap());
    state.select_asset(&asset_id);

    let operation = animation_clip2d_set_key_duration(&mut state, &asset_id, 1, "0.25")
        .expect("edit key duration");

    assert!(operation.has_effect());
    let text = std::fs::read_to_string(&source).unwrap();
    assert!(text.contains("duration = 0.25"));
    let view = selected_animation_view(&state).expect("animation view after edit");
    assert_eq!(view.lanes[0].keys[1].duration, 0.25);
    assert_eq!(view.duration, 0.375);
}

#[test]
fn animation_clip2d_timing_edits_reject_invalid_values() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path = "assets/sprites/idle.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
        "type = \"AnimationClip2D\"\n\
         schema = \"acacia.animation_clip_2d.v1\"\n\
         name = \"idle\"\n\
         frame_duration = 0.125\n\
         loop_mode = \"Loop\"\n\n\
         [[frames]]\n\
         sprite = \"assets/sprites/hero.png#sprite/idle0\"\n",
    )
    .unwrap();
    let mut registry = AssetRegistry::new();
    let asset_id = registry
        .register_with_type(relative_path, ANIMATION_CLIP_2D_DATA_TYPE)
        .to_string();
    write_asset_registry(&project_dir.join("assets.registry"), &registry).unwrap();
    state.set_assets(load_asset_registry(&project_dir).unwrap());

    let fps_err = animation_clip2d_set_sample_rate(&mut state, &asset_id, "0").unwrap_err();
    assert!(matches!(
        fps_err,
        EditorProjectError::InvalidAnimationClipEdit(_)
    ));
    let key_err = animation_clip2d_set_key_duration(&mut state, &asset_id, 4, "0.1").unwrap_err();
    assert!(matches!(
        key_err,
        EditorProjectError::InvalidAnimationClipEdit(_)
    ));
    let duration_err =
        animation_clip2d_set_key_duration(&mut state, &asset_id, 0, "-1").unwrap_err();
    assert!(matches!(
        duration_err,
        EditorProjectError::InvalidAnimationClipEdit(_)
    ));
}

#[test]
fn selected_animation_view_opens_animator2d_bound_clip_from_node_selection() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path = "assets/sprites/goblin__idle_down.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
        "type = \"AnimationClip2D\"\n\
         schema = \"acacia.animation_clip_2d.v1\"\n\
         name = \"goblin_idle_down\"\n\
         frame_duration = 0.125\n\
         loop_mode = \"Loop\"\n\
         direction = \"forward\"\n\n\
         [[frames]]\n\
         sprite = \"assets/sprites/goblin.png#sprite/idle_down_0\"\n\n\
         [[frames]]\n\
         sprite = \"assets/sprites/goblin.png#sprite/idle_down_1\"\n",
    )
    .unwrap();
    state.set_assets(vec![AssetEntry::new(
        "idle-clip",
        "goblin__idle_down.acaciadata",
        "AnimationClip2D",
        "assets/sprites/goblin__idle_down.acaciadata",
    )
    .with_data_type_name("AnimationClip2D")]);

    let mut animator = toml::Table::new();
    animator.insert(
        "Clip".to_string(),
        toml::Value::String("idle-clip".to_string()),
    );
    let mut node = Node::new_with_dimension("goblin-node", "goblin_24153", NodeDimension::D2);
    node.components
        .insert("Animator2D".to_string(), toml::Value::Table(animator));
    state.set_nodes(vec![node]);
    state.select_node("goblin-node");

    let view = selected_animation_view(&state).expect("node-bound animation view");
    assert_eq!(view.asset_id, "idle-clip");
    assert_eq!(view.asset_name, "goblin__idle_down.acaciadata");
    assert_eq!(view.context_label, "Animator2D: goblin_24153");
    assert_eq!(view.status_label, "Node-bound sprite clip · 2 keys");
    assert!(!view.editable);
    assert_eq!(view.lanes.len(), 1);
    assert_eq!(view.lanes[0].name, "Sprite");
    assert_eq!(view.lanes[0].keys.len(), 2);
    assert_eq!(
        view.lanes[0].keys[0].source,
        "assets/sprites/goblin.png#sprite/idle_down_0"
    );
    assert_eq!(view.lanes[0].keys[0].value, "idle_down_0");
}

#[test]
fn selected_animation_view_reports_missing_animator2d_clip_asset() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();

    let mut animator = toml::Table::new();
    animator.insert(
        "Clip".to_string(),
        toml::Value::String("missing-clip".to_string()),
    );
    let mut node = Node::new_with_dimension("goblin-node", "goblin_24153", NodeDimension::D2);
    node.components
        .insert("Animator2D".to_string(), toml::Value::Table(animator));
    state.set_nodes(vec![node]);
    state.select_node("goblin-node");

    let view = selected_animation_view(&state).expect("missing clip view");
    assert_eq!(view.asset_id, "missing-clip");
    assert_eq!(view.asset_name, "goblin_24153");
    assert_eq!(view.context_label, "Animator2D");
    assert!(view
        .status_label
        .contains("Animator2D clip asset not found: missing-clip"));
    assert!(view.lanes.is_empty());
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn parse_timeline_tracks_clip_count_matches_surfaced_clips() {
    // A hand-edited document may put non-table junk into a `clips` array. The
    // per-track badge must count only the clips actually surfaced, so the
    // gutter count never disagrees with the clip list or inspector total.
    let table = "duration = 1.0\n\
         [[tracks]]\n\
         id = \"t0\"\n\
         clips = [ { id = \"c0\", start = 0.0, duration = 0.5 }, 7, \"junk\" ]\n"
        .parse::<toml::Table>()
        .unwrap();

    let (tracks, clips) = parse_timeline_tracks(&table);

    assert_eq!(tracks.len(), 1);
    assert_eq!(clips.len(), 1, "only the one valid table clip is surfaced");
    assert_eq!(
        tracks[0].clip_count,
        clips.len(),
        "badge count must match the surfaced clip list, ignoring non-table junk"
    );
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn timeline_inspector_duration_preserves_authored_precision() {
    // The inspector formats the duration from f64 so the displayed value
    // matches the value authored on disk; an f32 round-trip would truncate
    // 1234.5678 to 1234.5677.
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path = "assets/timelines/Precise.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, "type = \"Timeline\"\nduration = 1234.5678\n").unwrap();
    import_project_asset(&mut state, relative_path, false).unwrap();

    let asset = state
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == relative_path)
        .unwrap();
    let duration = asset
        .inspector_fields
        .iter()
        .find(|field| field.group == "Timeline" && field.field_key == "duration")
        .unwrap();
    assert_eq!(duration.value, "1234.5678");
}

/// Create a project plus an empty timeline asset, returning its asset id and
/// the absolute source path for the structural-edit tests.
#[cfg(feature = "editor-package-acacia-timeline")]
fn project_with_empty_timeline() -> (tempfile::TempDir, EditorState, String, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let relative_path = create_timeline_asset(&mut state, "Edit", 10.0).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == relative_path)
        .unwrap()
        .id
        .clone();
    let source_file = project_dir.join(&relative_path);
    (temp, state, asset_id, source_file)
}

/// Re-read a timeline source file and parse its tracks/clips, the same view
/// the panel and inspector see.
#[cfg(feature = "editor-package-acacia-timeline")]
fn read_timeline_tracks(source_file: &Path) -> (Vec<TimelineTrackView>, Vec<TimelineClipView>) {
    let text = std::fs::read_to_string(source_file).unwrap();
    let table = text.parse::<toml::Table>().unwrap();
    parse_timeline_tracks(&table)
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn sample_timeline_table_evaluates_transform_position_curve() {
    let document = r#"
type = "Timeline"
schema = "acacia.timeline.v1"
duration = 4.0
bindings = [{ id = "Cube", kind = "Entity", required = true }]

[[tracks]]
id = "t-pos"
name = "Move"
type = "TransformPosition"
binding = "Cube"

[[tracks.clips]]
id = "c0"
start = 0.0
duration = 4.0
interpolation = "Linear"
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }, { time = 4.0, value = [0.0, 2.0, 0.0] }]
"#;
    let table = document.parse::<toml::Table>().unwrap();

    // Midpoint of the clip: half-way up the linear +Y ramp.
    let middle = sample_timeline_table(&table, 2.0);
    assert_eq!(middle.len(), 1);
    assert_eq!(middle[0].node, "Cube");
    match &middle[0].value {
        TimelineSampleValue::Position(position) => {
            assert!(
                (position[1] - 1.0).abs() < 1e-5,
                "y at t=2 is {}",
                position[1]
            );
            assert!(position[0].abs() < 1e-5 && position[2].abs() < 1e-5);
        }
        other => panic!("expected a position sample, got {other:?}"),
    }

    // Clip start: the authored rest pose (keyframe 0).
    match sample_timeline_table(&table, 0.0).as_slice() {
        [edit] => match &edit.value {
            TimelineSampleValue::Position(position) => assert!(position[1].abs() < 1e-5),
            other => panic!("expected a position sample, got {other:?}"),
        },
        other => panic!("expected one edit at t=0, got {}", other.len()),
    }

    // The clip span is half-open `[0, 4)`: at and past its end no clip is
    // active, so the node keeps its authored value (no edit emitted).
    assert!(sample_timeline_table(&table, 4.0).is_empty());
    assert!(sample_timeline_table(&table, 9.0).is_empty());
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn sample_timeline_table_skips_muted_and_unbound_tracks() {
    let document = r#"
type = "Timeline"
schema = "acacia.timeline.v1"
duration = 2.0

[[tracks]]
id = "t-muted"
name = "Muted"
type = "TransformPosition"
binding = "Cube"
muted = true

[[tracks.clips]]
id = "c0"
start = 0.0
duration = 2.0
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }, { time = 2.0, value = [1.0, 0.0, 0.0] }]

[[tracks]]
id = "t-unbound"
name = "Unbound"
type = "TransformScale"

[[tracks.clips]]
id = "c1"
start = 0.0
duration = 2.0
keyframes = [{ time = 0.0, value = [1.0, 1.0, 1.0] }, { time = 2.0, value = [2.0, 2.0, 2.0] }]
"#;
    let table = document.parse::<toml::Table>().unwrap();
    assert!(
        sample_timeline_table(&table, 1.0).is_empty(),
        "a muted track and a binding-less track produce no preview edits"
    );
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn sample_timeline_table_evaluates_rotation_quaternion() {
    let document = r#"
type = "Timeline"
schema = "acacia.timeline.v1"
duration = 2.0

[[tracks]]
id = "t-rot"
name = "Spin"
type = "TransformRotation"
binding = "Cube"

[[tracks.clips]]
id = "c0"
start = 0.0
duration = 2.0
interpolation = "Linear"
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0, 1.0] }, { time = 2.0, value = [0.0, 0.0, 0.0, 1.0] }]
"#;
    let table = document.parse::<toml::Table>().unwrap();
    match sample_timeline_table(&table, 1.0).as_slice() {
        [edit] => match &edit.value {
            // Identity-to-identity slerp stays a unit quaternion at w = 1.
            TimelineSampleValue::Rotation(rotation) => {
                assert!((rotation[3] - 1.0).abs() < 1e-5, "w is {}", rotation[3]);
            }
            other => panic!("expected a rotation sample, got {other:?}"),
        },
        other => panic!("expected one rotation edit, got {}", other.len()),
    }
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn sample_timeline_table_weight_blends_same_component_tracks() {
    // Two TransformPosition tracks drive the same node's position. At t=2 the
    // first samples y=2, the second y=4, both at weight 1. The runtime's
    // TimelineBlendCoordinator weight-averages them (y=3); the preview must
    // match that rather than last-write-wins (which would show y=4).
    let document = r#"
type = "Timeline"
schema = "acacia.timeline.v1"
duration = 4.0

[[tracks]]
id = "t-a"
name = "Lift A"
type = "TransformPosition"
binding = "Cube"

[[tracks.clips]]
id = "a0"
start = 0.0
duration = 4.0
interpolation = "Linear"
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }, { time = 4.0, value = [0.0, 4.0, 0.0] }]

[[tracks]]
id = "t-b"
name = "Lift B"
type = "TransformPosition"
binding = "Cube"

[[tracks.clips]]
id = "b0"
start = 0.0
duration = 4.0
interpolation = "Linear"
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }, { time = 4.0, value = [0.0, 8.0, 0.0] }]
"#;
    let table = document.parse::<toml::Table>().unwrap();
    match sample_timeline_table(&table, 2.0).as_slice() {
        [edit] => {
            assert_eq!(edit.node, "Cube");
            match &edit.value {
                TimelineSampleValue::Position(position) => assert!(
                    (position[1] - 3.0).abs() < 1e-5,
                    "two position tracks must weight-blend to y=3, got {}",
                    position[1]
                ),
                other => panic!("expected a position sample, got {other:?}"),
            }
        }
        other => panic!("expected one pooled position edit, got {}", other.len()),
    }
}

#[cfg(feature = "editor-package-acacia-timeline")]
fn scene_node(name: &str, transform_3d: Option<acacia_node::Transform3DData>) -> NodeData {
    NodeData {
        id: Uuid::new_v4(),
        name: name.to_string(),
        order: 0,
        parent: None,
        dimension: Some(
            if transform_3d.is_some() {
                "3d"
            } else {
                "general"
            }
            .to_string(),
        ),
        transform_3d,
        transform_2d: None,
        components: toml::Table::new(),
        scripts: toml::Table::new(),
        instance: None,
        overrides: None,
    }
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn apply_timeline_sample_patches_only_named_components() {
    let mut scene = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x1),
            name: "Scene".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![
            scene_node(
                "Cube",
                Some(acacia_node::Transform3DData {
                    position: [0.0, 0.0, 0.0],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0, 1.0, 1.0],
                }),
            ),
            scene_node("Floor", None),
        ],
    };
    let edits = vec![
        TimelineSampleEdit {
            node: "Cube".to_string(),
            value: TimelineSampleValue::Position([0.0, 2.0, 0.0]),
        },
        // No node named "Ghost": this edit must be dropped, not panic.
        TimelineSampleEdit {
            node: "Ghost".to_string(),
            value: TimelineSampleValue::Scale([9.0, 9.0, 9.0]),
        },
    ];
    apply_timeline_sample(&mut scene, &edits);

    let cube = &scene.nodes[0].transform_3d.as_ref().unwrap();
    assert_eq!(cube.position, [0.0, 2.0, 0.0], "position track applied");
    assert_eq!(cube.rotation, [0.0, 0.0, 0.0, 1.0], "rotation untouched");
    assert_eq!(cube.scale, [1.0, 1.0, 1.0], "scale untouched");
    // The general node never grows a 3D transform table.
    assert!(scene.nodes[1].transform_3d.is_none());
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn apply_timeline_sample_skips_ambiguous_names() {
    let mut scene = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x1),
            name: "Scene".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![
            scene_node(
                "Cube",
                Some(acacia_node::Transform3DData {
                    position: [0.0, 0.0, 0.0],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0, 1.0, 1.0],
                }),
            ),
            scene_node(
                "Cube",
                Some(acacia_node::Transform3DData {
                    position: [5.0, 5.0, 5.0],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0, 1.0, 1.0],
                }),
            ),
        ],
    };
    let edits = vec![TimelineSampleEdit {
        node: "Cube".to_string(),
        value: TimelineSampleValue::Position([0.0, 2.0, 0.0]),
    }];
    apply_timeline_sample(&mut scene, &edits);
    // Neither duplicate-named node is moved -- an ambiguous binding is unsafe.
    assert_eq!(
        scene.nodes[0].transform_3d.as_ref().unwrap().position,
        [0.0, 0.0, 0.0]
    );
    assert_eq!(
        scene.nodes[1].transform_3d.as_ref().unwrap().position,
        [5.0, 5.0, 5.0]
    );
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn timeline_add_track_and_clip_round_trip() {
    let (_temp, mut state, asset_id, source_file) = project_with_empty_timeline();

    let (op, track_id) =
        timeline_add_track(&mut state, &asset_id, "Hero Move", "TransformPosition").unwrap();
    assert!(op.has_effect());
    let (tracks, _) = read_timeline_tracks(&source_file);
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0].id, track_id);
    assert_eq!(tracks[0].name, "Hero Move");
    assert_eq!(tracks[0].type_name, "TransformPosition");
    assert!(!tracks[0].muted);
    assert!(!tracks[0].locked);

    let (_op, clip_id) = timeline_add_clip(&mut state, &asset_id, &track_id, 2.0, 3.5).unwrap();
    let (tracks, clips) = read_timeline_tracks(&source_file);
    assert_eq!(tracks[0].clip_count, 1);
    assert_eq!(clips.len(), 1);
    assert_eq!(clips[0].id, clip_id);
    assert_eq!(clips[0].track_id, track_id);
    assert_eq!(clips[0].start, 2.0);
    assert_eq!(clips[0].duration, 3.5);

    // The sibling inline collections written after `tracks` must stay at the
    // document root: converting `tracks = []` to a `[[tracks]]` section in
    // place would otherwise capture `markers`/`groups` into the last track.
    let table = std::fs::read_to_string(&source_file)
        .unwrap()
        .parse::<toml::Table>()
        .unwrap();
    for key in ["bindings", "markers", "groups"] {
        assert!(
            table.get(key).and_then(toml::Value::as_array).is_some(),
            "root collection '{key}' must survive a track edit"
        );
    }
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn timeline_add_clip_rejects_non_transform_track_type() {
    // A clip on a non-transform track would be written with no payload keys
    // and the strict runtime loader would reject the whole asset. The editor
    // must refuse rather than emit an unloadable file. (The asset stays
    // untouched because the journaled edit only writes on `Ok`.)
    let (_temp, mut state, asset_id, source_file) = project_with_empty_timeline();
    let (_op, track_id) =
        timeline_add_track(&mut state, &asset_id, "Trigger", "Activation").unwrap();
    let before = std::fs::read_to_string(&source_file).unwrap();

    let result = timeline_add_clip(&mut state, &asset_id, &track_id, 0.0, 1.0);
    assert!(
        matches!(result, Err(EditorProjectError::InvalidTimelineEdit(_))),
        "adding a clip to an Activation track must be rejected, got {result:?}"
    );
    assert_eq!(
        std::fs::read_to_string(&source_file).unwrap(),
        before,
        "a rejected clip must not mutate the asset"
    );
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn timeline_move_and_trim_clip_update_timing() {
    let (_temp, mut state, asset_id, source_file) = project_with_empty_timeline();
    let (_op, track_id) =
        timeline_add_track(&mut state, &asset_id, "Cam", "TransformPosition").unwrap();
    let (_op, clip_id) = timeline_add_clip(&mut state, &asset_id, &track_id, 1.0, 2.0).unwrap();

    timeline_move_clip(&mut state, &asset_id, &track_id, &clip_id, 4.0).unwrap();
    let (_t, clips) = read_timeline_tracks(&source_file);
    assert_eq!(clips[0].start, 4.0);
    assert_eq!(clips[0].duration, 2.0, "move leaves duration intact");

    timeline_trim_clip(&mut state, &asset_id, &track_id, &clip_id, 4.5, 0.75).unwrap();
    let (_t, clips) = read_timeline_tracks(&source_file);
    assert_eq!(clips[0].start, 4.5);
    assert_eq!(clips[0].duration, 0.75);
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn timeline_remove_clip_and_track() {
    let (_temp, mut state, asset_id, source_file) = project_with_empty_timeline();
    let (_op, track_id) =
        timeline_add_track(&mut state, &asset_id, "A", "TransformPosition").unwrap();
    let (_op, clip_a) = timeline_add_clip(&mut state, &asset_id, &track_id, 0.0, 1.0).unwrap();
    let (_op, clip_b) = timeline_add_clip(&mut state, &asset_id, &track_id, 2.0, 1.0).unwrap();

    timeline_remove_clip(&mut state, &asset_id, &track_id, &clip_a).unwrap();
    let (_t, clips) = read_timeline_tracks(&source_file);
    assert_eq!(clips.len(), 1);
    assert_eq!(clips[0].id, clip_b, "removing clip_a leaves clip_b");

    timeline_remove_track(&mut state, &asset_id, &track_id).unwrap();
    let (tracks, clips) = read_timeline_tracks(&source_file);
    assert!(tracks.is_empty());
    assert!(
        clips.is_empty(),
        "removing the track drops its remaining clip"
    );
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn timeline_add_and_remove_marker() {
    let (_temp, mut state, asset_id, source_file) = project_with_empty_timeline();
    let (_op, marker_id) = timeline_add_marker(&mut state, &asset_id, "Beat", 3.0).unwrap();

    let table = std::fs::read_to_string(&source_file)
        .unwrap()
        .parse::<toml::Table>()
        .unwrap();
    let markers = table
        .get("markers")
        .and_then(toml::Value::as_array)
        .unwrap();
    assert_eq!(markers.len(), 1);
    assert_eq!(
        markers[0].get("id").and_then(toml::Value::as_str),
        Some(marker_id.as_str())
    );
    assert_eq!(
        markers[0].get("name").and_then(toml::Value::as_str),
        Some("Beat")
    );

    timeline_remove_marker(&mut state, &asset_id, &marker_id).unwrap();
    let table = std::fs::read_to_string(&source_file)
        .unwrap()
        .parse::<toml::Table>()
        .unwrap();
    // Removing the last marker empties the array-of-tables, which serializes
    // to nothing; an absent key is equivalent to an empty marker list.
    let markers = table.get("markers").and_then(toml::Value::as_array);
    assert!(markers.map_or(true, |m| m.is_empty()), "no markers remain");
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn timeline_clip_edit_undo_and_redo_restore_bytes() {
    let (_temp, mut state, asset_id, source_file) = project_with_empty_timeline();
    let (_op, track_id) =
        timeline_add_track(&mut state, &asset_id, "A", "TransformPosition").unwrap();
    let (_op, clip_id) = timeline_add_clip(&mut state, &asset_id, &track_id, 1.0, 2.0).unwrap();

    let before = std::fs::read(&source_file).unwrap();
    let op = timeline_move_clip(&mut state, &asset_id, &track_id, &clip_id, 5.0).unwrap();
    let after = std::fs::read(&source_file).unwrap();
    assert_ne!(before, after);
    assert!(op.has_effect());

    op.undo().unwrap();
    assert_eq!(
        std::fs::read(&source_file).unwrap(),
        before,
        "undo restores the pre-move bytes"
    );

    op.redo().unwrap();
    assert_eq!(
        std::fs::read(&source_file).unwrap(),
        after,
        "redo reapplies the move"
    );
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn timeline_add_track_preserves_existing_tracks_and_comments() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let relative_path = "assets/timelines/Hand.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
        "type = \"Timeline\"\n\
         duration = 4.0\n\n\
         # keep this comment\n\
         [[tracks]]\n\
         id = \"t0\"\n\
         name = \"Existing\"\n\
         type = \"TransformPosition\"\n\
         muted = false\n\
         locked = false\n\n\
         [[tracks.clips]]\n\
         id = \"c0\"\n\
         start = 0.0\n\
         duration = 1.0\n",
    )
    .unwrap();
    let asset_id = import_project_asset(&mut state, relative_path, false)
        .unwrap()
        .to_string();

    timeline_add_track(&mut state, &asset_id, "Added", "Opacity").unwrap();

    let text = std::fs::read_to_string(&source).unwrap();
    assert!(text.contains("# keep this comment"), "comment preserved");
    assert!(text.contains("id = \"t0\""));
    assert!(text.contains("name = \"Existing\""));
    let (tracks, clips) = read_timeline_tracks(&source);
    assert_eq!(tracks.len(), 2);
    assert_eq!(tracks[0].id, "t0");
    assert_eq!(tracks[1].name, "Added");
    assert_eq!(tracks[1].type_name, "Opacity");
    assert_eq!(
        clips.len(),
        1,
        "existing clip preserved, new track has none"
    );
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn timeline_edits_reject_invalid_targets_and_values() {
    let (_temp, mut state, asset_id, _source) = project_with_empty_timeline();
    let (_op, track_id) =
        timeline_add_track(&mut state, &asset_id, "A", "TransformPosition").unwrap();

    let err = timeline_add_clip(&mut state, &asset_id, "missing-track", 0.0, 1.0).unwrap_err();
    assert!(matches!(
        err,
        EditorProjectError::TimelineTrackNotFound { .. }
    ));

    let err =
        timeline_move_clip(&mut state, &asset_id, &track_id, "missing-clip", 1.0).unwrap_err();
    assert!(matches!(
        err,
        EditorProjectError::TimelineClipNotFound { .. }
    ));

    let (_op, clip_id) = timeline_add_clip(&mut state, &asset_id, &track_id, 0.0, 1.0).unwrap();
    let err = timeline_move_clip(&mut state, &asset_id, &track_id, &clip_id, -1.0).unwrap_err();
    assert!(matches!(err, EditorProjectError::InvalidTimelineEdit(_)));

    let err = timeline_add_clip(&mut state, &asset_id, &track_id, 0.0, 0.0).unwrap_err();
    assert!(matches!(err, EditorProjectError::InvalidTimelineEdit(_)));
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn timeline_edit_rejects_non_timeline_asset() {
    let (_temp, mut state, asset_id, _source) = project_with_material();
    let err = timeline_add_track(&mut state, &asset_id, "X", "TransformPosition").unwrap_err();
    assert!(matches!(err, EditorProjectError::NotEditableDataAsset(_)));
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn timeline_move_clip_to_same_start_is_no_op() {
    let (_temp, mut state, asset_id, _source) = project_with_empty_timeline();
    let (_op, track_id) =
        timeline_add_track(&mut state, &asset_id, "A", "TransformPosition").unwrap();
    let (_op, clip_id) = timeline_add_clip(&mut state, &asset_id, &track_id, 2.0, 1.0).unwrap();

    let op = timeline_move_clip(&mut state, &asset_id, &track_id, &clip_id, 2.0).unwrap();
    assert!(
        !op.has_effect(),
        "moving a clip to its current start changes nothing"
    );
}

#[cfg(feature = "editor-package-acacia-render")]
#[test]
fn set_asset_field_rewrites_material_file() {
    let (_temp, mut state, asset_id, source_file) = project_with_material();
    let before = std::fs::read_to_string(&source_file).unwrap();
    assert!(before.contains("type = \"acacia.material.unlit\""));

    let op = set_project_asset_field_journaled(&mut state, &asset_id, "base_color", "1, 0, 0, 1")
        .unwrap();
    assert!(op.has_effect());

    let after = std::fs::read_to_string(&source_file).unwrap();
    // The edited key is rewritten and the type header (and the rest) is kept.
    assert!(after.contains("base_color = [1.0, 0.0, 0.0, 1.0]"));
    assert!(after.contains("type = \"acacia.material.unlit\""));
    assert!(after.contains("alpha_mode = \"opaque\""));
}

#[cfg(feature = "editor-package-acacia-render")]
#[test]
fn set_asset_field_can_set_absent_key() {
    let (_temp, mut state, asset_id, source_file) = project_with_material();
    // `tiling` is absent from a freshly-created unlit material.
    assert!(!std::fs::read_to_string(&source_file)
        .unwrap()
        .contains("tiling"));

    set_project_asset_field_journaled(&mut state, &asset_id, "tiling", "2, 3").unwrap();

    let after = std::fs::read_to_string(&source_file).unwrap();
    assert!(after.contains("tiling = [2.0, 3.0]"));
}

#[cfg(feature = "editor-package-acacia-render")]
#[test]
fn set_asset_field_undo_restores_exact_prior_bytes() {
    let (_temp, mut state, asset_id, source_file) = project_with_material();
    let before = std::fs::read(&source_file).unwrap();

    let op =
        set_project_asset_field_journaled(&mut state, &asset_id, "base_color", "0.2, 0.4, 0.6, 1")
            .unwrap();
    let after_edit = std::fs::read(&source_file).unwrap();
    assert_ne!(after_edit, before);

    op.undo().unwrap();
    assert_eq!(std::fs::read(&source_file).unwrap(), before);

    op.redo().unwrap();
    assert_eq!(std::fs::read(&source_file).unwrap(), after_edit);
}

#[cfg(feature = "editor-package-acacia-render")]
#[test]
fn set_asset_field_rejects_invalid_value() {
    let (_temp, mut state, asset_id, source_file) = project_with_material();
    let before = std::fs::read(&source_file).unwrap();

    // base_color is a color (3 or 4 numeric components); a single token is invalid.
    let err = set_project_asset_field_journaled(&mut state, &asset_id, "base_color", "not-a-color")
        .unwrap_err();
    assert!(matches!(
        err,
        EditorProjectError::InvalidMaterialFieldValue { .. }
    ));
    // The file is untouched on a rejected edit.
    assert_eq!(std::fs::read(&source_file).unwrap(), before);

    // An unknown field key is rejected too.
    let err =
        set_project_asset_field_journaled(&mut state, &asset_id, "bogus_field", "1").unwrap_err();
    assert!(matches!(
        err,
        EditorProjectError::UnknownMaterialField { .. }
    ));
}

#[cfg(feature = "editor-package-acacia-render")]
#[test]
fn set_asset_field_rejects_invalid_alpha_mode() {
    let (_temp, mut state, asset_id, _file) = project_with_material();
    let err = set_project_asset_field_journaled(&mut state, &asset_id, "alpha_mode", "ghostly")
        .unwrap_err();
    assert!(matches!(
        err,
        EditorProjectError::InvalidMaterialFieldValue { .. }
    ));
    // A valid cutoff grammar is accepted.
    set_project_asset_field_journaled(&mut state, &asset_id, "alpha_mode", "cutoff:0.5").unwrap();
}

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
    let table: toml::Table = toml::from_str(&body).unwrap();
    assert_eq!(
        table.get("type").and_then(toml::Value::as_str),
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
    let abs = project_dir.join("assets").join(rel);
    std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
    std::fs::write(&abs, bytes).unwrap();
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
        "[texture]\ncompression = \"bc7\"\n\n[sprite]\nmode = \"grid\"\n",
    )
    .unwrap();

    set_project_asset_field_journaled(&mut state, &asset_id, "max_size", "512").unwrap();

    let written = std::fs::read_to_string(&sidecar).unwrap();
    // The new key lands in [texture]; pre-existing keys survive.
    assert!(written.contains("max_size = 512"));
    assert!(written.contains("compression = \"bc7\""));
    assert!(written.contains("mode = \"grid\""));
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
    SettingsFieldDef, SettingsFieldType, SettingsRange, SettingsSchema, SettingsSection,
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
/// `ProjectSettings/` files exist yet.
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
    );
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
    dir.join("ProjectSettings")
        .join(format!("{key}.acaciadata"))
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

    let document = std::fs::read_to_string(&path)
        .unwrap()
        .parse::<toml::Table>()
        .unwrap();
    assert_eq!(
        document.get("type").and_then(toml::Value::as_str),
        Some("AcaciaRenderPipelineAsset")
    );
    assert_eq!(
        document
            .get("default_camera3d_renderer")
            .and_then(toml::Value::as_str),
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
fn set_project_setting_clamps_into_range() {
    let (temp, mut state) = state_with_settings();
    let path = settings_path(temp.path(), "player");

    // Above-max clamps down to 7680.
    set_project_setting_journaled(&mut state, "player/default_width", "99999").unwrap();
    assert!(std::fs::read_to_string(&path)
        .unwrap()
        .contains("default_width = 7680"));

    // Below-min clamps up to 320.
    set_project_setting_journaled(&mut state, "player/default_width", "10").unwrap();
    assert!(std::fs::read_to_string(&path)
        .unwrap()
        .contains("default_width = 320"));
}

#[test]
fn set_project_setting_layer_names_indexed_write() {
    let (temp, mut state) = state_with_settings();
    let path = settings_path(temp.path(), "layers");

    // Writing slot 0 then slot 3 produces a 32-token CSV with both set.
    set_project_setting_journaled(&mut state, "layers/layer_names[0]", "Default").unwrap();
    set_project_setting_journaled(&mut state, "layers/layer_names[3]", "UI").unwrap();

    let document = std::fs::read_to_string(&path)
        .unwrap()
        .parse::<toml::Table>()
        .unwrap();
    let csv = document
        .get("layer_names")
        .and_then(toml::Value::as_str)
        .unwrap();
    let slots: Vec<&str> = csv.split(',').collect();
    assert_eq!(slots.len(), 32);
    assert_eq!(slots[0], "Default");
    assert_eq!(slots[3], "UI");
    assert_eq!(slots[1], "");
}

#[test]
fn set_project_setting_undo_restores_prior_bytes() {
    let (temp, mut state) = state_with_settings();
    let path = settings_path(temp.path(), "player");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "default_width = 1280\n").unwrap();
    let before = std::fs::read(&path).unwrap();

    let op = set_project_setting_journaled(&mut state, "player/default_width", "1920").unwrap();
    let after_edit = std::fs::read(&path).unwrap();
    assert_ne!(after_edit, before);

    op.undo().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before);

    op.redo().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), after_edit);
}

#[test]
fn set_project_setting_undo_deletes_created_file() {
    let (temp, mut state) = state_with_settings();
    let path = settings_path(temp.path(), "player");
    assert!(!path.exists());

    let op = set_project_setting_journaled(&mut state, "player/default_width", "2560").unwrap();
    assert!(op.created);
    assert!(path.exists());

    // Undoing the very first edit (which created the file) removes it again.
    op.undo().unwrap();
    assert!(!path.exists());
}

#[test]
fn set_project_setting_rejects_unknown_category_and_field() {
    let (_temp, mut state) = state_with_settings();

    assert!(matches!(
        set_project_setting_journaled(&mut state, "ghost/foo", "1"),
        Err(EditorProjectError::UnknownSettingsCategory(_))
    ));
    assert!(matches!(
        set_project_setting_journaled(&mut state, "player/missing", "1"),
        Err(EditorProjectError::UnknownSettingsField { .. })
    ));
    assert!(matches!(
        set_project_setting_journaled(&mut state, "noslash", "1"),
        Err(EditorProjectError::InvalidSettingFieldKey(_))
    ));
}

#[test]
fn set_project_setting_rejects_invalid_numeric_value() {
    let (_temp, mut state) = state_with_settings();
    assert!(matches!(
        set_project_setting_journaled(&mut state, "player/default_width", "not-a-number"),
        Err(EditorProjectError::InvalidSettingsFieldValue { .. })
    ));
}

#[test]
fn cancel_handle_starts_uncancelled_and_trips_on_cancel() {
    let handle = BuildCancelHandle::new();
    assert!(!handle.is_cancelled());
    handle.cancel();
    assert!(handle.is_cancelled());
    // Idempotent: a second cancel keeps it tripped and does not panic.
    handle.cancel();
    assert!(handle.is_cancelled());
}

#[test]
fn cancel_handle_clone_shares_state() {
    let handle = BuildCancelHandle::new();
    let clone = handle.clone();
    handle.cancel();
    // The clone observes the same atomic flag (Arc-shared), so the UI-side
    // clone tripping cancellation is seen by the worker-side handle.
    assert!(clone.is_cancelled());
}

#[test]
fn run_build_scripts_aborts_before_work_when_already_cancelled() {
    // A handle tripped before the build starts must short-circuit with the
    // distinct BuildCancelled outcome, never reaching ProjectManifest::load
    // (so a bogus project dir is fine — we should never touch it).
    let handle = BuildCancelHandle::new();
    handle.cancel();
    let params = BuildScriptsParams {
        project_dir: PathBuf::from("/this/path/does/not/exist"),
    };
    let result = run_build_scripts_blocking(&params, &handle);
    assert!(matches!(result, Err(EditorProjectError::BuildCancelled)));
}

#[test]
fn editor_script_build_uses_manifest_package_defines() {
    let manifest = ProjectManifest::from_toml(
        r#"[project]
name = "package-defines"
version = "0.1.0"

[engine]
version = "0.1.0"

[engine.packages]
enabled = [
  "acacia-input",
  "acacia-render2d",
  "acacia-ui",
]
"#,
    )
    .unwrap();

    let defines = managed_package_defines_for_manifest(&manifest).unwrap();
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_INPUT"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDER"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDER2D"));
    assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_UI"));
    assert_eq!(
        msbuild_property_arg("AcaciaEnginePackageDefines", &defines),
        format!(
            "-p:AcaciaEnginePackageDefines={}",
            defines.replace('%', "%25").replace(';', "%3B")
        )
    );
}

#[test]
fn ensure_source_generator_dll_aborts_when_already_cancelled() {
    // The generator rebuild is a cancellable build stage: a handle tripped
    // before it runs must short-circuit with BuildCancelled, never shelling
    // out to dotnet. This pins it into the cooperative-cancel contract the
    // rest of run_build_scripts_blocking follows.
    let handle = BuildCancelHandle::new();
    handle.cancel();
    let result = ensure_source_generator_dll(&handle, &std::env::temp_dir());
    assert!(matches!(result, Err(EditorProjectError::BuildCancelled)));
}

#[test]
fn ensure_source_generator_dll_targets_workspace_generator_csproj() {
    // The staleness fix hinges on rebuilding the exact csproj whose Debug
    // output the editor's Directory.Build.props references as a prebuilt
    // analyzer. Assert that path resolves to the in-tree generator project so
    // a refactor of the workspace layout can't silently sever the rebuild.
    let generator_project =
        workspace_root().join("dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj");
    assert!(
        generator_project.exists(),
        "generator csproj should resolve from the workspace root: {}",
        generator_project.display()
    );
}

#[test]
fn editor_dotnet_tools_resolve_bundled_tools_without_workspace_rebuild() {
    let temp = tempfile::tempdir().unwrap();
    let engine_dll = temp.path().join("Acacia.Engine.dll");
    let source_generator_dll = temp.path().join("Acacia.SourceGenerator.dll");
    let field_scanner_dll = temp.path().join("FieldScanner.dll");
    std::fs::write(&engine_dll, b"engine").unwrap();
    std::fs::write(&source_generator_dll, b"source-generator").unwrap();
    std::fs::write(&field_scanner_dll, b"field-scanner").unwrap();

    let tools = resolve_editor_dotnet_tools_from_candidates(
        EditorDotnetToolSource::AppBundle,
        &[temp.path().to_path_buf()],
    )
    .expect("bundled tool directory should resolve");

    assert_eq!(tools.source, EditorDotnetToolSource::AppBundle);
    assert!(!tools.can_rebuild_workspace_projects());
    assert_eq!(tools.engine_paths.engine_dll, engine_dll);
    assert_eq!(
        tools.engine_paths.source_generator_dll.as_deref(),
        Some(source_generator_dll.as_path())
    );
    assert_eq!(
        tools.field_scanner_dll.as_deref(),
        Some(field_scanner_dll.as_path())
    );
}

#[test]
fn editor_dotnet_tools_workspace_source_allows_rebuild() {
    let temp = tempfile::tempdir().unwrap();
    let engine_dll = temp.path().join("Acacia.Engine.dll");
    std::fs::write(&engine_dll, b"engine").unwrap();

    let tools = resolve_editor_dotnet_tools_from_candidates(
        EditorDotnetToolSource::Workspace,
        &[temp.path().to_path_buf()],
    )
    .expect("workspace engine DLL should resolve");

    assert_eq!(tools.source, EditorDotnetToolSource::Workspace);
    assert!(tools.can_rebuild_workspace_projects());
    assert_eq!(tools.engine_paths.engine_dll, engine_dll);
    assert!(tools.engine_paths.source_generator_dll.is_none());
    assert!(tools.field_scanner_dll.is_none());
}

#[test]
fn editor_dotnet_tools_explicit_engine_can_use_separate_generator_candidate() {
    let temp = tempfile::tempdir().unwrap();
    let engine_dir = temp.path().join("engine");
    let generator_dir = temp.path().join("generator");
    let scanner_dir = temp.path().join("scanner");
    std::fs::create_dir_all(&engine_dir).unwrap();
    std::fs::create_dir_all(&generator_dir).unwrap();
    std::fs::create_dir_all(&scanner_dir).unwrap();

    let engine_dll = engine_dir.join("Acacia.Engine.dll");
    let source_generator_dll = generator_dir.join("Acacia.SourceGenerator.dll");
    let field_scanner_dll = scanner_dir.join("FieldScanner.dll");
    std::fs::write(&engine_dll, b"engine").unwrap();
    std::fs::write(&source_generator_dll, b"source-generator").unwrap();
    std::fs::write(&field_scanner_dll, b"field-scanner").unwrap();

    let tools = resolve_editor_dotnet_tools_from_candidates(
        EditorDotnetToolSource::ExplicitEngineDir,
        &[engine_dir, generator_dir, scanner_dir],
    )
    .expect("explicit engine with separate tool dirs should resolve");

    assert_eq!(tools.source, EditorDotnetToolSource::ExplicitEngineDir);
    assert!(!tools.can_rebuild_workspace_projects());
    assert_eq!(tools.engine_paths.engine_dll, engine_dll);
    assert_eq!(
        tools.engine_paths.source_generator_dll.as_deref(),
        Some(source_generator_dll.as_path())
    );
    assert_eq!(
        tools.field_scanner_dll.as_deref(),
        Some(field_scanner_dll.as_path())
    );
}

#[test]
fn run_cancellable_command_captures_output_when_not_cancelled() {
    // Stand-in for dotnet: `echo hi` writes to stdout and exits 0. The
    // cancellable runner must capture that output and report success, proving
    // the spawn + drain + try_wait path matches Command::output() semantics.
    let handle = BuildCancelHandle::new();
    let mut command = Command::new("echo");
    command.arg("hi");
    let output = run_cancellable_command(command, &handle, |err| {
        EditorProjectError::DotnetUnavailable(err.to_string())
    })
    .expect("echo should run");
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "hi");
}

#[test]
fn run_cancellable_command_kills_live_child_on_cancel() {
    // Stand-in for a long `dotnet build`: `sleep 30` would block for 30s if
    // not killed. Trip the handle from another thread shortly after spawn;
    // the runner must kill the child and return BuildCancelled well before
    // the sleep would have elapsed. This exercises the live-child kill seam.
    let handle = BuildCancelHandle::new();
    let canceller = handle.clone();
    let killer = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(150));
        canceller.cancel();
    });

    let mut command = Command::new("sleep");
    command.arg("30");
    let start = std::time::Instant::now();
    let result = run_cancellable_command(command, &handle, |err| {
        EditorProjectError::DotnetUnavailable(err.to_string())
    });
    let elapsed = start.elapsed();
    killer.join().unwrap();

    assert!(matches!(result, Err(EditorProjectError::BuildCancelled)));
    // The kill must land far sooner than the 30s sleep; allow generous slack
    // for CI scheduling while still proving we did not wait out the sleep.
    assert!(
        elapsed < std::time::Duration::from_secs(5),
        "cancel did not kill the child promptly: {elapsed:?}"
    );
}

/// The path-inferred kind for a `.acacia` node file is the canonical "Node"
/// string — identical to the registry/importer `type_name` (`acacia-import`'s
/// NodeImporter). Both the never-built (path-inferred) and registered paths
/// must produce the SAME kind so the Instantiate menu and the instantiate
/// gate, which match exactly one value, fire for either. This pins the unified
/// constant against a regression back to the old "Node File" outlier.
#[test]
fn node_file_infers_the_canonical_node_kind() {
    assert_eq!(infer_asset_kind("assets/worlds/level.acacia"), "Node");
    assert_eq!(infer_asset_kind("player.acacia"), "Node");
    // Sibling kinds are unaffected by the unification.
    assert_eq!(infer_asset_kind("ui/main.acaciadata"), "Data");
    assert_eq!(infer_asset_kind("ui/hud.html"), "UIDocument");
    assert_eq!(infer_asset_kind("ui/theme.css"), "CSS");
    assert_eq!(infer_asset_kind("art/wall.acacia-material"), "Material");
    assert_eq!(infer_asset_kind("scripts/Enemy.cs"), "Script");
}

#[test]
fn create_ui_document_writes_stable_element_ids() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");

    let path = create_ui_document_asset(&mut state, "hud").unwrap();
    let file = temp.path().join(&path);
    let markup = std::fs::read_to_string(&file).unwrap();

    assert_eq!(path, "assets/ui/hud.html");
    assert!(markup.contains("<html>"));
    assert!(markup.contains("<body>"));
    assert!(markup.contains("data-acacia-id=\"panel-root\""));
    assert!(markup.contains("data-acacia-id=\"button\""));
    let asset = state
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == path)
        .expect("created UI document should be registered");
    assert_eq!(asset.kind, "UIDocument");
}

#[test]
fn edit_ui_document_stylesheet_field_journaled_rewrites_linked_css() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");

    let path = create_ui_document_asset(&mut state, "hud").unwrap();
    let file = temp.path().join(&path);
    let css_file = file.parent().unwrap().join("theme.css");
    std::fs::write(&css_file, ".panel {\n  color: white;\n}\n").unwrap();
    let markup = std::fs::read_to_string(&file).unwrap().replace(
        "<head>",
        "<head>\n    <link rel=\"stylesheet\" href=\"theme.css\" />",
    );
    std::fs::write(&file, markup).unwrap();
    refresh_project_assets(&mut state).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();

    let operation = edit_ui_document_stylesheet_field_journaled(
        &mut state,
        &asset_id,
        "theme.css",
        "decl:0:0",
        "#fff",
    )
    .unwrap();

    assert!(operation.has_effect());
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".panel {\n  color: #fff;\n}\n"
    );

    operation.undo().unwrap();
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".panel {\n  color: white;\n}\n"
    );

    operation.redo().unwrap();
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".panel {\n  color: #fff;\n}\n"
    );
}

#[test]
fn edit_css_stylesheet_field_journaled_rewrites_css_asset() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let css_file = project_dir.join("assets/ui/theme.css");
    std::fs::create_dir_all(css_file.parent().unwrap()).unwrap();
    std::fs::write(&css_file, ".panel {\n  color: white;\n}\n").unwrap();
    refresh_project_assets(&mut state).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/ui/theme.css")
        .expect("CSS asset should be imported")
        .id
        .clone();

    let operation =
        edit_css_stylesheet_field_journaled(&mut state, &asset_id, "decl:0:0", "#fff").unwrap();

    assert!(operation.has_effect());
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".panel {\n  color: #fff;\n}\n"
    );

    operation.undo().unwrap();
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".panel {\n  color: white;\n}\n"
    );

    operation.redo().unwrap();
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".panel {\n  color: #fff;\n}\n"
    );
}

#[test]
fn set_ui_document_style_property_journaled_rewrites_embedded_css() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");

    let path = create_ui_document_asset(&mut state, "hud").unwrap();
    let file = temp.path().join(&path);
    refresh_project_assets(&mut state).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();

    let operation = set_ui_document_style_property_journaled(
        &mut state,
        &asset_id,
        "panel-root",
        "padding",
        "16px",
    )
    .unwrap();

    assert!(operation.has_effect());
    let markup = std::fs::read_to_string(&file).unwrap();
    assert!(markup.contains("#panel-root { padding: 16px; }"));
    assert!(markup.contains("<style>"));

    operation.undo().unwrap();
    assert!(std::fs::read_to_string(&file)
        .unwrap()
        .contains("#panel-root { padding: 12px; }"));
}

#[test]
fn set_ui_document_style_property_journaled_adds_missing_property_to_linked_css() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");

    let path = create_ui_document_asset(&mut state, "hud").unwrap();
    let file = temp.path().join(&path);
    let css_file = file.parent().unwrap().join("theme.css");
    std::fs::write(&css_file, ".root {\n  color: white;\n}\n").unwrap();
    let markup = std::fs::read_to_string(&file).unwrap().replace(
        "</head>",
        "    <link rel=\"stylesheet\" href=\"theme.css\" />\n  </head>",
    );
    std::fs::write(&file, markup).unwrap();
    refresh_project_assets(&mut state).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();

    let operation =
        set_ui_document_style_property_journaled(&mut state, &asset_id, "button", "width", "144px")
            .unwrap();

    assert!(operation.has_effect());
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".root {\n  color: white;\n}\n\n#button {\n  width: 144px;\n}\n"
    );

    operation.undo().unwrap();
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".root {\n  color: white;\n}\n"
    );
}

#[test]
fn edit_ui_document_stylesheet_field_journaled_rejects_non_css_href() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");

    let path = create_ui_document_asset(&mut state, "hud").unwrap();
    let file = temp.path().join(&path);
    let style_file = file.parent().unwrap().join("theme.style");
    std::fs::write(&style_file, ".panel {\n  color: white;\n}\n").unwrap();
    let markup = std::fs::read_to_string(&file).unwrap().replace(
        "<head>",
        "<head>\n    <link rel=\"stylesheet\" href=\"theme.style\" />",
    );
    std::fs::write(&file, markup).unwrap();
    refresh_project_assets(&mut state).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();

    let error = edit_ui_document_stylesheet_field_journaled(
        &mut state,
        &asset_id,
        "theme.style",
        "decl:0:0",
        "#fff",
    )
    .unwrap_err();

    assert!(matches!(
        error,
        EditorProjectError::InvalidUiStylesheetHref { .. }
    ));
}

#[test]
fn edit_node_asset_node_field_journaled_rewrites_node_file() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    let node_id = Uuid::from_u128(0x2222);
    let node_file = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x1111),
            name: "Card".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: node_id,
            name: "Card".to_string(),
            order: 0,
            parent: None,
            dimension: Some("general".to_string()),
            transform_3d: None,
            transform_2d: None,
            components: toml::Table::new(),
            scripts: toml::Table::new(),
            instance: None,
            overrides: None,
        }],
    };
    let path = write_node_asset(&mut state, "card", &node_file).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();
    let file = temp.path().join(&path);

    let operation = edit_node_asset_node_field_journaled(
        &mut state,
        &asset_id,
        &node_id.to_string(),
        "name",
        "Renamed Card",
    )
    .unwrap();

    assert!(operation.has_effect());
    let edited = std::fs::read_to_string(&file).unwrap();
    assert!(edited.contains("name = \"Renamed Card\""));

    operation.undo().unwrap();
    assert!(std::fs::read_to_string(&file)
        .unwrap()
        .contains("name = \"Card\""));

    operation.redo().unwrap();
    assert!(std::fs::read_to_string(&file)
        .unwrap()
        .contains("name = \"Renamed Card\""));
}

#[test]
fn edit_node_asset_node_field_rejects_noncanonical_registry_type() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    let node_id = Uuid::from_u128(0x2222);
    let node_file = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x1111),
            name: "Card".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: node_id,
            name: "Card".to_string(),
            order: 0,
            parent: None,
            dimension: Some("general".to_string()),
            transform_3d: None,
            transform_2d: None,
            components: toml::Table::new(),
            scripts: toml::Table::new(),
            instance: None,
            overrides: None,
        }],
    };
    let relative_path = "assets/node-assets/card.acacia";
    let node_path = temp.path().join(relative_path);
    std::fs::create_dir_all(node_path.parent().unwrap()).unwrap();
    write_node_file(&node_path, &node_file).unwrap();
    let mut registry = AssetRegistry::new();
    let asset_id = registry.register_with_type(relative_path, "UIDocument");
    write_asset_registry(&temp.path().join("assets.registry"), &registry).unwrap();

    let result = edit_node_asset_node_field_journaled(
        &mut state,
        &asset_id.to_string(),
        &node_id.to_string(),
        "name",
        "Renamed Card",
    );

    assert!(matches!(
        result,
        Err(EditorProjectError::NotEditableNodeAsset(id)) if id == asset_id.to_string()
    ));
    assert!(std::fs::read_to_string(node_path)
        .unwrap()
        .contains("name = \"Card\""));
}

#[test]
fn edit_ui_document_element_field_journaled_rewrites_markup() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    let path = create_ui_document_asset(&mut state, "hud").unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();
    let file = temp.path().join(&path);

    let operation =
        edit_ui_document_element_field_journaled(&mut state, &asset_id, "button", "text", "Play")
            .unwrap();

    assert!(operation.has_effect());
    let edited = std::fs::read_to_string(&file).unwrap();
    assert!(edited.contains(">Play</button>"));
    assert!(edited.contains("data-acacia-id=\"button\""));

    operation.undo().unwrap();
    assert!(std::fs::read_to_string(&file)
        .unwrap()
        .contains(">Click</button>"));

    operation.redo().unwrap();
    assert!(std::fs::read_to_string(&file)
        .unwrap()
        .contains(">Play</button>"));
}

/// A UIDocument authoring fixture that exercises the fidelity gate: a doctype, a
/// comment, an inline `<style>` block, and a small nested tree. Element ops must
/// keep every byte outside their own splice identical.
const UI_ELEMENT_FIXTURE: &str = "<!doctype html>\n<!-- hud authoring fixture -->\n<html>\n  <head>\n    <style>\n      #panel-root { padding: 12px; }\n      .row { display: flex; }\n    </style>\n  </head>\n  <body>\n    <panel data-acacia-id=\"panel-root\" id=\"panel-root\" class=\"root\">\n      <label data-acacia-id=\"title\" class=\"row\">Title</label>\n      <button data-acacia-id=\"start\">Start</button>\n      <button data-acacia-id=\"quit\">Quit</button>\n    </panel>\n  </body>\n</html>\n";

fn project_with_ui_fixture() -> (tempfile::TempDir, EditorState, String, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    let path = create_ui_document_asset(&mut state, "hud").unwrap();
    let file = temp.path().join(&path);
    std::fs::write(&file, UI_ELEMENT_FIXTURE).unwrap();
    refresh_project_assets(&mut state).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();
    (temp, state, asset_id, file)
}

#[test]
fn move_ui_document_element_journaled_reorders_and_restores_exact_bytes() {
    let (_temp, mut state, asset_id, file) = project_with_ui_fixture();
    let before = std::fs::read(&file).unwrap();

    let operation = move_ui_document_element_journaled(
        &mut state,
        &asset_id,
        "quit",
        "start",
        InsertPosition::Before,
    )
    .unwrap();
    assert!(operation.has_effect());

    let after = std::fs::read_to_string(&file).unwrap();
    // quit now precedes start, and the prolog + inline style are untouched.
    let quit_at = after.find("data-acacia-id=\"quit\"").unwrap();
    let start_at = after.find("data-acacia-id=\"start\"").unwrap();
    assert!(quit_at < start_at);
    assert!(after.starts_with("<!doctype html>\n<!-- hud authoring fixture -->"));
    assert!(after.contains("#panel-root { padding: 12px; }"));

    operation.undo().unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), before);
    operation.redo().unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), after);
}

#[test]
fn move_ui_document_element_into_own_subtree_is_rejected() {
    let (_temp, mut state, asset_id, file) = project_with_ui_fixture();
    let before = std::fs::read(&file).unwrap();

    let error = move_ui_document_element_journaled(
        &mut state,
        &asset_id,
        "panel-root",
        "title",
        InsertPosition::Into,
    )
    .unwrap_err();
    assert!(matches!(error, EditorProjectError::UiDocument(_)));
    // A rejected move leaves the file byte-identical.
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

#[test]
fn delete_ui_document_element_journaled_removes_only_its_line() {
    let (_temp, mut state, asset_id, file) = project_with_ui_fixture();
    let before = std::fs::read_to_string(&file).unwrap();

    let operation = delete_ui_document_element_journaled(&mut state, &asset_id, "start").unwrap();
    assert!(operation.has_effect());

    let after = std::fs::read_to_string(&file).unwrap();
    let deleted_line = "      <button data-acacia-id=\"start\">Start</button>\n";
    assert_eq!(before.replace(deleted_line, ""), after);

    operation.undo().unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    operation.redo().unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), after);
}

#[test]
fn duplicate_ui_document_element_journaled_inserts_copy_with_fresh_id() {
    let (_temp, mut state, asset_id, file) = project_with_ui_fixture();
    let before = std::fs::read_to_string(&file).unwrap();

    let (operation, new_id) =
        duplicate_ui_document_element_journaled(&mut state, &asset_id, "start").unwrap();
    assert!(operation.has_effect());
    assert_eq!(new_id, "start-copy");

    let after = std::fs::read_to_string(&file).unwrap();
    // The copy sits directly after the original; removing exactly the inserted
    // block restores the file, proving everything else is byte-identical.
    let insertion = "\n      <button data-acacia-id=\"start-copy\">Start</button>";
    assert_eq!(after.replace(insertion, ""), before);
    // Both ids are present exactly once (the original id is not a prefix match).
    assert_eq!(after.matches("data-acacia-id=\"start\"").count(), 1);
    assert_eq!(after.matches("data-acacia-id=\"start-copy\"").count(), 1);

    operation.undo().unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    operation.redo().unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), after);
}

#[test]
fn rename_ui_document_element_id_journaled_touches_only_the_id_attribute() {
    let (_temp, mut state, asset_id, file) = project_with_ui_fixture();
    let before = std::fs::read_to_string(&file).unwrap();

    let operation =
        rename_ui_document_element_id_journaled(&mut state, &asset_id, "panel-root", "hud")
            .unwrap();
    assert!(operation.has_effect());

    let after = std::fs::read_to_string(&file).unwrap();
    // Only the standalone `id` attribute changes; `data-acacia-id` is untouched.
    // The leading space makes the pattern match the id attribute alone, never the
    // `data-acacia-id` that ends in the same characters.
    assert_eq!(before.replace(" id=\"panel-root\"", " id=\"hud\""), after);
    assert!(after.contains("data-acacia-id=\"panel-root\" id=\"hud\" class=\"root\""));

    operation.undo().unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
}

#[test]
fn rename_ui_document_element_id_journaled_removes_id_on_empty_value() {
    let (_temp, mut state, asset_id, file) = project_with_ui_fixture();

    let operation =
        rename_ui_document_element_id_journaled(&mut state, &asset_id, "panel-root", "").unwrap();
    assert!(operation.has_effect());

    let after = std::fs::read_to_string(&file).unwrap();
    assert!(after.contains("<panel data-acacia-id=\"panel-root\" class=\"root\">"));
    assert!(!after.contains(" id=\"panel-root\""));
}

#[test]
fn prepare_platform_build_params_rejects_empty_project() {
    // An empty project path means nothing is open; this must be caught on the
    // UI thread before any worker spawns, surfacing in the Build window.
    let result = prepare_platform_build_params("", "macos", "dev", false);
    assert!(matches!(result, Err(PlatformBuildError::NoOpenProject)));
}

#[test]
fn which_on_path_resolves_shell() {
    // `sh` is on PATH on every unix host the editor builds for; prove the PATH
    // walk in resolve_acacia_binary's fallback actually finds an executable.
    assert!(which_on_path("sh").is_some());
    assert!(which_on_path("definitely-not-a-real-binary-xyz").is_none());
}

#[test]
fn run_streaming_command_streams_lines_in_order() {
    // Stand-in for `acacia build`: three echoed lines must surface through the
    // reader-thread + channel path in arrival order, proving the streaming
    // seam delivers each line to `on_line` rather than buffering to the end.
    let handle = BuildCancelHandle::new();
    let mut command = Command::new("sh");
    command.arg("-c").arg("echo one; echo two; echo three");
    let mut lines = Vec::new();
    let status =
        run_streaming_command(command, &handle, |line| lines.push(line)).expect("sh should run");
    assert!(status.success());
    assert_eq!(lines, vec!["one", "two", "three"]);
}

#[test]
fn run_streaming_command_kills_live_child_on_cancel() {
    // Stand-in for a long platform build: `sleep 30` would block for 30s if not
    // killed. Trip the handle shortly after spawn; the streaming runner must
    // kill the parked child and return Cancelled well before the sleep elapses.
    let handle = BuildCancelHandle::new();
    let canceller = handle.clone();
    let killer = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(150));
        canceller.cancel();
    });

    let mut command = Command::new("sleep");
    command.arg("30");
    let start = std::time::Instant::now();
    let result = run_streaming_command(command, &handle, |_| {});
    let elapsed = start.elapsed();
    killer.join().unwrap();

    assert!(matches!(result, Err(PlatformBuildError::Cancelled)));
    assert!(
        elapsed < std::time::Duration::from_secs(5),
        "cancel did not kill the child promptly: {elapsed:?}"
    );
}

#[test]
fn run_streaming_command_does_not_wedge_when_a_grandchild_holds_the_pipe() {
    // Stand-in for `acacia run` forking the adb daemon: `sleep 5 &` is
    // backgrounded by the shell and inherits the stdout pipe, so the pipe
    // stays open for 5s after the direct child (`sh`) exits. An unconditional
    // reader join would block the worker the full 5s; the bounded wait must
    // return shortly after the child exits, well before the grandchild dies.
    let handle = BuildCancelHandle::new();
    let mut command = Command::new("sh");
    command.arg("-c").arg("sleep 5 & echo hi");
    let mut lines = Vec::new();
    let start = std::time::Instant::now();
    let status =
        run_streaming_command(command, &handle, |line| lines.push(line)).expect("sh should run");
    let elapsed = start.elapsed();
    assert!(status.success());
    assert!(lines.iter().any(|l| l == "hi"), "expected the echoed line");
    // Bounded wait is 2s; allow slack but prove we did not wait out the 5s
    // grandchild.
    assert!(
        elapsed < std::time::Duration::from_secs(4),
        "reader join wedged on the grandchild-held pipe: {elapsed:?}"
    );
}

#[cfg(unix)]
#[test]
fn cancel_kills_the_whole_process_group_not_just_the_child() {
    // `sh` backgrounds a `sleep` -- a grandchild that survives killing only
    // the direct child -- prints its pid, then waits. Because the child is
    // spawned in its own process group, cancel() must SIGKILL the whole
    // group, reaping the grandchild too. Without process-group isolation the
    // `sleep` would outlive the cancel and this test would fail.
    let handle = BuildCancelHandle::new();
    let mut command = Command::new("sh");
    command.arg("-c").arg("sleep 30 & echo $!; wait");

    let (pid_tx, pid_rx) = std::sync::mpsc::channel::<i32>();
    let canceller = handle.clone();
    let runner = std::thread::spawn(move || {
        let mut sent = false;
        let _ = run_streaming_command(command, &canceller, |line| {
            if !sent {
                if let Ok(pid) = line.trim().parse::<i32>() {
                    let _ = pid_tx.send(pid);
                    sent = true;
                }
            }
        });
    });

    let grandchild = pid_rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("grandchild pid line");
    // Alive right now (`kill -0` probes existence without signalling).
    assert_eq!(
        unsafe { libc::kill(grandchild, 0) },
        0,
        "grandchild should be alive before cancel"
    );

    handle.cancel();
    runner.join().unwrap();

    // After the group kill the grandchild must be gone. Poll for the
    // reparent + reap (`kill -0` returns -1/ESRCH once it is reaped).
    let mut alive = true;
    for _ in 0..200 {
        if unsafe { libc::kill(grandchild, 0) } != 0 {
            alive = false;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!alive, "grandchild {grandchild} survived the group cancel");
}

#[test]
fn run_platform_build_blocking_short_circuits_when_cancelled() {
    // A handle already tripped before launch must never spawn the CLI; the
    // bogus binary path would otherwise produce a Spawn error instead.
    let handle = BuildCancelHandle::new();
    handle.cancel();
    let params = PlatformBuildParams {
        project_dir: PathBuf::from("/this/path/does/not/exist"),
        acacia_bin: PathBuf::from("/nonexistent/acacia"),
        target: "macos".to_string(),
        profile: "dev".to_string(),
        run: false,
    };
    let result = run_platform_build_blocking(&params, &handle, |_| {});
    assert!(matches!(result, Err(PlatformBuildError::Cancelled)));
}
