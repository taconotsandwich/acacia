//! The handles of the active node's light: accent squares the pointer grabs
//! to drag the light's range or cone. A drag previews the field in the shown
//! world; the host writes the value it ends at.

use acacia_core::Entity;
use acacia_editor_host::world_view::light_handles::{LightEdit, LightHandle};
use acacia_editor_protocol::viewport::GizmoKind;
use acacia_editor_theme::viewport::rgba_u8;
use glam::Vec2;

use super::ViewportRenderer;
use super::drawing::OverlayMarks;

/// The side of a light handle's square, in logical pixels.
pub(super) const LIGHT_HANDLE_PX: f32 = 8.0;

/// A grabbed light handle: the light's entity and node, the handle as it
/// was grabbed, and the value the drag has reached.
pub(super) struct LightHandleDrag {
    entity: Entity,
    node: String,
    handle: LightHandle,
    value: f32,
}

impl LightHandleDrag {
    fn edit(&self, value: f32) -> LightEdit {
        LightEdit {
            node: self.node.clone(),
            component: self.handle.component,
            field: self.handle.field,
            value,
        }
    }
}

impl ViewportRenderer {
    /// The handles of the active node's light, each with its centre in
    /// buffer pixels. None in the 2D view, while lights are hidden, or when
    /// the node is inactive.
    pub(super) fn light_handles(&self) -> Vec<(LightHandle, Vec2)> {
        if self.editor_2d_view_rect().is_some() || !self.shows_gizmo(GizmoKind::Light) {
            return Vec::new();
        }
        let (Some(view), Some(entity)) = (self.view_3d.as_ref(), self.selected_entity()) else {
            return Vec::new();
        };
        if !self.app.world.is_active_in_hierarchy(entity) {
            return Vec::new();
        }
        view.light_handles(&self.app.world, entity, self.gizmo_camera_view().view_proj)
            .into_iter()
            .filter_map(|handle| Some((handle, self.screen_position(handle.at)?)))
            .collect()
    }

    /// The light handle whose square holds buffer pixel `(x, y)`.
    fn light_handle_at(&self, x: f32, y: f32) -> Option<LightHandle> {
        let point = Vec2::new(x, y);
        let half = LIGHT_HANDLE_PX * 0.5 * self.scale_factor as f32;
        self.light_handles()
            .into_iter()
            .find(|(_, centre)| {
                let offset = (*centre - point).abs();
                offset.x <= half && offset.y <= half
            })
            .map(|(handle, _)| handle)
    }

    /// Grab the light handle at buffer pixel `(x, y)`: the field it drags,
    /// at its value.
    pub(super) fn begin_light_drag(&mut self, x: f64, y: f64) -> Option<LightEdit> {
        let handle = self.light_handle_at(x as f32, y as f32)?;
        let drag = LightHandleDrag {
            entity: self.selected_entity()?,
            node: self.selected_node_id()?.to_owned(),
            handle,
            value: handle.value,
        };
        let edit = drag.edit(handle.value);
        self.light_drag = Some(drag);
        Some(edit)
    }

    /// Drag the grabbed light handle to buffer pixel `(x, y)` and preview the
    /// field at the value there in the shown world. A ray that gives no value
    /// leaves the field where it was.
    pub(super) fn light_drag_to(&mut self, x: f64, y: f64) -> Option<LightEdit> {
        let (origin, direction) = self.camera_ray(x as f32, y as f32);
        let drag = self.light_drag.as_mut()?;
        if let Some(value) = drag.handle.value_along(origin, direction) {
            drag.value = value;
            (drag.handle.write)(&mut self.app.world, drag.entity, value);
        }
        Some(drag.edit(drag.value))
    }

    /// Let go of the grabbed light handle: keep the value it reached, or put
    /// the field back to the value it was grabbed at.
    pub(super) fn end_light_drag(&mut self, keep: bool) -> Option<LightEdit> {
        let drag = self.light_drag.take()?;
        if keep {
            return Some(drag.edit(drag.value));
        }
        (drag.handle.write)(&mut self.app.world, drag.entity, drag.handle.value);
        Some(drag.edit(drag.handle.value))
    }

    /// Draw each handle of the active node's light as an accent square.
    pub(super) fn draw_light_handles(&self, marks: &mut OverlayMarks) {
        let color = rgba_u8(self.palette().accent);
        let half = LIGHT_HANDLE_PX * 0.5 * self.scale_factor as f32;
        for (_, centre) in self.light_handles() {
            let [a, b, c, d] = [
                centre + Vec2::new(-half, -half),
                centre + Vec2::new(half, -half),
                centre + Vec2::new(half, half),
                centre + Vec2::new(-half, half),
            ]
            .map(|corner| corner.to_array());
            marks.triangle([a, b, c], color);
            marks.triangle([a, c, d], color);
        }
    }
}
