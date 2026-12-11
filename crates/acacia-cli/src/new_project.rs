use std::path::Path;

use acacia_project::scaffold::ScaffoldOptions;

use crate::error::CliError;

pub fn cmd_new(name: &str, force: bool, template: &str, no_git: bool) -> Result<(), CliError> {
    let _span = tracing::info_span!(target: "acacia::cli", "new_project", template).entered();
    let project_dir = Path::new(name);
    let project_name = project_dir.file_name().and_then(|n| n.to_str()).unwrap_or(name);
    let options = ScaffoldOptions {
        force,
        template_id: template.to_string(),
        skip_git_init: no_git,
    };
    acacia_project::scaffold::create_project(project_dir, project_name, options)
        .map_err(|e| CliError::Other(e.to_string()))?;

    Ok(())
}

#[cfg(test)]
#[path = "tests/new_project/mod.rs"]
mod tests;
