use acacia_core::Aabb2D;
use acacia_core::Entity;
use acacia_ecs::{GlobalTransform2D, GlobalTransform3D};
use acacia_editor_host::world_view::extensions::{
    WorldViewContext, WorldViewGuidePainter, WorldViewInfo, WorldViewProjection, WorldViewSurface,
};
use acacia_editor_protocol::viewport::GizmoKind;
use acacia_editor_theme::viewport::ViewportPalette;
use glam::{Mat4, Vec2, Vec3};

use super::ViewportRenderer;
use super::camera::RenderSurface;
use super::drawing::OverlayMarks;

impl ViewportRenderer {
    /// The colors the viewport's gizmos, outlines, guides and extensions
    /// draw with.
    pub(super) fn palette(&self) -> ViewportPalette {
        ViewportPalette::from_theme()
    }

    pub(super) fn extension_info(&self, surface: RenderSurface) -> WorldViewInfo {
        WorldViewInfo {
            width: self.width,
            height: self.height,
            scale_factor: self.scale_factor,
            surface: match surface {
                RenderSurface::Editor => WorldViewSurface::Editor,
                RenderSurface::Runtime => WorldViewSurface::Runtime,
            },
            view_mode: self.effective_view_mode(),
            navigation_overlay_visible: self.navigation_overlay_visible,
            selected: self.selected_entity(),
            palette: self.palette(),
        }
    }

    pub(super) fn extension_context(&self) -> WorldViewContext<'_> {
        WorldViewContext {
            world: &self.app.world,
            info: self.extension_info(self.current_surface),
            entity_to_node: &self.entity_to_node,
            projection: self,
        }
    }

    pub(super) fn draw_extension_guides(&self, painter: &mut dyn WorldViewGuidePainter) {
        let context = self.extension_context();
        for extension in &self.extensions {
            extension.draw_guides(&context, painter);
        }
    }

    pub fn set_navigation_overlay_visible(&mut self, visible: bool) {
        self.navigation_overlay_visible = visible;
        self.notify_navigation_change();
    }

    pub(super) fn notify_navigation_change(&mut self) {
        let info = self.extension_info(self.current_surface);
        for extension in &mut self.extensions {
            extension.navigation_changed(&mut self.app.world, info);
        }
    }

    pub fn navigation_overlay_visible(&self) -> bool {
        self.navigation_overlay_visible
    }

    pub fn set_ui_selection_highlight(&mut self, id: Option<String>) {
        for extension in &mut self.extensions {
            extension.set_ui_selection(id.clone());
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn ui_document_selection_highlight_rect(&self) -> Option<[f32; 4]> {
        self.extensions
            .iter()
            .find_map(|extension| extension.selection_rect(&self.app.world))
    }

    pub fn ui_document_element_at_normalized(&self, normalized: [f32; 2]) -> Option<String> {
        let context = self.extension_context();
        self.extensions
            .iter()
            .find_map(|extension| extension.element_at(&context, normalized))
    }
}

impl WorldViewProjection for ViewportRenderer {
    fn rect_2d(&self) -> Option<[f32; 4]> {
        self.editor_2d_view_rect()
            .map(|rect| [rect.min.x, rect.min.y, rect.max.x, rect.max.y])
    }

    fn view_projection_3d(&self) -> Mat4 {
        self.editor_view_projection_3d()
    }
    fn screen_camera_preview_rect(&self) -> Option<(Entity, [u32; 4])> {
        self.screen_camera_authoring_preview_rect()
    }
    fn screen_camera_rect(&self, entity: Entity) -> Option<[u32; 4]> {
        self.screen_camera_authoring_rect_for(entity)
    }
    fn viewport_frame_rect(&self) -> Option<[u32; 4]> {
        self.viewport_authoring_frame_rect()
    }
}

pub(super) struct GuidePainter<'a> {
    renderer: &'a ViewportRenderer,
    marks: &'a mut OverlayMarks,
}

impl<'a> GuidePainter<'a> {
    pub(super) fn new(renderer: &'a ViewportRenderer, marks: &'a mut OverlayMarks) -> Self {
        Self { renderer, marks }
    }
}

impl WorldViewGuidePainter for GuidePainter<'_> {
    fn shows(&self, kind: GizmoKind) -> bool {
        self.renderer.shows_gizmo(kind)
    }

    fn rectangle_2d(&mut self, view: [f32; 4], transform: &GlobalTransform2D, size: Vec2, color: [u8; 4]) {
        self.renderer.draw_canvas2d_rect(
            self.marks,
            Aabb2D::new(Vec2::new(view[0], view[1]), Vec2::new(view[2], view[3])),
            transform,
            size.to_array(),
            color,
        );
    }

    fn rectangle_3d(&mut self, transform: &GlobalTransform3D, size: Vec2, projection: Mat4, color: [u8; 4]) {
        self.renderer
            .draw_canvas3d_rect(self.marks, transform, size.to_array(), projection, color);
    }

    fn segment_3d(&mut self, from: Vec3, to: Vec3, projection: Mat4, color: [u8; 4]) {
        if let (Some(from), Some(to)) = (
            self.renderer.project_to_screen(from, projection),
            self.renderer.project_to_screen(to, projection),
        ) {
            self.marks.line(from, to, color);
        }
    }

    fn screen_rectangle(&mut self, rect: [u32; 4], color: [u8; 4]) {
        self.marks.screen_rect(rect, color);
    }
}
