use std::path::PathBuf;

use super::{BuildContext, BuildError};

pub(super) fn ensure_web_has_no_package_script_exports(ctx: &BuildContext) -> Result<(), BuildError> {
    for (name, dir) in &ctx.package_dirs {
        let manifest = acacia_pkg::manifest::PackageManifest::load(dir)?;
        if !manifest.exports.scripts.is_empty() {
            return Err(
                crate::error::ManagedBuildError::WebPackageScriptExportsUnsupported { package: name.clone() }.into(),
            );
        }
    }

    Ok(())
}

pub(super) fn resolve_package_script_projects(ctx: &BuildContext) -> Result<Vec<PathBuf>, BuildError> {
    let projects = acacia_pkg::csharp::resolve_package_script_projects(&ctx.package_dirs)?;
    for project in &projects {
        eprintln!(
            "  package '{name}': including {} scripts from {} in the entry assembly graph",
            project.script_count,
            project.project_path.display(),
            name = project.package_name,
        );
    }
    Ok(projects.into_iter().map(|project| project.project_path).collect())
}
