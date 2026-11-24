//! One sample's check: open it, play a frame, read its world back, and stop.

use std::path::Path;

use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, EditorHostValue, routes::api};

const NODE_FILE_FORMAT_VERSION: u64 = 1;

fn fail_if_error(action: &str, response: &EditorHostResponse) -> Result<(), String> {
    match &response.error {
        Some(error) => Err(format!("{action} failed: {}", error.message)),
        None => Ok(()),
    }
}

pub(super) fn inspect_project(project: &Path) -> Result<(), String> {
    let (host, mut session) =
        acacia_editor_cli::open_in_process(Some(project)).map_err(|err| err.to_string())?;

    let enter = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_APPLICATION_ENTER_PLAY_MODE),
    );
    fail_if_error("enter play mode", &enter)?;

    let result = (|| {
        let step = host.dispatch(
            &mut session,
            EditorHostRequest::new(api::EDITOR_APPLICATION_STEP_FRAME)
                .with_argument("frames", 1_u64.into()),
        );
        fail_if_error("step frame", &step)?;

        let snapshot = host.dispatch(
            &mut session,
            EditorHostRequest::new(api::EDITOR_APPLICATION_PLAY_STATE_SNAPSHOT),
        );
        fail_if_error("read play snapshot", &snapshot)?;
        validate_snapshot(snapshot.value.as_ref(), project)
    })();

    let exit = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_APPLICATION_EXIT_PLAY_MODE),
    );
    fail_if_error("exit play mode", &exit)?;
    let state = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_APPLICATION_PLAY_MODE_STATE),
    );
    fail_if_error("read final play state", &state)?;
    if state.value.as_ref().and_then(EditorHostValue::as_str) != Some("Edit") {
        return Err("inspection did not return to edit mode".to_string());
    }
    result
}

fn validate_snapshot(snapshot: Option<&EditorHostValue>, project: &Path) -> Result<(), String> {
    let Some(EditorHostValue::Object(fields)) = snapshot else {
        return Err(format!(
            "inspection returned no world for {}",
            project.display()
        ));
    };
    let version = fields
        .get("node_file")
        .and_then(|value| match value {
            EditorHostValue::Object(header) => header.get("format_version"),
            _ => None,
        })
        .and_then(EditorHostValue::as_u64);
    if version != Some(NODE_FILE_FORMAT_VERSION) {
        return Err(format!(
            "inspection expected node file format version {} for {}",
            NODE_FILE_FORMAT_VERSION,
            project.display()
        ));
    }
    let has_nodes = matches!(
        fields.get("node"),
        Some(EditorHostValue::List(nodes)) if !nodes.is_empty()
    );
    if !has_nodes {
        return Err(format!(
            "inspection found an empty world for {}",
            project.display()
        ));
    }
    Ok(())
}
