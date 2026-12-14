//! The crate's one integration test binary.

mod command_output;
#[cfg(all(unix, feature = "editor"))]
mod editor_sessions;
#[cfg(all(
    target_os = "linux",
    feature = "build",
    feature = "editor",
    feature = "acacia-ui",
    feature = "scripting-rs"
))]
mod linux_editor_hierarchy;
mod net_impairment_readiness;
mod network_manifest;
#[cfg(all(unix, feature = "test", feature = "scripting-rs"))]
mod project_test_process;

mod server_images;

#[allow(dead_code)]
#[path = "../product_harness/display.rs"]
mod display;
#[allow(dead_code)]
#[path = "../product_harness/process.rs"]
mod process;
#[allow(dead_code)]
#[path = "../product_harness/support.rs"]
mod support;
