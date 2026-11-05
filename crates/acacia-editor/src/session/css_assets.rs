use super::{EditorCommandResult, EditorRefreshHint, EditorSession, project};

impl EditorSession {
    pub fn set_css_stylesheet_field(
        &mut self,
        asset_id: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return self.report_project_error("CSS stylesheet edit failed", "assets", error);
            }
        };
        match project::edit_css_stylesheet_field_journaled(
            &service,
            &mut self.workspace.state,
            asset_id,
            field,
            value,
        ) {
            Ok(operation) => {
                let refresh_hints = vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.workspace.record_asset_operation(operation);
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
            Err(err) => self.report_project_error("CSS stylesheet edit failed", "assets", err),
        }
    }
}
