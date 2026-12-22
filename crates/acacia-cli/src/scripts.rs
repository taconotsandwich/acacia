//! The routes that create and build a project's scripts.

use acacia_editor_cli::scripts::{build_project_scripts, create_project_script};
use serde::Deserialize;
use serde_json::json;

use crate::{
    error::CliError,
    routes::{RouteCall, RouteReport},
};

/// The arguments of the script create route.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct CreateArguments {
    name: String,
}

/// The script create route.
pub(crate) fn run_create(call: &RouteCall) -> Result<RouteReport, CliError> {
    let project = call.required_project()?;
    let CreateArguments { name } = serde_json::from_value(call.arguments.clone())?;
    call.ensure_running()?;
    let path = create_project_script(project, &name)?;
    Ok(RouteReport {
        value: json!({ "path": path }),
        failure: None,
    })
}

/// The script build route: the stages go to stderr, and the value names what the
/// build produced.
pub(crate) fn run_build(call: &RouteCall) -> Result<RouteReport, CliError> {
    let project = std::path::absolute(call.required_project()?)?;
    call.ensure_running()?;
    let build = build_project_scripts(&project, &call.cancellation, |stage| eprintln!("{stage}"))?;
    Ok(RouteReport {
        value: serde_json::to_value(build)?,
        failure: None,
    })
}

#[cfg(test)]
#[path = "tests/scripts/mod.rs"]
mod tests;
