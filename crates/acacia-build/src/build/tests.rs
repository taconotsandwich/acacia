use super::content_group_assets::CacheFileIndex;
use super::content_groups::parse_compression;
use super::native_plugins::{
    acquire_native_plugin_build_lock, configure_native_plugin_panic_strategy,
    configure_native_plugin_server_build, dylib_filename_for_target,
    native_plugin_dylib_output_path, native_plugin_staticlib_output_path,
    snapshot_native_plugin_artifact, staticlib_filename_for_target,
};
use super::runtime::{
    build_features_cargo_features, remove_runtime_build_receipt, runtime_target_abi_matches_host,
    write_runtime_build_receipt, RuntimeBuildReceipt, RUNTIME_BUILD_RECEIPT,
    RUNTIME_BUILD_RECEIPT_V1,
};
use super::runtime_manifest::{RuntimeGraphicsManifest, RuntimeManifest};
use super::runtime_toolchain::windows_gnu_cross_toolchain_required;
use super::*;
use acacia_core::AssetId;
use acacia_loader::{catalog::Compression, BinaryCatalog, Catalog};
use acacia_project::manifest::BuildFeaturesSection;
use std::path::PathBuf;
use std::str::FromStr;

fn build_and_pack_content_groups(
    ctx: &BuildContext,
) -> Result<shader_validation::ShaderBuildOutput, CliError> {
    let shaders = step_build_shader_library(ctx)?;
    step_pack_content_groups(ctx, &shaders.project_assets)?;
    Ok(shaders)
}

include!("tests/project_context_tests.rs");
include!("tests/project_web_tests.rs");
include!("tests/asset_node_tests.rs");
include!("tests/runtime_manifest_tests.rs");
include!("tests/managed_runtime_tests.rs");
include!("tests/link_bundle_tests.rs");
include!("tests/content_group_tests.rs");
include!("tests/native_plugin_tests.rs");
include!("tests/nativeaot_e2e_tests.rs");
include!("tests/rust_static_e2e_tests.rs");
include!("tests/scripting_package_tests.rs");
include!("tests/shader_validation_tests.rs");
