use super::{CssEditing, EditorCommandResult, EditorSession, commit_ui_edit};
use crate::project;

impl CssEditing for EditorSession {
    fn set_css_stylesheet_field(&mut self, asset_id: &str, field: &str, value: &str) -> EditorCommandResult {
        let outcome = self.edit_context().project(|service, state| {
            project::edit_css_stylesheet_field_journaled(service, state, asset_id, field, value)
        });
        commit_ui_edit(
            self,
            outcome,
            "assets",
            "CSS stylesheet edit failed",
            format!("Edited CSS stylesheet {asset_id}.{field}."),
            format!("CSS stylesheet {asset_id}.{field} already has that value."),
        )
    }
}
