#[derive(Clone, Debug)]
pub struct AppBootInfo {
    pub data_dir: std::path::PathBuf,
    pub startup_world: Option<String>,
    pub startup_node_bin: Option<String>,
    pub engine_identity: acacia_engine_identity::EngineBuildIdentity,
    pub engine_packages: Vec<String>,
}

#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(all(not(target_arch = "wasm32"), feature = "project-tests"))]
pub use native::build_test_app;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use native::AppBootHook;
#[cfg(not(target_arch = "wasm32"))]
pub use native::{build_app, AppBoot};
