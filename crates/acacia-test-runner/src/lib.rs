#[cfg(feature = "build")]
mod build;
#[cfg(feature = "build")]
pub use acacia_build::EnvOverrides;
#[cfg(feature = "build")]
pub use build::project_image;
mod browser;
mod coverage;
mod device;
mod evidence;
pub use coverage::{
    ContractCoverage, ContractCoverageReport, contract_coverage, write_coverage_json,
};
mod runner;
mod worker;
pub use runner::{TestRunner, run_image_case};
mod report;
pub use report::{TestRunReport, write_json, write_junit};
mod request;
mod target;
pub use request::TestRunRequest;
pub use target::{DEFAULT_BUILD_TIMEOUT, TestBuildRequest, TestImage, TestRuntime, TestTarget};

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

#[cfg(feature = "build")]
mod import_worker;
#[cfg(feature = "build")]
pub use import_worker::stage_fresh_import_worker;
