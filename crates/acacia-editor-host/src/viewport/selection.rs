use acacia_core::Entity;
use acacia_ecs::{GlobalTransform2D, GlobalTransform3D, LocalTransform2D};
use acacia_render3d::components::MeshFilter3D;
use glam::Vec3;

use super::camera::framed_view_height;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use super::picking2d;
use super::ViewportRenderer;

/// The editor's canonical viewport selection accent (amber). Single source of
/// truth for every viewport selection overlay so the highlight colour never
/// drifts between the 3D silhouette overlay and the UI-document preview.
pub(super) const VIEWPORT_SELECTION_ACCENT_RGBA: [u8; 4] = [255, 210, 64, 230];

impl ViewportRenderer {
    /// Mirror the host's current selection so the gizmo follows it; `None` hides
    /// it. Cheap; pushed from `apply_refresh` when the selection changes.
    pub fn set_selection(&mut self, node_id: Option<String>) {
        self.selected_node = node_id;
    }

    /// The node id the gizmo is currently bound to, if any.
    pub fn selected_node_id(&self) -> Option<&str> {
        self.selected_node.as_deref()
    }

    /// World-space position the gizmo sits at: the selected node's world
    /// transform from the preview world, or `None` when nothing resolvable is
    /// selected — including a general node, which carries no transform of any
    /// kind, so the gizmo draws nothing and hit-tests/drags no-op.
    pub(super) fn selected_world_position(&self) -> Option<Vec3> {
        let entity = self.selected_entity()?;
        self.world_position_of(entity)
    }

    pub(super) fn selected_entity(&self) -> Option<Entity> {
        let node_id = self.selected_node.as_deref()?;
        self.entity_to_node
            .iter()
            .find_map(|(entity, id)| (id == node_id).then_some(*entity))
    }

    /// World-space position of `entity` from the preview world's transforms, or
    /// `None` when it carries none (a general-node entity has no transform).
    fn world_position_of(&self, entity: Entity) -> Option<Vec3> {
        self.app
            .world
            .get_component::<GlobalTransform3D>(entity)
            .map(|t| t.position)
            .or_else(|| {
                self.app
                    .world
                    .get_component::<GlobalTransform2D>(entity)
                    .map(|t| Vec3::new(t.position.x, t.position.y, 0.0))
            })
            .or_else(|| {
                self.app
                    .world
                    .get_component::<LocalTransform2D>(entity)
                    .map(|t| Vec3::new(t.position.x, t.position.y, 0.0))
            })
    }

    /// Frame the selected node in the editor camera. Returns false when no
    /// selected node resolves to a loaded viewport entity (or it has no
    /// transform, e.g. a general node — the caller then falls back to framing a
    /// resolved ancestor via [`frame_node`](Self::frame_node)).
    pub fn frame_selected(&mut self) -> bool {
        let Some(node_id) = self.selected_node.clone() else {
            return false;
        };
        self.frame_node(&node_id)
    }

    /// Frame a specific node id in the editor camera, independent of the gizmo
    /// selection. Returns false when the id resolves to no loaded entity or the
    /// entity carries no transform (a general node), which is the signal the
    /// caller uses to walk up to a frameable ancestor or no-op with a status.
    pub fn frame_node(&mut self, node_id: &str) -> bool {
        let Some(entity) = self
            .entity_to_node
            .iter()
            .find_map(|(entity, id)| (id == node_id).then_some(*entity))
        else {
            return false;
        };
        let Some(position) = self.world_position_of(entity) else {
            return false;
        };
        let bounds = self.framing_bounds(entity);
        let center = bounds.map_or(position, |(center, _)| center);
        if self.editor_2d_view_requested() && self.has_2d_editor_surface() {
            self.frame_in_2d_view(center, bounds.map(|(_, radius)| radius));
            return true;
        }
        self.editor_camera
            .frame(center, bounds.map_or(1.0, |(_, radius)| radius));
        true
    }

    /// The world centre and radius of `entity`'s mesh bounds or sprite quad.
    fn framing_bounds(&self, entity: Entity) -> Option<(Vec3, f32)> {
        self.mesh_framing_bounds(entity)
            .or_else(|| self.sprite_framing_bounds(entity))
    }

    fn mesh_framing_bounds(&self, entity: Entity) -> Option<(Vec3, f32)> {
        let filter = self.app.world.get_component::<MeshFilter3D>(entity)?;
        let mesh = filter.mesh.get()?;
        let transform = self
            .app
            .world
            .get_component::<GlobalTransform3D>(entity)
            .map(|transform| *transform)?;
        let min = Vec3::from_array(mesh.bounds.min);
        let max = Vec3::from_array(mesh.bounds.max);
        let center =
            transform.position + transform.rotation * ((min + max) * 0.5 * transform.scale);
        let radius = ((max - min) * 0.5 * transform.scale.abs())
            .length()
            .max(0.5);
        Some((center, radius))
    }

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    fn sprite_framing_bounds(&self, entity: Entity) -> Option<(Vec3, f32)> {
        let corners = picking2d::sprite_corners(self, entity)?;
        let center = (corners[0] + corners[2]) * 0.5;
        Some((center.extend(0.0), corners[0].distance(corners[2]) * 0.5))
    }

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    fn sprite_framing_bounds(&self, entity: Entity) -> Option<(Vec3, f32)> {
        let _ = entity;
        None
    }

    /// Centre the 2D view on `center` and, for known bounds, zoom it to show
    /// them as the 3D view frames them.
    fn frame_in_2d_view(&mut self, center: Vec3, radius: Option<f32>) {
        self.seed_editor_camera_2d();
        self.editor_camera_2d_position = center.truncate();
        if let Some(radius) = radius {
            self.editor_camera_2d_world_height = Some(framed_view_height(radius));
        }
    }
}
