pub use acacia_loader::SoftwareAdapterPolicy;

#[derive(Clone, Debug)]
pub struct PlayerBootInfo {
    pub data_dir: std::path::PathBuf,
    pub startup_world: Option<String>,
    pub startup_node_bin: Option<String>,
    pub engine_identity: acacia_engine_identity::EngineBuildIdentity,
    pub engine_packages: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TestAppMode {
    Discover,
    Run,
}

#[derive(Clone, Debug)]
pub struct TestAppOptions {
    pub mode: TestAppMode,
    pub user_root: std::path::PathBuf,
    pub software_adapter: Option<SoftwareAdapterPolicy>,
}
