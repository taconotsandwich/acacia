//! `acacia import`, and the import route it is the short form of.

use std::path::{Path, PathBuf};

use acacia_asset::{ImportRole, ImportTarget};
use acacia_editor_protocol::routes::api;
use acacia_import_cli::{cmd_import_paths, cmd_import_report, cmd_import_source, cmd_publish_baseline};
use acacia_project::manifest::ImportCacheRetry;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    error::CliError,
    routes::{self, RouteCall, RouteReport},
};

/// The arguments of the import route. Without `paths` and `source` the route
/// imports every asset of the project.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct ImportArguments {
    pub paths: Option<Vec<String>>,
    pub force: Option<bool>,
    pub target: Option<String>,
    pub role: Option<ImportRole>,
    pub source: Option<PathBuf>,
    pub publish_baseline: Option<bool>,
    pub import_cache_retry: Option<ImportCacheRetry>,
}

/// Run the import route for `project`. A model `source` is staged and imported,
/// else every asset is imported; with `json` the report is printed.
pub fn cmd_import(project: &Path, arguments: ImportArguments, json: bool) -> Result<(), CliError> {
    let staged = arguments.source.is_some();
    // An editor imports in its own process, whose working directory is its own.
    let for_editor = ImportArguments {
        source: arguments.source.as_ref().map(std::path::absolute).transpose()?,
        ..arguments.clone()
    };
    let reply = routes::run_in_foreground_with(
        api::PROJECT_IMPORT,
        Some(project),
        serde_json::to_value(arguments)?,
        serde_json::to_value(for_editor)?,
    )?;
    reply.finish(|report| {
        if json {
            println!("{}", serde_json::to_string_pretty(&report)?);
        } else if staged {
            print_staged_model(&report);
        }
        Ok(())
    })
}

fn print_staged_model(report: &Value) {
    eprintln!("imported model: {}", report["stagedPath"].as_str().unwrap_or_default());
    eprintln!("  asset id: {}", report["assetId"].as_str().unwrap_or_default());
    let count = |name: &str| report[name].as_array().map_or(0, Vec::len);
    if count("stagedDependencies") > 0 {
        eprintln!("  staged {} dependency file(s)", count("stagedDependencies"));
    }
    if count("importedTextureIds") > 0 {
        eprintln!("  imported {} texture asset(s)", count("importedTextureIds"));
    }
}

/// The platform an import is for when the command names none.
pub fn default_target() -> String {
    ImportTarget::editor().platform().to_string()
}

/// The import route. With no editor open it imports in this process, through
/// the import service the build opens, which hosts the project's C# importers
/// when its assets bind one.
pub(crate) fn run(call: &RouteCall) -> Result<RouteReport, CliError> {
    let project = call.required_project()?;
    let arguments: ImportArguments = serde_json::from_value(call.arguments.clone())?;
    let target = arguments.target.unwrap_or_else(default_target);
    let role = arguments.role.unwrap_or(ImportRole::Client);
    let publish_baseline = arguments.publish_baseline.unwrap_or_default();
    call.ensure_running()?;
    let force = arguments.force.unwrap_or_default();
    let cache_retry = arguments.import_cache_retry;
    let open = |project: &Path, target: &ImportTarget| {
        acacia_build::build::open_import_service(project, target, cache_retry, &call.cancellation)
            .map_err(CliError::from)
    };
    let value = match (arguments.source, arguments.paths) {
        (Some(source), None) if !force => serde_json::to_value(cmd_import_source(
            project,
            &source,
            &target,
            role,
            publish_baseline,
            open,
        )?)?,
        (None, Some(paths)) if !paths.is_empty() => {
            let ids = cmd_import_paths(project, &target, role, &paths, force, &call.cancellation, open)?;
            if publish_baseline {
                cmd_publish_baseline(project)?;
            }
            json!({"assetIds": ids.iter().map(ToString::to_string).collect::<Vec<_>>()})
        }
        (None, None) if !force => {
            serde_json::to_value(cmd_import_report(project, &target, role, publish_baseline, open)?)?
        }
        _ => return Err(CliError::ImportSelection),
    };
    Ok(RouteReport { value, failure: None })
}

#[cfg(test)]
#[path = "tests/import/mod.rs"]
mod tests;
