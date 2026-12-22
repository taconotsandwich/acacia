//! The script build route.

use acacia_editor_cli::scripts::build_project_scripts;
use serde_json::json;

use crate::{
    error::CliError,
    routes::{RouteCall, RouteReport},
};

/// The script build route: the stages go to stderr, and the value names what the
/// build produced.
pub(crate) fn run(call: &RouteCall) -> Result<RouteReport, CliError> {
    let project = std::path::absolute(call.required_project()?)?;
    call.ensure_running()?;
    let build = build_project_scripts(&project, &call.cancellation, |stage| eprintln!("{stage}"))?;
    Ok(RouteReport {
        value: json!({
            "message": build.message,
            "outputDir": build.output_dir,
            "scriptAssembly": build.script_assembly,
            "behaviors": build.behaviors,
            "descriptorWarning": build.descriptor_warning,
        }),
        failure: None,
    })
}

#[cfg(test)]
#[path = "tests/scripts/mod.rs"]
mod tests;
