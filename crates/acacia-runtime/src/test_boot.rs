pub use acacia_loader::SoftwareAdapterPolicy;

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
