pub mod build;
pub mod bundle;
pub mod dlc;
pub mod error;
mod mingw;
pub mod platform;

pub use build::{
    cmd_build, cmd_build_with_options, BuildContext, BuildOptions, ImportRole, OwnedHostSelection,
    SizeReportOptions, WEB_WORKLET_RUSTFLAG,
};
pub use dlc::{validate_dlc, ValidationError};
pub use error::BuildError;
pub use platform::{
    resolve_managed_host_mode, resolve_requested_runtime, validate_managed_mode_override,
    BuildProfile, ManagedHostMode, ManagedRuntimeRequest, PlatformError, ResolvedBuildTarget,
    TargetPlatform,
};

#[cfg(test)]
#[path = "tests/toolchain_support.rs"]
mod toolchain_test_support;
