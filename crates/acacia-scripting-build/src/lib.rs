mod dotnet_output;
mod dotnet_sdk;
pub mod macos;
pub mod manifest;
pub mod nativeaot;

pub use dotnet_output::{
    DotnetOutputError, EngineBuildSettings, WHOLE_ENGINE, lock_engine_output_root, msbuild_property_arg,
};
pub use dotnet_sdk::{
    DotnetSdk, DotnetSdkControl, DotnetSdkError, ensure_pinned_dotnet_sdk, pinned_dotnet_version, pinned_global_json,
};
pub use manifest::CSharpManifest;
pub use nativeaot::{NativeAotBuilder, NativeAotError};

mod runtime_config;
pub use runtime_config::retain_coreclr_runtime_config;

#[cfg(all(test, unix))]
#[path = "tests/executable.rs"]
mod test_executable;
