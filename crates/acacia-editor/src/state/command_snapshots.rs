use super::EditorState;
use super::command_state::{AssetState, WorldState};

impl EditorState {
    pub(super) fn current_world_state(&self) -> WorldState {
        WorldState {
            nodes: self.nodes.clone(),
            selection: self.current_selection(),
            viewport_status: self.viewport_status.clone(),
        }
    }

    pub(super) fn current_asset_state(&self) -> AssetState {
        AssetState {
            assets: self.assets.clone(),
            selection: self.current_selection(),
            viewport_status: self.viewport_status.clone(),
        }
    }

    pub(super) fn apply_world_state(&mut self, world_state: &WorldState) {
        self.nodes = world_state.nodes.clone();
        self.rebuild_expanded();
        self.apply_selection_state(&world_state.selection, &world_state.viewport_status);
        self.clear_stale_inspector_lock();
    }

    pub(super) fn apply_asset_state(&mut self, asset_state: &AssetState) {
        self.assets = asset_state.assets.clone();
        self.prune_asset_import_diagnostics();
        // Undoable asset changes (move/delete) and undo/redo replay all funnel
        // through here, so keep the browser folder valid on every path, matching
        // the non-undoable `set_assets` load path.
        self.clear_stale_asset_browser_folder();
        self.apply_selection_state(&asset_state.selection, &asset_state.viewport_status);
        self.clear_stale_inspector_lock();
    }
}
