use super::*;
use crate::state::{
    AssetEntry, ConsoleLevel, EditorState, EditorStateError, Node, ScriptAttachRule,
};
use crate::ui_document::html_spans::InsertPosition;
use acacia_api_desc::{DescriptorKey, DescriptorValue, FieldType};
use acacia_asset::{ImportRecord, ManifestOutput};
#[cfg(feature = "editor-package-acacia-audio")]
use acacia_import::audio_importer::AudioImportSettings;
use acacia_import_support::sprite_settings::SpriteImportSettings;
use acacia_node::{NodeData, NodeHeader, NodeSettings};
use acacia_scripting_core::field_map::{
    seal_script_layout_fingerprint, FieldBlobEntry, FIELD_MAP_V1,
};
#[cfg(feature = "editor-package-acacia-video")]
use image::codecs::gif::{GifEncoder, Repeat};
#[cfg(feature = "editor-package-acacia-video")]
use image::{Delay, Frame, Rgba, RgbaImage};
use uuid::Uuid;

fn enable_test_engine_package(project_dir: &Path, package: &str) {
    let manifest_path = project_dir.join("acacia.toml");
    let mut manifest = std::fs::read_to_string(&manifest_path)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    let enabled = manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .unwrap();
    if !enabled.iter().any(|value| value.as_str() == Some(package)) {
        enabled.push(package);
    }
    std::fs::write(manifest_path, manifest.to_string()).unwrap();
}

fn write_minimal_test_project_manifest(project_dir: &Path) {
    std::fs::write(
        project_dir.join("acacia.toml"),
        "[engine.packages]\nenabled = []\n",
    )
    .unwrap();
}

fn write_ui_test_project_manifest(project_dir: &Path) {
    std::fs::write(
        project_dir.join("acacia.toml"),
        "[engine.packages]\nenabled = [\"acacia-ui\"]\n",
    )
    .unwrap();
}

#[test]
fn animation_and_timeline_project_modules_are_package_split() {
    let project_src = include_str!("../../project.rs");
    let animation_src = include_str!("../animation.rs");
    let timeline_src = include_str!("../timeline.rs");
    let lifecycle_src = include_str!("../asset_lifecycle.rs");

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
    let project_src = include_str!("../../project.rs");
    let lifecycle_src = include_str!("../lifecycle.rs");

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

#[test]
fn editor_resolves_existing_package_script_projects_for_the_entry_graph() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path().join("project");
    let package_dir = dir.path().join("pixel-fx");
    std::fs::create_dir_all(project_dir.join("assets/scripts")).unwrap();
    std::fs::create_dir_all(package_dir.join("dotnet/PixelFx")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "editor-package-test"

[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[packages.pixel-fx]
path = "{}"
"#,
            package_dir.display()
        ),
    )
    .unwrap();
    std::fs::write(
        package_dir.join("package.toml"),
        r#"
[package]
name = "pixel-fx"
version = "0.1.0"

[exports]
scripts = ["dotnet/PixelFx/**/*.cs"]
"#,
    )
    .unwrap();
    std::fs::write(
        package_dir.join("dotnet/PixelFx/Effect.cs"),
        "public sealed class Effect {}",
    )
    .unwrap();
    let package_project = package_dir.join("dotnet/PixelFx/PixelFx.csproj");
    std::fs::write(&package_project, "<Project Sdk=\"Microsoft.NET.Sdk\" />").unwrap();

    let manifest = ProjectManifest::load(&project_dir).unwrap();
    let projects =
        build::resolve_existing_package_script_projects(&project_dir, &manifest).unwrap();

    assert_eq!(projects, vec![package_project.canonicalize().unwrap()]);
    let managed_build = include_str!("../build/managed.rs");
    assert!(managed_build.contains("&package_script_projects"));
    assert!(!managed_build.contains("entry_csproj,\n            &[],"));
}

#[test]
fn editor_rejects_unresolved_package_state_before_building_scripts() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("acacia.toml"),
        r#"
[project]
name = "editor-unresolved-package-test"

[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[packages.remote-scripts]
git = "https://example.invalid/remote-scripts.git"
"#,
    )
    .unwrap();

    let manifest = ProjectManifest::load(dir.path()).unwrap();
    let error = build::resolve_existing_package_script_projects(dir.path(), &manifest)
        .unwrap_err()
        .to_string();

    assert!(error.contains("remote-scripts"));
    assert!(error.contains("package build/install"));
}

