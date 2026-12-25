use super::*;

#[cfg(feature = "native-plugin-dylib")]
pub(crate) fn lock_native_plugin_fixture() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

use crate::asset_data::data_dir_candidates;
#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
use crate::coreclr_host::resolve_engine_bridge_dll;
#[cfg(all(not(target_arch = "wasm32"), feature = "native-plugin-dylib"))]
use crate::managed_scripts::load_native_plugins;
#[cfg(feature = "scripting")]
use crate::pending_scripts::{
    attach_pending_managed_scripts, attach_pending_managed_scripts_report, script_type_id_from_name,
};
#[cfg(feature = "acacia-persistence")]
use crate::persistence::persistence_protection_from_config;

#[cfg(feature = "scripting")]
const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;

#[cfg(feature = "scripting")]
fn test_authored_fields(entries: &[(&str, acacia_binary::Value)]) -> Vec<u8> {
    let table = entries
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.clone()))
        .collect::<acacia_binary::Table>();
    acacia_binary::binary_value::encode_table(&table).unwrap()
}

#[cfg(feature = "scripting")]
fn empty_test_authored_fields() -> Vec<u8> {
    acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap()
}

#[cfg(feature = "scripting")]
mod support;
#[cfg(feature = "scripting")]
use support::*;

fn runtime_config_with_packages(packages: &[&str]) -> RuntimeConfig {
    RuntimeConfig {
        engine_packages: packages.iter().map(|package| (*package).to_string()).collect(),
        ..RuntimeConfig::default()
    }
}

/// A player of `packages` with every plugin the runtime adds around its
/// graphics device, and no device.
fn composed_without_device(packages: &[&str]) -> App {
    let config = runtime_config_with_packages(packages);
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    crate::plugins::base::add_platform_plugins_before_gpu(&mut app, &config);
    #[cfg(all(feature = "acacia-rendering2d", not(feature = "server")))]
    if config.is_2d_only() {
        crate::plugins::render::add_post_plugins(&mut app, &config);
        crate::plugins::packages::apply_runtime_config(&mut app, &config);
        crate::plugins::tail::add_2d_tail_plugins(&mut app, &config);
        return app;
    }
    crate::plugins::render::add_platform_plugins_after_gpu(&mut app, &config);
    app
}

#[cfg(all(feature = "acacia-rendering2d", not(feature = "server")))]
fn runtime_2d_config() -> RuntimeConfig {
    runtime_config_with_packages(&[
        "acacia-core",
        "acacia-input",
        "acacia-rendering",
        "acacia-window",
        "acacia-rendering2d",
        "acacia-ui",
        "acacia-physics2d",
        "acacia-audio",
        "acacia-animation3d",
        "acacia-tweening",
        "acacia-cameras",
        "acacia-persistence",
        "acacia-video",
    ])
}

#[cfg(all(
    not(target_arch = "wasm32"),
    not(feature = "server"),
    feature = "acacia-rendering2d",
    feature = "acacia-rendering3d",
    feature = "acacia-ui",
    feature = "acacia-audio",
    feature = "acacia-physics2d",
    feature = "acacia-physics3d"
))]
mod activity_oracle;
mod asset_types;
#[cfg(feature = "scripting")]
mod attach_batch;
mod build_script;
mod execution_lifecycle;
#[cfg(feature = "scripting")]
mod managed_reference;
#[cfg(feature = "native-plugin-dylib")]
mod native_plugins;
#[cfg(all(feature = "internal-window", not(feature = "server")))]
mod offscreen_screen;
#[cfg(feature = "scripting")]
mod pending_attach;
#[cfg(feature = "scripting")]
mod pending_fields;
#[cfg(feature = "scripting")]
mod pending_references;
#[cfg(feature = "scripting")]
mod pending_transactions;
#[cfg(feature = "acacia-persistence")]
mod persistence;
mod platform;
mod player_composition;
mod render2d;
#[cfg(all(
    feature = "test-support",
    feature = "acacia-rendering2d",
    feature = "acacia-rendering3d",
    feature = "acacia-post",
    feature = "acacia-ui",
    feature = "acacia-particles2d",
    feature = "acacia-particles3d",
    feature = "acacia-terrain3d",
    feature = "acacia-lighting2d",
    feature = "acacia-water",
    feature = "acacia-environment3d",
    not(feature = "server")
))]
mod render_order;
#[cfg(all(feature = "acacia-rendering", not(feature = "server")))]
mod render_pipeline;
mod runtime_config_cases;
#[cfg(feature = "scripting")]
mod scene_assets;
#[cfg(all(
    feature = "server",
    feature = "internal-server-tilemap3d",
    any(feature = "acacia-physics3d", feature = "acacia-navigation3d")
))]
mod server_tilemap3d;
mod source_layout;
#[cfg(all(feature = "test-fixtures", feature = "scripting"))]
mod test_world;
mod world_boot;
