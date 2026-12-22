use acacia_launcher::LauncherError;
use acacia_launcher::project::{NewProject, ProjectStart, create_project};
use acacia_launcher::store::LauncherStore;
use acacia_project::scaffold::ProjectError;

use crate::error::CliError;

/// Create the project in the folder `name` through the launcher, whose list it
/// joins.
pub fn cmd_new(store: &LauncherStore, name: &str, force: bool, template: &str, no_git: bool) -> Result<(), CliError> {
    let _span = tracing::info_span!(target: "acacia::cli", "new_project", template).entered();
    let new = NewProject {
        force,
        skip_git_init: no_git,
        ..NewProject::at(name, ProjectStart::Template(template.to_string()))
    };
    let mut config = store.load_config()?.config;
    create_project(store, &mut config, &new).map_err(|error| match error {
        LauncherError::ProjectCreate(error) => CliError::Project(error),
        LauncherError::ProjectAlreadyExists(path) => ProjectError::DirectoryExists { path: path.into() }.into(),
        error => error.into(),
    })?;
    Ok(())
}

#[cfg(test)]
#[path = "tests/new_project/mod.rs"]
mod tests;
