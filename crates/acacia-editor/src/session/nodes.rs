#[path = "nodes/components.rs"]
mod components;
#[path = "nodes/hierarchy.rs"]
mod hierarchy;
#[path = "nodes/inspector.rs"]
mod inspector;
#[path = "nodes/instances.rs"]
mod instances;
#[path = "nodes/script_fields.rs"]
mod script_fields;
#[path = "nodes/transforms.rs"]
mod transforms;

use crate::session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::state::EditorStateError;

impl EditorSession {
    pub(super) fn node_owner_result(
        &mut self,
        result: Result<(), EditorStateError>,
        success_message: impl Into<String>,
        error_prefix: &str,
    ) -> EditorCommandResult {
        match result {
            Ok(()) => EditorCommandResult::succeeded(
                success_message,
                "inspector",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("{error_prefix}: {err}");
                self.workspace.state.report_error(&message, "inspector");
                EditorCommandResult::failed(
                    message,
                    "inspector",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }
}
