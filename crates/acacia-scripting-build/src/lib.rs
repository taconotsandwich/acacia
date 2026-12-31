mod acacia_sdk;
mod dotnet_output;
mod dotnet_sdk;
pub mod macos;
mod metadata_assembly_list;
pub mod nativeaot;
pub mod script_test_assembly;

pub use acacia_sdk::{
    ACACIA_SDK_PACKAGE_ID, ACACIA_SDK_SOURCE_ENV, AuthoredNugetConfig, acacia_sdk_nupkg_name, ensure_acacia_sdk_source,
    pack_workspace_acacia_sdk, resolve_acacia_sdk_source,
};
pub use dotnet_output::{
    DotnetOutputError, EngineBuildSettings, WHOLE_ENGINE, lock_engine_output_root, msbuild_property_arg,
};
pub use dotnet_sdk::{
    DotnetSdk, DotnetSdkControl, DotnetSdkError, SDK_MANIFEST_SCHEMA, ensure_pinned_dotnet_sdk, find_pinned_dotnet_sdk,
    pinned_dotnet_version, pinned_global_json,
};
pub use metadata_assembly_list::{MetadataAssemblyListError, read_metadata_assembly_list};
pub use nativeaot::{NativeAotBuilder, NativeAotError};

mod runtime_config;
pub use runtime_config::retain_coreclr_runtime_config;
