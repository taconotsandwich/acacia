//! Rename an Acacia project by renaming its `<name>.acaprj` manifest.

use std::path::Path;

use acacia_editor_protocol::routes::api;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    error::CliError,
    routes::{self, RouteCall, RouteReport},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RenameArguments {
    name: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct RenameReport {
    old_name: String,
    new_name: String,
    manifest_path: String,
    save_name: String,
    save_name_written: bool,
}

pub fn cmd_rename(project: &Path, name: &str, json_output: bool) -> Result<(), CliError> {
    routes::run_in_foreground(api::PROJECT_RENAME, Some(project), json!({ "name": name }))?.finish(|value| {
        if json_output {
            println!("{value}");
            return Ok(());
        }
        let report: RenameReport = serde_json::from_value(value)?;
        let manifest_file = Path::new(&report.manifest_path)
            .file_name()
            .map(|file| file.to_string_lossy().into_owned())
            .unwrap_or_else(|| report.manifest_path.clone());
        if report.save_name_written {
            eprintln!(
                "renamed '{}' to '{}' ({manifest_file}); wrote [project].save_name = \"{}\" so saves stay linked",
                report.old_name, report.new_name, report.save_name
            );
        } else {
            eprintln!(
                "renamed '{}' to '{}' ({manifest_file}); save data uses '{}'",
                report.old_name, report.new_name, report.save_name
            );
        }
        Ok(())
    })
}

pub(crate) fn run_rename(call: &RouteCall) -> Result<RouteReport, CliError> {
    call.ensure_running()?;
    let project = call.required_project()?;
    let arguments: RenameArguments = serde_json::from_value(call.arguments.clone())?;
    let result = acacia_project::manifest::rename_project(project, &arguments.name)?;
    let report = RenameReport {
        old_name: result.old_name,
        new_name: result.new_name,
        manifest_path: result.new_manifest.display().to_string(),
        save_name: result.save_name,
        save_name_written: result.save_name_written,
    };
    Ok(RouteReport {
        value: serde_json::to_value(report)?,
        failure: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_project::manifest::ProjectManifest;

    #[test]
    fn cli_rename_writes_save_name_when_missing_and_keeps_folder() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("my-folder");
        std::fs::create_dir_all(&project_dir).unwrap();
        std::fs::write(
            project_dir.join("old-title.acaprj"),
            "[project]\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n",
        )
        .unwrap();

        cmd_rename(&project_dir, "new-title", true).unwrap();

        assert!(project_dir.is_dir());
        assert!(project_dir.join("new-title.acaprj").is_file());
        assert!(!project_dir.join("old-title.acaprj").exists());
        let loaded = ProjectManifest::load(&project_dir).unwrap();
        assert_eq!(loaded.project.name, "new-title");
        assert_eq!(loaded.project.save_name.as_deref(), Some("old-title"));
        assert_eq!(loaded.project.effective_save_name(), "old-title");
    }
}
