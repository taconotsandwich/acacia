use std::path::Path;

use acacia_editor::host::{EditorHost, EditorHostRequest, EditorHostValue};

use super::fail_if_error;
use crate::error::EditorCliError as CliError;

const NODE_FILE_FORMAT_V1: u64 = 1;

pub(super) fn inspect_project(host: &mut EditorHost, project: &Path) -> Result<usize, CliError> {
    let enter = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.EditorApplication.EnterPlayMode",
    ));
    fail_if_error("enter play mode", &enter)?;

    let result = (|| {
        let step = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.EditorApplication.StepFrame")
                .with_argument("frames", 1_u64.into()),
        );
        fail_if_error("step frame", &step)?;

        let snapshot = host.dispatch(EditorHostRequest::value(
            "Acacia.Editor.EditorApplication.PlayStateSnapshot",
        ));
        fail_if_error("read play snapshot", &snapshot)?;
        validate_v1_snapshot(snapshot.value.as_ref(), project)
    })();

    let exit = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.EditorApplication.ExitPlayMode",
    ));
    fail_if_error("exit play mode", &exit)?;
    let state = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.EditorApplication.PlayModeState",
    ));
    fail_if_error("read final play state", &state)?;
    if state.value.as_ref().and_then(EditorHostValue::as_str) != Some("Edit") {
        return Err(CliError::Other(
            "editor inspect did not return to edit mode".to_string(),
        ));
    }
    result
}

fn validate_v1_snapshot(
    snapshot: Option<&EditorHostValue>,
    project: &Path,
) -> Result<usize, CliError> {
    let Some(EditorHostValue::Object(fields)) = snapshot else {
        return Err(CliError::Other(format!(
            "editor inspect returned no world for {}",
            project.display()
        )));
    };
    let version = fields
        .get("node_file")
        .and_then(|value| match value {
            EditorHostValue::Object(header) => header.get("format_version"),
            _ => None,
        })
        .and_then(EditorHostValue::as_u64);
    if version != Some(NODE_FILE_FORMAT_V1) {
        return Err(CliError::Other(format!(
            "editor inspect expected a v1 world for {}",
            project.display()
        )));
    }
    let node_count = fields
        .get("node")
        .and_then(|value| match value {
            EditorHostValue::List(nodes) => Some(nodes.len()),
            _ => None,
        })
        .unwrap_or_default();
    if node_count == 0 {
        return Err(CliError::Other(format!(
            "editor inspect found an empty world for {}",
            project.display()
        )));
    }
    Ok(node_count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::{editor_host_with_manifest, fail_if_error};

    #[test]
    fn inspect_runs_one_headless_frame_for_core_sample() {
        let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/core");
        let mut host = editor_host_with_manifest(Some(&project)).unwrap();
        host.set_play_backend(Box::new(acacia_editor_runtime::RuntimePlayBackend::new()));
        let opened = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Launcher.Launcher.OpenProject")
                .with_argument("path", project.display().to_string().into()),
        );
        fail_if_error("open project", &opened).unwrap();

        assert_eq!(inspect_project(&mut host, &project).unwrap(), 1);
    }
}
