use super::{CssEditing, EditorCommandResult, EditorRefreshHint, EditorSession, report_ui_error};
use crate::project;

impl CssEditing for EditorSession {
    fn set_css_stylesheet_field(
        &mut self,
        asset_id: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        match self.edit_context().project(|service, state| {
            project::edit_css_stylesheet_field_journaled(service, state, asset_id, field, value)
        }) {
            Ok(operation) => {
                let refresh_hints = vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.edit_context().record(operation);
                    EditorCommandResult::succeeded(
                        format!("Edited CSS stylesheet {asset_id}.{field}."),
                        "assets",
                        refresh_hints,
                    )
                } else {
                    EditorCommandResult::no_op(
                        format!("CSS stylesheet {asset_id}.{field} already has that value."),
                        "assets",
                        refresh_hints,
                    )
                }
            }
            Err(err) => report_ui_error(self, "CSS stylesheet edit failed", "assets", err),
        }
    }
}
