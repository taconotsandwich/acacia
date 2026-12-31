use acacia_asset::{ImportRole, REGISTRY_SCHEMA as FIXTURE_REGISTRY_SCHEMA, RuntimeRole};

use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use super::content_group_assets::ImportOutputIndex;
use super::content_groups::{content_compression_cargo_features, parse_compression};
use super::native_plugins::{
    acquire_native_plugin_build_lock, dylib_filename_for_target, inspection_runs_on_target,
    native_plugin_dylib_output_path, snapshot_native_plugin_artifact, validate_rust_script_product,
};
use super::node_capabilities::{PackedNodeCapabilities, node_reference_cargo_feature};
use super::runtime::{
    RUNTIME_BUILD_RECEIPT, RUNTIME_BUILD_RECEIPT_VERSION, RuntimeBuildReceipt, build_features_cargo_features,
    graphics_backend_cargo_feature, native_dialogs_cargo_feature, remove_runtime_build_receipt,
    runtime_target_abi_matches_host, write_runtime_build_receipt,
};
use super::runtime_toolchain::windows_gnu_cross_toolchain_required;
use super::*;
use acacia_core::{AssetId, DevicePreference, PackCompression, SoftwareAdapterPolicy};
use acacia_engine_packages::managed_build_defines;
use acacia_file_lock::{FileLock, TryLockError};
use acacia_loader::{BinaryCatalog, Catalog, RuntimeManifest};
use acacia_project::{
    manifest::{BuildFeaturesSection, ProjectKind},
    native_plugins::configure_native_plugin_build,
};
use std::path::{Path, PathBuf};
use std::str::FromStr;

mod cancellation;
mod clean;
#[cfg(unix)]
mod command_control;
mod dotnet_output;
mod editor_folder_documents;
mod host_config_tests;
mod import_cache_retry;
mod import_handoff;
#[cfg(all(feature = "acacia-audio", feature = "acacia-tweening"))]
mod managed_engine_output;
#[cfg(feature = "scripting")]
mod managed_importers;
#[cfg(unix)]
mod native_build;
mod native_plugin_control;
mod native_plugin_prebuilt;
mod native_plugin_staging;
#[cfg(feature = "acacia-ui")]
mod stale_outputs;

fn fixture_import_worker_path() -> PathBuf {
    use acacia_paths::install::{InstallLayout, Tool};

    let worker = InstallLayout::current()
        .expect("locate the acacia-build test executable")
        .tool(Tool::ImportWorker);
    assert!(
        worker.is_file(),
        "acacia-build tests need the import fixture worker at {}. \
         Run `just verify fast-build-tests` to build and stage it beside the test executable.",
        worker.display()
    );
    worker
}

fn step_import(ctx: &BuildContext) -> Result<(), BuildError> {
    let service = assets::project_import_service_with_worker(ctx, Some(fixture_import_worker_path()))?;
    assets::step_import(ctx, &service)
}

fn step_merge_package_assets(ctx: &BuildContext) -> Result<(), BuildError> {
    assets::step_merge_package_assets_with_catalog(ctx, &acacia_asset::ImporterCatalog::empty())
}

fn step_pack_nodes(ctx: &BuildContext) -> Result<PackedNodeCapabilities, BuildError> {
    assets::step_pack_nodes_with_catalog(ctx, &acacia_asset::ImporterCatalog::empty())
}

fn build_and_pack_content_groups(ctx: &BuildContext) -> Result<shader_validation::ShaderBuildOutput, BuildError> {
    let target = ctx.import_target()?;
    let store = acacia_asset::ProjectImportStore::open(&ctx.project_dir)?;
    if store.manifest(&target).is_none() {
        ensure_import_target(&ctx.project_dir, &target);
    }
    step_validate_input_maps(ctx)?;
    let shaders = step_build_shader_library(ctx)?;
    step_pack_content_groups(ctx)?;
    Ok(shaders)
}

fn ensure_import_target(project_root: &Path, target: &acacia_asset::ImportTarget) {
    let mut write = acacia_asset::ProjectImportStore::begin_write(project_root).unwrap();
    write.manifest_mut(target);
    write.commit().unwrap();
}

