#[cfg(feature = "build")]
mod build;
#[cfg(feature = "build")]
pub use build::project_image;
mod browser;
mod coverage;
mod device;
mod evidence;
pub use coverage::{
    contract_coverage, write_coverage_json, ContractCoverage, ContractCoverageReport,
};
mod runner;
mod worker;
pub use runner::{run_image_case, TestRunner};
mod report;
pub use report::{write_json, write_junit, TestRunReport};
mod request;
mod target;
pub use request::TestRunRequest;
pub use target::{TestBuildRequest, TestImage, TestRuntime, TestTarget, DEFAULT_BUILD_TIMEOUT};

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
