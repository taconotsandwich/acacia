//! The crate's one integration test binary.

mod command_output;
#[cfg(all(unix, feature = "test"))]
mod project_test_process;

mod server_images;
