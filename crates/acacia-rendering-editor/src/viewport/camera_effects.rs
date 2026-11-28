use super::{ViewportRenderer, ViewportViewMode};

impl ViewportRenderer {
    pub fn follows_game_camera_effects(&self) -> bool {
        self.follow_game_camera_effects
    }

    pub fn set_follow_game_camera_effects(&mut self, enabled: bool) {
        if self.follow_game_camera_effects != enabled {
            self.follow_game_camera_effects = enabled;
            self.sync_camera_effects();
        }
    }

    pub(super) fn sync_camera_effects(&mut self) {
        let follow = self.follow_game_camera_effects && self.view_mode == ViewportViewMode::D3;
        let changed = self
            .view_3d
            .as_mut()
            .is_some_and(|view| view.sync_camera_effects(&mut self.app.world, follow));
        if changed {
            self.invalidate_convergence();
        }
    }
}
