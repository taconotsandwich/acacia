use crate::state::EditorPanelSnapshot;

use super::EditorSession;

impl EditorSession {
    /// Fill the snapshot fields that only a session can read.
    ///
    /// Every `Query` route is answered from a published snapshot, so each live
    /// service a query used to reach through the session -- here the play
    /// session, the launcher recents and the Graph authoring session -- has to
    /// travel with the snapshot instead. Failures travel too: the message a
    /// query would have reported is carried in place of the value, so the
    /// snapshot answer and the session answer stay identical.
    pub(super) fn fill_query_facts(&self, snapshot: &mut EditorPanelSnapshot) {
        snapshot.play_state_snapshot = self.play_snapshot();
        snapshot.recent_projects = self.recent_projects();
        #[cfg(feature = "editor-package-acacia-graph")]
        {
            snapshot.graph_editor = self.graph_snapshot();
            snapshot.graph_node_create_options = self.graph_node_create_options();
        }
    }
}
