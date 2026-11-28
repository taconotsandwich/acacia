macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_editor::package::PreviewMarkers;
use glam::Vec3;

use super::ViewportRenderer;
use acacia_editor_host::viewport_contract::ViewportViewMode;

impl ViewportRenderer {
    /// Add a package preview's read-only markers to an isolated asset
    /// preview, framing their bounds when `frame` is set. The caller clears
    /// the previous preview through `reload_world`; all markers join that
    /// same lifetime and are rendered by the normal GPU mesh path.
    #[doc(hidden)]
    $test_visibility fn show_preview_markers(&mut self, markers: &PreviewMarkers, frame: bool) {
        if let Some(view) = self.view_3d.as_ref() {
            let entities = view.spawn_preview_markers(&mut self.app.world, markers);
            self.world_entities.extend(entities);
        }
        self.set_selection(None);
        self.set_view_mode(ViewportViewMode::D3);
        if frame {
            let min = Vec3::from_array(markers.bounds_min);
            let max = Vec3::from_array(markers.bounds_max);
            self.editor_camera
                .frame((min + max) * 0.5, ((max - min).length() * 0.6).max(0.1));
        }
    }
}

    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));