fn record_import_output(
    project_root: &Path,
    target: &acacia_asset::ImportTarget,
    asset_id: AssetId,
    subasset: Option<&str>,
    type_name: &str,
    output_path: &Path,
) {
    let missing = !output_path.is_file();
    let bytes = if missing {
        b"missing-test-output".to_vec()
    } else {
        std::fs::read(output_path).unwrap()
    };
    let committed = publish_import_output(
        project_root,
        target,
        PublishedOutput {
            primary_asset_id: asset_id,
            asset_id,
            subasset,
            type_name,
            dependencies: &[],
            references: &[],
        },
        output_path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("output.bin"),
        &bytes,
    );
    if missing {
        std::fs::remove_file(committed).unwrap();
    }
}

/// The manifest identity of a published test output: the source asset it was
/// imported from, the asset the output itself is, how it is typed, the
/// assets it declares as dependencies and the assets it references.
struct PublishedOutput<'a> {
    primary_asset_id: AssetId,
    asset_id: AssetId,
    subasset: Option<&'a str>,
    type_name: &'a str,
    dependencies: &'a [AssetId],
    references: &'a [AssetId],
}

fn publish_import_output(
    project_root: &Path,
    target: &acacia_asset::ImportTarget,
    output: PublishedOutput<'_>,
    file_name: &str,
    contents: &[u8],
) -> PathBuf {
    let PublishedOutput {
        primary_asset_id,
        asset_id,
        subasset,
        type_name,
        dependencies,
        references,
    } = output;
    let mut write = acacia_asset::ProjectImportStore::begin_write(project_root).unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join(file_name);
    if let Some(parent) = staged.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(&staged, contents).unwrap();
    let prepared = savepoint.prepare(&[staged]).unwrap();
    let prepared_output = prepared.outputs().next().expect("prepared import output");
    let object_sha256 = prepared_output.object_sha256().clone();
    let source_key = acacia_asset::AssetKey::project(format!("assets/test-{primary_asset_id}.asset")).unwrap();
    let record = acacia_asset::ImportRecord {
        action: acacia_asset::ImportActionIdentity::new(
            acacia_asset::ImportPrimaryInput::new(
                primary_asset_id,
                source_key,
                acacia_asset::hash_bytes(format!("test-{primary_asset_id}-{}", target.cache_key()).as_bytes()),
            )
            .unwrap(),
            Vec::new(),
            dependencies
                .iter()
                .map(|asset_id| acacia_asset::ImportAssetDependency::new(*asset_id, None, Vec::new()).unwrap())
                .collect(),
            acacia_asset::ImporterSettings::empty(),
            target.clone(),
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
        .unwrap(),
        outputs: if primary_asset_id == asset_id {
            vec![acacia_asset::ManifestOutput {
                asset_id,
                subasset: None,
                type_name: type_name.to_string(),
                object_sha256,
                dependencies: dependencies.to_vec(),
                references: references.to_vec(),
            }]
        } else {
            vec![
                acacia_asset::ManifestOutput {
                    asset_id: primary_asset_id,
                    subasset: None,
                    type_name: "TestPrimary".to_string(),
                    object_sha256: object_sha256.clone(),
                    dependencies: Vec::new(),
                    references: Vec::new(),
                },
                acacia_asset::ManifestOutput {
                    asset_id,
                    subasset: subasset.map(str::to_string),
                    type_name: type_name.to_string(),
                    object_sha256,
                    dependencies: dependencies.to_vec(),
                    references: references.to_vec(),
                },
            ]
        },
    };
    write.manifest_mut(target).upsert(record).unwrap();
    write.publish_savepoint(prepared).unwrap();
    let store = write.commit().unwrap();
    store
        .output_path(target, asset_id)
        .unwrap()
        .expect("committed import output")
}

fn write_import_output(
    project_root: &Path,
    target: &acacia_asset::ImportTarget,
    asset_id: AssetId,
    file_name: &str,
    contents: &[u8],
) -> PathBuf {
    write_import_output_with_dependencies(project_root, target, asset_id, file_name, contents, &[])
}

/// Publish an import output whose manifest record declares `dependencies`,
/// the way a real importer records the assets its output references.
fn write_import_output_with_dependencies(
    project_root: &Path,
    target: &acacia_asset::ImportTarget,
    asset_id: AssetId,
    file_name: &str,
    contents: &[u8],
    dependencies: &[AssetId],
) -> PathBuf {
    publish_import_output(
        project_root,
        target,
        PublishedOutput {
            primary_asset_id: asset_id,
            asset_id,
            subasset: None,
            type_name: "TestAsset",
            dependencies,
            references: &[],
        },
        file_name,
        contents,
    )
}

#[cfg(any(
    feature = "acacia-rendering2d",
    feature = "acacia-rendering3d",
    feature = "acacia-import-gltf"
))]
fn write_node_import_output(
    project_root: &Path,
    target: &acacia_asset::ImportTarget,
    source_id: AssetId,
    asset_id: AssetId,
    file_name: &str,
    contents: &[u8],
) -> PathBuf {
    publish_import_output(
        project_root,
        target,
        PublishedOutput {
            primary_asset_id: source_id,
            asset_id,
            subasset: Some("node.acacia"),
            type_name: "acacia.node.nodeasset",
            dependencies: &[],
            references: &[],
        },
        file_name,
        contents,
    )
}

