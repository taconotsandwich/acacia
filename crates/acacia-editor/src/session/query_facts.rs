use std::path::PathBuf;

use crate::state::EditorPanelSnapshot;

use super::EditorSession;

impl EditorSession {
    /// Fill the snapshot fields that only a session can read.
    ///
    /// Every `Query` route is answered from a published snapshot, so each live
    /// service a query used to reach through the session -- the play session,
    /// the launcher recents, the project import catalog and the Graph authoring
    /// session -- has to travel with the snapshot
    /// instead. Failures travel too: the message a
    /// query would have reported is carried in place of the value, so the
    /// snapshot answer and the session answer stay identical. The launcher
    /// recents are filled with the other facts read from files.
    pub(super) fn fill_query_facts(&self, snapshot: &mut EditorPanelSnapshot) {
        snapshot.play_state_snapshot = self.play_snapshot();
        let project_root = PathBuf::from(self.project_path());
        if project_root.as_os_str().is_empty() {
            snapshot.asset_importers = Err(String::new());
        } else {
            snapshot.asset_importers = self.importer_metadata();
        }
        #[cfg(feature = "editor-package-acacia-graph")]
        {
            snapshot.graph_editor = self.graph_snapshot();
            snapshot.graph_node_create_options = self.graph_node_create_options();
        }
    }

    fn importer_metadata(&self) -> Result<Vec<acacia_import::ImporterMetadata>, String> {
        self.project_import_service()
            .and_then(|service| service.catalog_snapshot().map_err(Into::into))
            .map(|catalog| {
                catalog
                    .importers()
                    .iter()
                    .map(|entry| entry.metadata().clone())
                    .collect()
            })
            .map_err(|error| error.to_string())
    }
}
