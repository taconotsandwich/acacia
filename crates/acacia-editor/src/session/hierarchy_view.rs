use std::path::Path;
use std::sync::Arc;

use acacia_api_desc::RoleScope;
use acacia_asset::RuntimeRole;

use super::EditorSession;
use crate::presentation::role_view::OutsideWorld;
use crate::state::Node;

impl EditorSession {
    /// Read the nodes the hierarchy shows without cloning their authored
    /// values or reading files. During Play these are the live world's nodes.
    pub fn with_hierarchy_nodes<T>(&self, read: impl FnOnce(&[Arc<Node>]) -> T) -> T {
        if let Some(nodes) = self.play_world_nodes() {
            read(&nodes)
        } else {
            read(self.workspace.state.expanded_nodes())
        }
    }

    /// The role the Hierarchy is viewed as, or `None` for both. A running
    /// world holds only what its own role loaded, so it is viewed as both.
    fn viewed_role(&self) -> Option<RuntimeRole> {
        if self.play_session_state().is_active() {
            return None;
        }
        match self.presentation.hierarchy.role {
            RoleScope::Any => None,
            RoleScope::Client => Some(RuntimeRole::Client),
            RoleScope::Server => Some(RuntimeRole::Server),
        }
    }

    /// Read the engine packages the viewed role is asked with again if the
    /// project's `<name>.acaprj` changed.
    pub(super) fn reread_role_packages(&self) {
        let project = self.project_path();
        if self.viewed_role().is_some() && !project.is_empty() {
            self.role_view.reread_packages(Path::new(project));
        }
    }

    /// What of the authored world is outside the viewed role.
    pub(super) fn outside_role(&self) -> Option<Arc<OutsideWorld>> {
        self.role_view.project(&self.workspace.state, self.viewed_role()?)
    }
}
