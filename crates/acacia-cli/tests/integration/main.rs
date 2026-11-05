//! The crate's one integration test binary.

mod command_output;
#[cfg(all(unix, feature = "editor"))]
mod editor_sessions;
mod network_manifest;
#[cfg(all(unix, feature = "test"))]
mod project_test_process;

mod server_images;

#[allow(dead_code)]
#[path = "../product_harness/support.rs"]
mod product_support;
