pub mod build;
pub mod bundle;
pub mod dlc;
mod env_overrides;
pub mod error;
#[cfg(feature = "acacia-rendering")]
mod package_shaders;
pub mod platform;

pub use build::{
    BuildContext, BuildOptions, BuildPaths, CleanSelector, NodeComponentValidator, OwnedHostSelection,
    SizeReportOptions, build_project, build_project_report, build_project_report_outcome, clean_products, cmd_build,
    cmd_build_with_options,
};
pub use dlc::{ValidationError, validate_dlc};
pub use env_overrides::EnvOverrides;
pub use error::BuildError;
pub use platform::{
    BuildProfile, ManagedHostMode, PlatformError, ResolvedBuildTarget, TargetPlatform, resolve_managed_host_mode,
    resolve_requested_runtime, validate_managed_mode_override,
};

#[cfg(test)]
#[path = "tests/bundle_paths.rs"]
mod bundle_test_paths;
#[cfg(test)]
#[path = "tests/toolchain_support.rs"]
mod toolchain_test_support;
