//! The engine package routes of a project that no editor has open.

use acacia_project::manifest::{ProjectManifest, engine_packages_manifest_bytes, engine_packages_value};
use serde::Deserialize;
use serde_json::json;

use crate::{
    error::CliError,
    routes::{RouteCall, RouteReport},
};

/// The arguments of the set enabled route.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetEnabledArguments {
    enabled: Vec<String>,
}

/// The list route: the engine package catalog with the project's selection.
pub(crate) fn run_list(call: &RouteCall) -> Result<RouteReport, CliError> {
    call.ensure_running()?;
    let packages = ProjectManifest::load(call.required_project()?)?.resolve_engine_packages()?;
    Ok(RouteReport {
        value: engine_packages_value(&packages),
        failure: None,
    })
}

/// The set enabled route: replace the optional engine packages the project
/// requests, once the catalog accepts them and their dependencies.
pub(crate) fn run_set_enabled(call: &RouteCall) -> Result<RouteReport, CliError> {
    call.ensure_running()?;
    let project = call.required_project()?;
    let arguments: SetEnabledArguments = serde_json::from_value(call.arguments.clone())?;
    let mut manifest = ProjectManifest::load(project)?;
    manifest.engine.packages.enabled = arguments.enabled;
    let resolved = manifest.resolve_engine_packages()?;
    let path = acacia_project::manifest::find_project_manifest(project)?;
    let bytes = engine_packages_manifest_bytes(project, &std::fs::read(&path)?, resolved.requested())
        .map_err(CliError::EnginePackagesManifest)?;
    std::fs::write(&path, bytes)?;
    Ok(RouteReport {
        value: json!({"requested": resolved.requested(), "enabled": resolved.enabled()}),
        failure: None,
    })
}
