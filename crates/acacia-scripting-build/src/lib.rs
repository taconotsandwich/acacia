mod dotnet_sdk;
pub mod macos;
pub mod manifest;
pub mod nativeaot;

pub use dotnet_sdk::{
    ensure_pinned_dotnet_sdk, pinned_dotnet_version, pinned_global_json, DotnetSdk,
    DotnetSdkControl, DotnetSdkError,
};
pub use manifest::CSharpManifest;
pub use nativeaot::{NativeAotBuilder, NativeAotError};

mod runtime_config;
pub use runtime_config::retain_coreclr_runtime_config;