fn write_project_registry(project_root: &Path, registry_toml: &str) {
    let registry = acacia_asset::AssetRegistry::from_toml(registry_toml).unwrap();
    let mut write = acacia_asset::ProjectImportStore::begin_write(project_root).unwrap();
    *write.registry_mut() = registry;
    write.commit().unwrap();
}

fn write_registry_toml(entries: &[(AssetId, &str)]) -> String {
    let mut registry = format!("schema = {FIXTURE_REGISTRY_SCHEMA}\n\n");
    for (id, path) in entries {
        let registry_path = if path.starts_with("assets/") {
            (*path).to_string()
        } else {
            format!("assets/{path}")
        };
        let type_name = acacia_asset::asset_type_for_path(path);
        let importer_id = match Path::new(path).extension().and_then(|extension| extension.to_str()) {
            Some("png") => "image",
            Some("wav") => "audio",
            Some("glb") => "gltf",
            Some("wgsl") => "shader",
            Some("acacia") => "node",
            Some("webm") => "video",
            extension => panic!("test registry path has no catalog owner: {extension:?}"),
        };
        registry.push_str(&format!(
            "[[assets]]\nid = \"{id}\"\npath = \"{registry_path}\"\nkey = \"project://{registry_path}\"\ntype_name = \"{type_name}\"\n\n[assets.importer]\nimporter_id = \"{importer_id}\"\n\n[assets.importer.settings]\n\n",
        ));
    }
    registry
}

