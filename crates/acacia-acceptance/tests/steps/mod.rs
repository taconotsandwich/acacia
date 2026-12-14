fn require_reviewed_step(result: Result<(), String>) {
    result.unwrap_or_else(|error| panic!("{error}"));
}

mod reviewed_cli;
mod reviewed_editor;
mod reviewed_hierarchy;
mod reviewed_imports;
mod reviewed_managed_sdk;
mod reviewed_native_scripts;
mod reviewed_nostd;
mod reviewed_persistence;
mod reviewed_platform_build;
mod reviewed_platform_runtime;
mod reviewed_rust_facade;
