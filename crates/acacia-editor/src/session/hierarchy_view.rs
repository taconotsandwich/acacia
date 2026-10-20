use super::EditorSession;
use crate::state::Node;

impl EditorSession {
    /// Read the nodes the hierarchy shows without cloning their authored
    /// values or reading files. During Play these are the live world's nodes.
    pub fn with_hierarchy_nodes<T>(&self, read: impl FnOnce(&[Node]) -> T) -> T {
        if let Some(nodes) = self.play_world_nodes() {
            read(&nodes)
        } else {
            read(self.workspace.state.expanded_nodes())
        }
    }
}
