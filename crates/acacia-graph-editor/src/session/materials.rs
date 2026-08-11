use super::*;

impl<S: BorrowMut<EditorSession>> GraphSession<S> {
    pub(crate) fn create_shader_graph_material(
        &mut self,
        name: &str,
        graph_asset: &str,
    ) -> (EditorCommandResult, Option<String>) {
        let service = match self.editor().project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return (
                    self.report_graph_error("Shader Graph material create failed", error.into()),
                    None,
                );
            }
        };
        match project::create_shader_graph_material_asset(
            &service,
            self.editor_mut().edit_context().state(),
            name,
            graph_asset,
        ) {
            Ok((path, asset_id)) => (
                EditorCommandResult::succeeded(
                    format!("Created Shader Graph material asset {path}."),
                    "assets",
                    vec![
                        EditorRefreshHint::Assets,
                        EditorRefreshHint::Inspector,
                        EditorRefreshHint::Console,
                    ],
                ),
                Some(asset_id.to_string()),
            ),
            Err(error) => (
                self.report_graph_error("Shader Graph material create failed", error),
                None,
            ),
        }
    }
}