/// An install's engine snapshot under `prefix`: the engine-build stamp, the
/// repository's MSBuild props and SDK pin, and `Acacia.Engine` and
/// `Acacia.Testing` projects small enough to build in a test. The engine
/// compiles `ServerOnlyMarker` only under `ACACIA_SERVER`. The test API keeps
/// `ScriptHarness` in every build, marked unsupported in a browser as the real
/// one is, and gives it `NativeOnlyMarker` only outside a browser build.
pub(super) fn fake_engine_snapshot(prefix: &Path) -> PathBuf {
    let snapshot = acacia_paths::install::Bundle::prefix(prefix.to_path_buf()).engine_source_dir();
    let checkout = acacia_paths::engine_source_root();
    std::fs::create_dir_all(&snapshot).unwrap();
    std::fs::write(snapshot.join(acacia_paths::install::INSTALL_IDENTITY_FILE), b"{}").unwrap();
    for file in ["Directory.Build.props", "global.json"] {
        std::fs::copy(checkout.join(file), snapshot.join(file)).unwrap();
    }
    let project = |name: &str, csproj: &str, source: &str| {
        let dir = snapshot.join(format!("dotnet/Acacia/{name}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("Acacia.{name}.csproj")), csproj).unwrap();
        std::fs::write(dir.join(format!("{name}.cs")), source).unwrap();
    };
    project(
        "Engine",
        "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    <TargetFramework>net10.0</TargetFramework>\n    \
         <AcaciaNamingAnalyzers>false</AcaciaNamingAnalyzers>\n    \
         <DefineConstants>$(DefineConstants);$(AcaciaEnginePackageDefines)</DefineConstants>\n  \
         </PropertyGroup>\n</Project>\n",
        "namespace Acacia;\npublic static class EngineMarker { }\n#if ACACIA_SERVER\n\
         public static class ServerOnlyMarker { }\n#endif\n",
    );
    project(
        "Testing",
        "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    <TargetFramework>net10.0</TargetFramework>\n    \
         <AcaciaNamingAnalyzers>false</AcaciaNamingAnalyzers>\n  </PropertyGroup>\n  \
         <PropertyGroup Condition=\"'$(AcaciaBrowser)' != 'true'\">\n    \
         <DefineConstants>$(DefineConstants);NATIVE_PLAYER</DefineConstants>\n  </PropertyGroup>\n  <ItemGroup>\n    \
         <Reference Include=\"Acacia.Engine\">\n      <HintPath>$(AcaciaTestingEngineDll)</HintPath>\n    \
         </Reference>\n  </ItemGroup>\n</Project>\n",
        "namespace Acacia.Testing;\npublic static class TestingMarker\n{\n    \
         public static System.Type Engine => typeof(global::Acacia.EngineMarker);\n}\n\
         [System.Runtime.Versioning.UnsupportedOSPlatform(\"browser\")]\npublic sealed class ScriptHarness\n{\n\
         #if NATIVE_PLAYER\n    public void NativeOnlyMarker() { }\n#endif\n}\n",
    );
    snapshot
}

/// Every file under `dir`, relative to it, sorted.
pub(super) fn file_inventory(dir: &Path) -> Vec<PathBuf> {
    fn walk(root: &Path, dir: &Path, files: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, files);
            } else {
                files.push(path.strip_prefix(root).unwrap().to_path_buf());
            }
        }
    }
    let mut files = Vec::new();
    walk(dir, dir, &mut files);
    files.sort();
    files
}

include!("project_context_tests.rs");
include!("project_web_tests.rs");
include!("asset_node_tests.rs");
include!("runtime_manifest_tests.rs");
include!("node_capabilities_tests.rs");
include!("settings_stage_tests.rs");
#[cfg(feature = "acacia-rendering2d")]
include!("renderer_pipeline_tests.rs");
include!("managed_runtime_tests.rs");
include!("link_bundle_tests.rs");
include!("content_group_tests.rs");
#[cfg(all(feature = "acacia-rendering", feature = "acacia-audio"))]
include!("content_group_audio_tests.rs");
include!("zone_profile_pack_tests.rs");
#[cfg(feature = "acacia-rendering")]
include!("content_compression_tests.rs");
#[cfg(unix)]
include!("web_compression_tests.rs");
#[cfg(feature = "acacia-video")]
include!("content_group_stored_tests.rs");
include!("content_group_node_tests.rs");
include!("native_plugin_tests.rs");
include!("nativeaot_e2e_tests.rs");
include!("no_std_e2e_tests.rs");
include!("rust_embedded_e2e_tests.rs");
include!("scripting_package_tests.rs");
#[cfg(feature = "acacia-rendering")]
include!("shader_validation_tests.rs");
#[cfg(feature = "acacia-rendering")]
include!("shader_validation_material_tests.rs");
#[cfg(feature = "acacia-rendering")]
include!("shader_validation_stage2_tests.rs");

include!("input_scheme_tests.rs");
include!("role_content_tests.rs");
include!("role_terrain3d_tests.rs");
include!("role_tileset3d_tests.rs");

#[test]
fn build_project_report_outcome_returns_structured_failure_report() {
    let dir = tempfile::tempdir().unwrap();
    let (report, outcome) = build_project_report_outcome(
        dir.path(),
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        BuildOptions::default(),
    );
    assert!(outcome.is_err());
    assert_eq!(report.profile.0, "linux-dev");
    assert_eq!(report.result, acacia_editor_protocol::build::BuildResultKind::Failed);
    assert_eq!(report.output_path, "");
    assert!(!report.errors.is_empty());
    assert!(report.bundle_size.is_none());
    let json = serde_json::to_value(&report).unwrap();
    let decoded: acacia_editor_protocol::build::BuildReport = serde_json::from_value(json).unwrap();
    assert_eq!(decoded, report);
}