#[cfg(feature = "editor-package-acacia-animation")]
#[test]
fn animation_view_is_split_from_animation_authoring() {
    let animation_src = include_str!("../animation.rs");
    let view_src = include_str!("../animation/view.rs");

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
    let timeline_src = include_str!("../timeline.rs");
    let sampling_src = include_str!("../timeline/sampling.rs");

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
    let timeline_src = include_str!("../timeline.rs");
    let view_src = include_str!("../timeline/view.rs");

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
    let timeline_src = include_str!("../timeline.rs");
    let document_src = include_str!("../timeline/document.rs");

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
    let timeline_src = include_str!("../timeline.rs");
    let defaults_src = include_str!("../timeline/defaults.rs");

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
    let build_src = include_str!("../build.rs");
    let platform_src = include_str!("../build/platform.rs");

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
    let build_src = include_str!("../build.rs");
    let process_src = include_str!("../build/process.rs");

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
    let build_src = include_str!("../build.rs");
    let managed_src = include_str!("../build/managed.rs");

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
        "pub(super) fn run_script_metadata_extraction(",
        "pub(super) fn reset_metadata_assembly_list(",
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
fn project_asset_import_uses_core_results_and_stays_split_from_facade() {
    let project_src = include_str!("../../project.rs");
    let asset_import_src = include_str!("../asset_import.rs");
    let asset_create_src = include_str!("../asset_create.rs");
    let asset_lifecycle_src = include_str!("../asset_lifecycle.rs");

    assert!(
        project_src.contains("#[path = \"project/asset_import.rs\"]\nmod asset_import;"),
        "project facade must keep high-level import/reimport orchestration in asset_import"
    );
    assert!(
        project_src.contains(
            "pub use asset_import::{\n    apply_background_import_outcome, import_project_asset, import_project_asset_with_options,"
        ),
        "project facade must re-export asset import API without owning its implementation"
    );
    for token in [
        "pub struct ProjectImportOptions",
        "pub fn import_project_asset(",
        "pub fn import_project_asset_with_options(",
        "pub fn reimport_project_asset(",
        "pub fn reimport_stale_project_assets(",
        "pub fn apply_background_import_outcome(",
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
        asset_import_src.contains("use acacia_import::ImportOutcome;"),
        "asset import orchestration must consume the core import outcome"
    );
    assert!(
        asset_lifecycle_src.contains("use super::asset_import::ProjectImportOptions;"),
        "asset lifecycle must depend on the import module only for editor options"
    );
    assert!(
        asset_lifecycle_src.contains(") -> Result<ImportOutcome, EditorProjectError>"),
        "asset lifecycle must return the core import outcome directly"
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
fn source_reconciliation_preserves_acaciadata_v1_type() {
    let dir = tempfile::tempdir().unwrap();
    write_minimal_test_project_manifest(dir.path());
    let asset_path = dir.path().join("assets/data/typed.acaciadata");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(
        &asset_path,
        "type = \"acacia.test.TypedData\"\n\nvalue = 1\n",
    )
    .unwrap();

    load_asset_registry(dir.path()).unwrap();
    let registry = read_asset_registry(&dir.path().join("assets.registry")).unwrap();
    assert_eq!(
        registry
            .lookup_by_path("assets/data/typed.acaciadata")
            .and_then(|entry| entry.type_name.as_deref()),
        Some("acacia.test.TypedData")
    );
}

#[test]
fn source_reconciliation_rejects_untyped_acaciadata() {
    let dir = tempfile::tempdir().unwrap();
    write_minimal_test_project_manifest(dir.path());
    let asset_path = dir.path().join("assets/data/untyped.acaciadata");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "value = 1\n").unwrap();

    let error = load_asset_registry(dir.path()).unwrap_err().to_string();

    assert!(error.contains("assets/data/untyped.acaciadata"));
    assert!(error.contains("missing its v1 type header"));
    assert!(!dir.path().join("assets.registry").exists());
}

#[test]
fn project_script_asset_creation_is_split_into_scripts_module() {
    let project_src = include_str!("../../project.rs");
    let scripts_src = include_str!("../scripts.rs");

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
    let project_src = include_str!("../../project.rs");
    let data_types_src = include_str!("../data_types.rs");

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
