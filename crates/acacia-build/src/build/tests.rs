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
    let manifest_path = ctx.cache_dir.join("import.manifest");
    if !manifest_path.exists() {
        std::fs::create_dir_all(&ctx.cache_dir)?;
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
    profile: &str,
    asset_id: AssetId,
    subasset: Option<&str>,
    type_name: &str,
    output_path: &Path,
) {
    let manifest_path = cache_dir.join("import.manifest");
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
            profile_name: profile.to_string(),
            importer_id: "test.importer".to_string(),
            algorithm_version: "1".to_string(),
            input_fingerprint: format!("test-{asset_id}-{profile}"),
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
    std::fs::create_dir_all(cache_dir).unwrap();
    std::fs::write(manifest_path, manifest.to_toml().unwrap()).unwrap();
}

fn write_import_output(
    cache_dir: &Path,
    profile: &str,
    asset_id: AssetId,
    file_name: &str,
    contents: &[u8],
) -> PathBuf {
    let output_path = cache_dir.join(profile).join(file_name);
    std::fs::create_dir_all(output_path.parent().unwrap()).unwrap();
    std::fs::write(&output_path, contents).unwrap();
    record_import_output(
        cache_dir,
        profile,
        asset_id,
        None,
        "TestAsset",
        &output_path,
    );
    output_path
}

fn write_node_import_output(
    cache_dir: &Path,
    profile: &str,
    asset_id: AssetId,
    file_name: &str,
    contents: &[u8],
) -> PathBuf {
    let output_path = cache_dir.join(profile).join(file_name);
    std::fs::create_dir_all(output_path.parent().unwrap()).unwrap();
    std::fs::write(&output_path, contents).unwrap();
    record_import_output(
        cache_dir,
        profile,
        asset_id,
        Some("node.acacia"),
        "Node",
        &output_path,
    );
    output_path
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
