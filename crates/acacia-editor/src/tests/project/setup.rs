use super::*;
use crate::state::{
    AssetEntry, ConsoleLevel, EditorState, EditorStateError, Node, ScriptAttachRule,
};
use crate::ui_document::html_spans::InsertPosition;
use acacia_api_desc::{DescriptorKey, DescriptorValue, FieldType};
use acacia_asset::{ImportRecord, ManifestOutput};
use acacia_node::{NodeData, NodeHeader, NodeSettings};
use acacia_scripting_core::field_map::{
    seal_script_layout_fingerprint, FieldBlobEntry, FIELD_MAP_V1,
};
#[cfg(feature = "editor-package-acacia-video")]
use image::codecs::gif::{GifEncoder, Repeat};
#[cfg(feature = "editor-package-acacia-video")]
use image::{Delay, Frame, Rgba, RgbaImage};
use uuid::Uuid;

fn test_import_action(
    asset_id: AssetId,
    source_path: impl Into<String>,
    content_sha256: acacia_asset::Sha256Digest,
    target: ImportTarget,
    dependencies: Vec<acacia_asset::ImportAssetDependency>,
) -> acacia_asset::ImportActionIdentity {
    acacia_asset::ImportActionIdentity::new(
        acacia_asset::ImportPrimaryInput::new(
            asset_id,
            acacia_asset::AssetKey::project(source_path.into()).unwrap(),
            content_sha256,
        )
        .unwrap(),
        Vec::new(),
        dependencies,
        acacia_asset::ImporterSettings::empty(),
        target,
        acacia_asset::ImporterActionIdentity::new(
            "test.importer",
            "1",
            "test",
            "test-package",
            "acacia-test-engine",
            acacia_asset::ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap()
}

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
    let animation_src = include_str!("../../project/animation.rs");
    let timeline_src = include_str!("../../project/timeline.rs");
    let lifecycle_src = include_str!("../../project/asset_lifecycle/entries.rs");

    assert!(
        project_src.contains(
            "#[cfg(feature = \"editor-package-acacia-animation3d\")]\n#[path = \"project/animation.rs\"]\nmod animation;"
        ) && project_src.contains(
            "#[cfg(feature = \"editor-package-acacia-timeline\")]\n#[path = \"project/timeline.rs\"]\nmod timeline;"
        ),
        "project Animation and Timeline modules must compile behind separate package features"
    );
    for token in [
        "create_animation_clip_asset",
        "sprite_animation_clip_set_sample_rate",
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
    let timeline_registration_src = include_str!("../../project/timeline/registration.rs");
    assert!(
        lifecycle_src.contains("use super::super::animation::animation_clip_inspector_fields;")
            && lifecycle_src.contains("use crate::package::asset_kinds;")
            && !lifecycle_src.contains("timeline")
            && timeline_registration_src.contains("inspector_fields: timeline_inspector_fields,"),
        "asset lifecycle must source Animation and Timeline inspector rows from their owning modules"
    );
}

#[test]
fn editor_resolves_existing_package_script_projects_for_the_entry_graph() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path().join("project");
    let package_dir = dir.path().join("pixel-fx");
    std::fs::create_dir_all(project_dir.join("assets/scripts/csharp")).unwrap();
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
    let managed_build = include_str!("../../project/build/managed.rs");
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

#[cfg(feature = "editor-package-acacia-animation3d")]
#[test]
fn animation_view_is_split_from_animation_authoring() {
    let animation_src = include_str!("../../project/animation.rs");
    let view_src = concat!(
        include_str!("../../project/animation/view.rs"),
        include_str!("../../project/animation/sprite_view.rs"),
    );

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
        "fn selected_sprite_animation_clip_view(",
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
    let timeline_src = include_str!("../../project/timeline.rs");
    let sampling_src = include_str!("../../project/timeline/sampling.rs");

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
    let timeline_src = include_str!("../../project/timeline.rs");
    let view_src = include_str!("../../project/timeline/view.rs");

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
    let timeline_src = include_str!("../../project/timeline.rs");
    let document_src = include_str!("../../project/timeline/document.rs");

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
    let timeline_src = include_str!("../../project/timeline.rs");
    let defaults_src = include_str!("../../project/timeline/defaults.rs");

    assert!(
        timeline_src.contains("#[path = \"timeline/defaults.rs\"]\nmod defaults;"),
        "timeline module must keep default binding/keyframe authoring in a focused submodule"
    );
    for token in [
        "pub(super) fn timeline_default_binding_target(",
        "pub(super) fn timeline_scene_transforms(",
        "pub(super) fn timeline_ensure_slot(",
        "pub(super) fn timeline_apply_default_payload(",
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
    let build_src = include_str!("../../project/build.rs");
    let platform_src = include_str!("../../project/build/platform.rs");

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
    let build_src = include_str!("../../project/build.rs");
    let process_src = include_str!("../../project/build/process.rs");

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
    let build_src = include_str!("../../project/build.rs");
    let managed_src = include_str!("../../project/build/managed.rs");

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

    let service = project_import_service_for_project(dir.path()).unwrap();
    load_asset_registry(&service, dir.path()).unwrap();
    let registry = read_test_registry(dir.path());
    assert_eq!(
        registry
            .lookup_by_path("assets/data/typed.acaciadata")
            .map(|entry| entry.type_name()),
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

    let service = project_import_service_for_project(dir.path()).unwrap();
    let error = load_asset_registry(&service, dir.path())
        .unwrap_err()
        .to_string();

    assert!(error.contains("assets/data/untyped.acaciadata"));
    assert!(error.contains("missing its v1 type header"));
    assert!(acacia_asset::ProjectImportStore::open(dir.path())
        .unwrap()
        .registry()
        .all_entries()
        .is_empty());
}
