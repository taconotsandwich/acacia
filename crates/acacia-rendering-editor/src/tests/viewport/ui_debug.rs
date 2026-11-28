use super::ViewportRenderer;
use acacia_ecs::IncludeInactive;

impl ViewportRenderer {
    #[doc(hidden)]
    pub fn ui_overlay_debug_counts(&self) -> (usize, usize, usize, usize, usize, usize, usize) {
        let counts = self.ui_canvas_debug_counts();
        let entries = self
            .app
            .world
            .get_resource::<acacia_ui_paint::UiOverlayDrawList>()
            .map_or(0, |list| list.entries.len());
        (
            counts.0, counts.1, counts.2, counts.3, entries, counts.4, counts.5,
        )
    }

    #[doc(hidden)]
    pub fn ui_screen_camera_debug_counts(
        &self,
    ) -> (usize, usize, usize, usize, usize, usize, usize) {
        let counts = self.ui_canvas_debug_counts();
        let entries = self
            .app
            .world
            .get_resource::<acacia_ui_paint::UiScreenCameraDrawList>()
            .map_or(0, |list| list.entries.len());
        (
            counts.0, counts.1, counts.2, counts.3, entries, counts.4, counts.5,
        )
    }

    #[doc(hidden)]
    pub fn ui_world_space_debug_counts(&self) -> (usize, usize, usize, usize, usize, usize, usize) {
        let counts = self.ui_canvas_debug_counts();
        let entries = self
            .app
            .world
            .get_resource::<acacia_ui_paint::UiWorldSpaceDrawList>()
            .map_or(0, |list| list.entries.len());
        (
            counts.0, counts.1, counts.2, counts.3, entries, counts.4, counts.5,
        )
    }

    fn ui_canvas_debug_counts(&self) -> (usize, usize, usize, usize, usize, usize) {
        let assets = self
            .app
            .world
            .get_resource::<acacia_ui_mount::UiDocumentAssets>();
        let mut canvases = 0;
        let mut loaded_documents = 0;
        let mut cached_documents = 0;
        self.app
            .world
            .for_each_instance::<acacia_ui_mount::UICanvas>(IncludeInactive, |_, canvas| {
                canvases += 1;
                loaded_documents += usize::from(canvas.document.get().is_some());
                cached_documents += usize::from(
                    assets
                        .as_ref()
                        .is_some_and(|assets| assets.get(canvas.document.id()).is_some()),
                );
            });
        let mounted = self
            .app
            .world
            .get_resource::<acacia_ui_mount::UiDocumentStore>()
            .map_or(0, |store| store.iter().count());
        let batches = self
            .app
            .world
            .get_resource::<acacia_ui_paint::UiDrawList>()
            .map_or(0, |list| list.batches.len());
        let rects = self
            .app
            .world
            .get_resource::<acacia_ui_paint::UiDrawList>()
            .map_or(0, |list| list.rect_instances.len());
        (
            canvases,
            cached_documents,
            loaded_documents,
            mounted,
            batches,
            rects,
        )
    }
}