#[test]
fn non_rendering_build_relies_on_stage2_build_only_materials_and_packs_none() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("no-rendering-material-test.acaprj"),
        "[project]\n[engine]\nversion = \"0.1.0\"\n\n\
         [engine.packages]\nenabled = []\n",
    )
    .unwrap();
    std::fs::create_dir_all(project_dir.join("assets/notes")).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/materials")).unwrap();
    std::fs::write(project_dir.join("assets/notes/ref.txt"), b"headless note").unwrap();
    std::fs::write(
        project_dir.join("assets/materials/unused.acaciadata"),
        r#"type = "acacia.material.materialshader"
schema = 0
shader = "project://assets/notes/ref.txt"
samplers = []

[[properties]]
kind = "color"
name = "tint"
default = { color = { r = 1.0, g = 1.0, b = 1.0, a = 1.0 } }

[[passes]]
name = "surface"
vertex_entry = "vs_main"
fragment_entry = "fs_main"
"#,
    )
    .unwrap();
    std::fs::write(
        project_dir.join("assets/materials/unused_inst.acaciadata"),
        r#"type = "acacia.material.materialinstance"
schema = 0
shader = "project://assets/materials/unused.acaciadata"

[properties]
tint = { color = { r = 0.5, g = 0.5, b = 0.5, a = 1.0 } }
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_import(&ctx).unwrap();

    let before_store = acacia_asset::ProjectImportStore::open(project_dir).unwrap();
    let before_generation = before_store.generation_sha256().cloned();
    let note_id = before_store
        .registry()
        .lookup_by_path("assets/notes/ref.txt")
        .unwrap()
        .id();
    let ms_id = before_store
        .registry()
        .lookup_by_path("assets/materials/unused.acaciadata")
        .unwrap()
        .id();
    let mi_id = before_store
        .registry()
        .lookup_by_path("assets/materials/unused_inst.acaciadata")
        .unwrap()
        .id();
    drop(before_store);

    let output = build_and_pack_content_groups(&ctx).unwrap();
    assert!(output.library_path.is_none());
    let after_generation = acacia_asset::ProjectImportStore::open(project_dir)
        .unwrap()
        .generation_sha256()
        .cloned();
    assert_eq!(
        after_generation, before_generation,
        "acacia-build must never write the import store"
    );

    step_generate_catalog(&ctx).unwrap();
    let catalog =
        BinaryCatalog::from_bytes(&std::fs::read(ctx.paths.product_dir().join("data/catalog.bin")).unwrap()).unwrap();
    assert!(catalog.resolve_id(note_id).is_some());
    assert!(catalog.resolve_id(ms_id).is_none());
    assert!(catalog.resolve_id(mi_id).is_none());

    // Clearing Stage 2 BuildOnly outputs causes the build to fail naming the target.
    let target = ctx.import_target().unwrap();
    let mut write = acacia_asset::ProjectImportStore::begin_write(project_dir).unwrap();
    write
        .manifest_mut(&target)
        .set_compiled_outputs(Vec::new(), None)
        .unwrap();
    let cleared = write.commit().unwrap();
    let cleared_generation = cleared.generation_sha256().cloned();
    drop(cleared);

    let err = step_build_shader_library(&ctx).expect_err("missing Stage 2 BuildOnly outputs must fail the build");
    assert!(
        matches!(
            err,
            BuildError::Shaders(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ShaderBuildError::MissingStage2Compilation { target: err_target }
                        if *err_target == target.cache_key()
                )
        ),
        "unexpected error: {err:?}"
    );
    assert_eq!(
        acacia_asset::ProjectImportStore::open(project_dir)
            .unwrap()
            .generation_sha256()
            .cloned(),
        cleared_generation,
        "failed build check must not mutate the import store"
    );
}
