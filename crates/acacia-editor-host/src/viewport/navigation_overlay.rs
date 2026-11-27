use super::{RenderSurface, ViewportRenderer};
#[cfg(feature = "editor-package-acacia-navigation3d")]
use crate::viewport_contract::ViewportViewMode;

impl ViewportRenderer {
    pub fn set_navigation_overlay_visible(&mut self, visible: bool) {
        self.navigation_overlay_visible = visible;
        self.sync_navigation_overlay_state(self.current_surface);
    }

    pub fn navigation_overlay_visible(&self) -> bool {
        self.navigation_overlay_visible
    }

    pub(super) fn sync_navigation_overlay_state(&mut self, surface: RenderSurface) {
        #[cfg(feature = "editor-package-acacia-navigation3d")]
        {
            let enabled = self.navigation_overlay_visible
                && surface == RenderSurface::Editor
                && self.effective_view_mode() == ViewportViewMode::D3;
            if let Some(config) = self
                .app
                .world
                .get_resource_mut::<acacia_navigation::debug::NavDebugConfig>()
            {
                config.enabled = enabled;
            }
        }

        #[cfg(not(feature = "editor-package-acacia-navigation3d"))]
        let _ = surface;
    }
}
