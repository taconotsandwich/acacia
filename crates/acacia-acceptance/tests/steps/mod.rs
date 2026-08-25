fn require_reviewed_step(result: Result<(), String>) {
    result.unwrap_or_else(|error| panic!("{error}"));
}

mod reviewed_assets;
mod reviewed_cli;
mod reviewed_editor;
mod reviewed_gpu;
mod reviewed_hierarchy;
mod reviewed_imports;
mod reviewed_input;
mod reviewed_loopback;
mod reviewed_managed;
mod reviewed_managed_sdk;
mod reviewed_native_scripts;
mod reviewed_navigation;
mod reviewed_nostd;
mod reviewed_persistence;
mod reviewed_platform_build;
mod reviewed_platform_runtime;
mod reviewed_runtime;
mod reviewed_rust_facade;
mod reviewed_semantic_ui;
mod reviewed_unroutable_script;
