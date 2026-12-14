//! The crate's one integration test binary.

#[allow(dead_code)]
mod cli_support;
mod command_output;
#[cfg(all(unix, feature = "editor"))]
mod editor_sessions;
#[cfg(all(feature = "import", feature = "acacia-import-gltf"))]
mod import_workflows;
mod net_impairment_readiness;
mod network_manifest;
#[cfg(all(feature = "build", feature = "acacia-persistence", feature = "scripting-rs"))]
mod persistence;
#[cfg(all(unix, feature = "test", feature = "scripting-rs"))]
mod project_test_process;

mod server_images;

#[allow(dead_code)]
#[path = "../product_harness/process.rs"]
mod process;
#[allow(dead_code)]
#[path = "../product_harness/support.rs"]
mod product_support;
