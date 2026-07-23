use super::content_group_assets::ImportOutputIndex;
use super::content_groups::parse_compression;
use super::native_plugins::{
    acquire_native_plugin_build_lock, dylib_filename_for_target, native_plugin_dylib_output_path,
    snapshot_native_plugin_artifact, validate_rust_script_product,
};
use super::runtime::{
    build_features_cargo_features, content_compression_cargo_feature, remove_runtime_build_receipt,
    runtime_target_abi_matches_host, write_runtime_build_receipt, RuntimeBuildReceipt,
    RUNTIME_BUILD_RECEIPT, RUNTIME_BUILD_RECEIPT_VERSION,
};
use super::runtime_toolchain::windows_gnu_cross_toolchain_required;
use super::*;
use acacia_core::AssetId;
use acacia_loader::{
    catalog::Compression, BinaryCatalog, Catalog, GraphicsPreference, RuntimeManifest,
    SoftwareAdapterPolicy,
};
use acacia_project::{
    manifest::BuildFeaturesSection, native_plugins::configure_native_plugin_server_build,
};
use std::path::{Path, PathBuf};
use std::str::FromStr;

fn build_and_pack_content_groups(
    ctx: &BuildContext,
) -> Result<shader_validation::ShaderBuildOutput, CliError> {
    let target = ctx.target.import_target(ctx.role);
    let manifest_path = acacia_asset::target_import_manifest_path(&ctx.cache_dir, &target);
    if !manifest_path.exists() {
        std::fs::create_dir_all(acacia_asset::target_cache_dir(&ctx.cache_dir, &target))?;
        std::fs::write(
            manifest_path,
            acacia_asset::ImportManifest::new()
                .to_toml()
                .map_err(|error| CliError::Other(error.to_string()))?,
        )?;
    }
    let shaders = step_build_shader_library(ctx)?;
    step_pack_content_groups(ctx, &shaders.project_assets)?;
    Ok(shaders)
}

fn record_import_output(
    cache_dir: &Path,
    target: &acacia_asset::ImportTarget,
    asset_id: AssetId,
    subasset: Option<&str>,
    type_name: &str,
    output_path: &Path,
) {
    let manifest_path = acacia_asset::target_import_manifest_path(cache_dir, target);
    let mut manifest = if manifest_path.exists() {
        acacia_asset::ImportManifest::from_toml(&std::fs::read_to_string(&manifest_path).unwrap())
            .unwrap()
    } else {
        acacia_asset::ImportManifest::new()
    };
    let output_hash = if output_path.is_file() {
        acacia_asset::hash_file(output_path).unwrap()
    } else {
        "missing-test-output".to_string()
    };
    manifest
        .upsert(acacia_asset::ImportRecord {
            source_path: format!("assets/test-{asset_id}.asset"),
            importer_id: "test.importer".to_string(),
            algorithm_version: "1".to_string(),
            input_fingerprint: format!("test-{asset_id}-{}", target.cache_key()),
            fingerprint_inputs: Vec::new(),
            dependency_snapshots: Vec::new(),
            outputs: vec![acacia_asset::ManifestOutput {
                asset_id,
                subasset: subasset.map(str::to_string),
                type_name: type_name.to_string(),
                output_path: output_path.to_string_lossy().to_string(),
                output_hash,
                dependencies: Vec::new(),
            }],
        })
        .unwrap();
    std::fs::create_dir_all(acacia_asset::target_cache_dir(cache_dir, target)).unwrap();
    std::fs::write(manifest_path, manifest.to_toml().unwrap()).unwrap();
}

fn write_import_output(
    cache_dir: &Path,
    target: &acacia_asset::ImportTarget,
    asset_id: AssetId,
    file_name: &str,
    contents: &[u8],
) -> PathBuf {
    let output_path = acacia_asset::target_cache_dir(cache_dir, target).join(file_name);
    std::fs::create_dir_all(output_path.parent().unwrap()).unwrap();
    std::fs::write(&output_path, contents).unwrap();
    record_import_output(cache_dir, target, asset_id, None, "TestAsset", &output_path);
    output_path
}

fn write_node_import_output(
    cache_dir: &Path,
    target: &acacia_asset::ImportTarget,
    asset_id: AssetId,
    file_name: &str,
    contents: &[u8],
) -> PathBuf {
    let output_path = acacia_asset::target_cache_dir(cache_dir, target).join(file_name);
    std::fs::create_dir_all(output_path.parent().unwrap()).unwrap();
    std::fs::write(&output_path, contents).unwrap();
    record_import_output(
        cache_dir,
        target,
        asset_id,
        Some("node.acacia"),
        "Node",
        &output_path,
    );
    output_path
}

fn write_registry_toml(entries: &[(AssetId, &str)]) -> String {
    let mut registry = String::from("schema = 2\n\n");
    for (id, path) in entries {
        let registry_path = if path.starts_with("assets/") {
            (*path).to_string()
        } else {
            format!("assets/{path}")
        };
        let type_name = acacia_asset::asset_type_for_path(path);
        let importer_id = match Path::new(path)
            .extension()
            .and_then(|extension| extension.to_str())
        {
            Some("png") => "image",
            Some("wav") => "audio",
            Some("glb") => "gltf",
            Some("wgsl") => "shader",
            extension => panic!("test registry path has no catalog owner: {extension:?}"),
        };
        registry.push_str(&format!(
            "[[assets]]\nid = \"{id}\"\npath = \"{registry_path}\"\nkey = \"project://{registry_path}\"\ntype_name = \"{type_name}\"\n\n[assets.importer]\nimporter_id = \"{importer_id}\"\n\n[assets.importer.settings]\n\n",
        ));
    }
    registry
}

include!("tests/project_context_tests.rs");
include!("tests/project_web_tests.rs");
include!("tests/asset_node_tests.rs");
include!("tests/runtime_manifest_tests.rs");
include!("tests/settings_stage_tests.rs");
include!("tests/renderer_pipeline_tests.rs");
include!("tests/managed_runtime_tests.rs");
include!("tests/link_bundle_tests.rs");
include!("tests/content_group_tests.rs");
include!("tests/content_group_node_tests.rs");
include!("tests/native_plugin_tests.rs");
include!("tests/nativeaot_e2e_tests.rs");
include!("tests/rust_embedded_e2e_tests.rs");
include!("tests/scripting_package_tests.rs");
include!("tests/shader_validation_tests.rs");
