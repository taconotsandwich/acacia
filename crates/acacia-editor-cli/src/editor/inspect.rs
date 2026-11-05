use std::path::Path;

use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue, routes::api};

use super::fail_if_error;
use crate::error::EditorCliError as CliError;

const NODE_FILE_FORMAT_VERSION: u64 = 1;

pub(super) fn inspect_project(
    host: &EditorHost,
    session: &mut EditorSession,
    project: &Path,
) -> Result<usize, CliError> {
    let enter = host.dispatch(
        session,
        EditorHostRequest::new(api::EDITOR_APPLICATION_ENTER_PLAY_MODE),
    );
    fail_if_error("enter play mode", &enter)?;

    let result = (|| {
        let step = host.dispatch(
            session,
            EditorHostRequest::new(api::EDITOR_APPLICATION_STEP_FRAME)
                .with_argument("frames", 1_u64.into()),
        );
        fail_if_error("step frame", &step)?;

        let snapshot = host.dispatch(
            session,
            EditorHostRequest::new(api::EDITOR_APPLICATION_PLAY_STATE_SNAPSHOT),
        );
        fail_if_error("read play snapshot", &snapshot)?;
        validate_snapshot(snapshot.value.as_ref(), project)
    })();

    let exit = host.dispatch(
        session,
        EditorHostRequest::new(api::EDITOR_APPLICATION_EXIT_PLAY_MODE),
    );
    fail_if_error("exit play mode", &exit)?;
    let state = host.dispatch(
        session,
        EditorHostRequest::new(api::EDITOR_APPLICATION_PLAY_MODE_STATE),
    );
    fail_if_error("read final play state", &state)?;
    if state.value.as_ref().and_then(EditorHostValue::as_str) != Some("Edit") {
        return Err(CliError::Other(
            "editor inspect did not return to edit mode".to_string(),
        ));
    }
    result
}

fn validate_snapshot(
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
    if version != Some(NODE_FILE_FORMAT_VERSION) {
        return Err(CliError::Other(format!(
            "editor inspect expected node file format version {} for {}",
            NODE_FILE_FORMAT_VERSION,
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
#[path = "../tests/editor/inspect/mod.rs"]
mod tests;
