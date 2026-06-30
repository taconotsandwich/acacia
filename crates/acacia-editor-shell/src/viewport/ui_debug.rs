use super::ViewportRenderer;

impl ViewportRenderer {
    #[allow(dead_code)]
    pub fn ui_overlay_debug_counts(&self) -> (usize, usize, usize, usize, usize, usize, usize) {
        let canvas_refs = self.app.world.iter_all_instances::<acacia_ui::UICanvas>();
        let counts = self.ui_canvas_debug_counts(&canvas_refs);
        let entries = self
            .app
            .world
            .get_resource::<acacia_ui_paint::UiOverlayDrawList>()
            .map_or(0, |list| list.entries.len());
        (
            counts.0, counts.1, counts.2, counts.3, entries, counts.4, counts.5,
        )
    }

    #[allow(dead_code)]
    pub fn ui_screen_camera_debug_counts(
        &self,
    ) -> (usize, usize, usize, usize, usize, usize, usize) {
        let canvas_refs = self.app.world.iter_all_instances::<acacia_ui::UICanvas>();
        let counts = self.ui_canvas_debug_counts(&canvas_refs);
        let entries = self
            .app
            .world
            .get_resource::<acacia_ui_paint::UiScreenCameraDrawList>()
            .map_or(0, |list| list.entries.len());
        (
            counts.0, counts.1, counts.2, counts.3, entries, counts.4, counts.5,
        )
    }

    #[allow(dead_code)]
    pub fn ui_world_space_debug_counts(&self) -> (usize, usize, usize, usize, usize, usize, usize) {
        let canvas_refs = self.app.world.iter_all_instances::<acacia_ui::UICanvas>();
        let counts = self.ui_canvas_debug_counts(&canvas_refs);
        let entries = self
            .app
            .world
            .get_resource::<acacia_ui_paint::UiWorldSpaceDrawList>()
            .map_or(0, |list| list.entries.len());
        (
            counts.0, counts.1, counts.2, counts.3, entries, counts.4, counts.5,
        )
    }

    fn ui_canvas_debug_counts(
        &self,
        canvas_refs: &[(acacia_core::Entity, &acacia_ui::UICanvas)],
    ) -> (usize, usize, usize, usize, usize, usize) {
        let canvases = canvas_refs.len();
        let loaded_documents = canvas_refs
            .iter()
            .filter(|(_entity, canvas)| canvas.document.get().is_some())
            .count();
        let cached_documents = self
            .app
            .world
            .get_resource::<acacia_ui::UiDocumentAssets>()
            .map_or(0, |assets| {
                canvas_refs
                    .iter()
                    .filter(|(_entity, canvas)| assets.get(canvas.document.id()).is_some())
                    .count()
            });
        let mounted = self
            .app
            .world
            .get_resource::<acacia_ui::UiDocumentStore>()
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
