use std::path::PathBuf;

use super::{BuildContext, CliError};

pub(super) fn ensure_web_has_no_package_script_exports(ctx: &BuildContext) -> Result<(), CliError> {
    for (name, dir) in &ctx.package_dirs {
        let manifest = acacia_pkg::manifest::PackageManifest::load(dir)
            .map_err(|e| CliError::Other(e.to_string()))?;
        if !manifest.exports.scripts.is_empty() {
            return Err(CliError::Other(format!(
                "web target does not support package script exports yet: package '{name}'"
            )));
        }
    }

    Ok(())
}

pub(super) fn resolve_package_script_projects(
    ctx: &BuildContext,
) -> Result<Vec<PathBuf>, CliError> {
    let projects = acacia_pkg::csharp::resolve_package_script_projects(&ctx.package_dirs)
        .map_err(|error| CliError::Other(error.to_string()))?;
    for project in &projects {
        eprintln!(
            "  package '{name}': including {} scripts from {} in the entry assembly graph",
            project.script_count,
            project.project_path.display(),
            name = project.package_name,
        );
    }
    Ok(projects
        .into_iter()
        .map(|project| project.project_path)
        .collect())
}
