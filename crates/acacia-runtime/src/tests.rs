use super::*;

use crate::asset_data::data_dir_candidates;
#[cfg(not(target_arch = "wasm32"))]
use crate::coreclr_host::resolve_engine_bridge_dll;
#[cfg(not(target_arch = "wasm32"))]
use crate::managed_scripts::load_native_plugins;
use crate::pending_scripts::{
    attach_pending_managed_scripts, attach_pending_managed_scripts_report, script_type_id_from_name,
};
#[cfg(feature = "acacia-storage")]
use crate::persistence::persistence_protection_from_config;
#[cfg(not(target_arch = "wasm32"))]
use crate::world_boot::apply_project_renderer_merge;
#[cfg(all(feature = "acacia-render3d", feature = "acacia-ui"))]
use crate::world_boot::ensure_visible_world;

const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;

fn test_authored_fields(
    entries: &[(&str, acacia_scripting_core::field_tlv::AuthoredValue)],
) -> Vec<u8> {
    let owned = entries
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.clone()))
        .collect::<Vec<_>>();
    acacia_scripting_core::field_tlv::encode_fields(&owned)
}

fn empty_test_authored_fields() -> Vec<u8> {
    acacia_scripting_core::field_tlv::encode_fields(&[])
}

mod support;
use support::*;

fn runtime_config_with_packages(packages: &[&str]) -> RuntimeConfig {
    RuntimeConfig {
        engine_packages: packages
            .iter()
            .map(|package| (*package).to_string())
            .collect(),
        ..RuntimeConfig::default()
    }
}

fn runtime_2d_config() -> RuntimeConfig {
    runtime_config_with_packages(&[
        "acacia-core",
        "acacia-input",
        "acacia-render",
        "acacia-window",
        "acacia-render2d",
        "acacia-ui",
        "acacia-physics2d",
        "acacia-audio",
        "acacia-animation",
        "acacia-camera",
        "acacia-storage",
        "acacia-video",
    ])
}

fn runtime_3d_config() -> RuntimeConfig {
    RuntimeConfig::default_3d()
}

mod attach_batch;
mod execution_lifecycle;
mod managed_reference;
mod native_plugins;
mod pending_attach;
mod pending_fields;
mod pending_references;
mod pending_transactions;
mod platform;
mod render_2d;
mod render_pipeline;
mod runtime_config_cases;
mod source_layout;
