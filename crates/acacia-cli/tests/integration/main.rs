//! The crate's one integration test binary.

#[cfg(feature = "build")]
mod android_export;
mod command_output;
#[cfg(all(unix, feature = "editor"))]
mod editor_sessions;
#[allow(dead_code)]
mod export_support;
#[cfg(feature = "build")]
mod ios_export;
#[cfg(all(target_os = "linux", feature = "build", feature = "acacia-rendering"))]
mod linux_export;
mod net_impairment_readiness;
mod network_manifest;
mod pkg_install;
#[cfg(all(unix, feature = "test", feature = "scripting-rs"))]
mod project_test_process;

mod server_images;
#[cfg(feature = "build")]
mod web_export;

#[allow(dead_code)]
#[path = "../product_harness/process.rs"]
mod process;
#[allow(dead_code)]
#[path = "../product_harness/support.rs"]
mod product_support;
