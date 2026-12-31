//! The crate's one integration test binary.

#[cfg(feature = "build")]
mod android_export;
#[cfg(all(feature = "build", feature = "acacia-core"))]
mod build_requests;
#[allow(dead_code)]
mod cli_support;
mod command_output;
#[cfg(all(unix, feature = "editor"))]
mod editor_sessions;
#[allow(dead_code)]
mod export_support;
#[cfg(all(feature = "import", feature = "acacia-import-gltf"))]
mod import_workflows;
#[cfg(feature = "build")]
mod ios_export;
#[cfg(all(
    target_os = "linux",
    feature = "build",
    feature = "editor",
    feature = "acacia-ui",
    feature = "scripting-rs"
))]
mod linux_editor_hierarchy;
#[cfg(all(target_os = "linux", feature = "build", feature = "acacia-rendering"))]
mod linux_export;
mod managed_sdk;
#[cfg(all(unix, feature = "acacia-agent"))]
mod mcp;
mod net_impairment_readiness;
mod network_manifest;
#[cfg(all(
    any(target_os = "macos", target_os = "linux"),
    feature = "build",
    feature = "scripting-rs"
))]
mod nostd_export;
#[cfg(all(feature = "build", feature = "acacia-persistence", feature = "scripting-rs"))]
mod persistence;
mod pkg_install;
#[cfg(all(unix, feature = "test", feature = "scripting-rs"))]
mod project_test_process;

mod server_images;
#[cfg(feature = "build")]
mod web_export;
mod web_motion_sensors;

#[allow(dead_code)]
#[path = "../product_harness/display.rs"]
mod display;
#[allow(dead_code)]
#[path = "../product_harness/process.rs"]
mod process;
#[allow(dead_code)]
#[path = "../product_harness/support.rs"]
mod support;
