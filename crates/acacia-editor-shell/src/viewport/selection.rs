use acacia_core::Entity;
use acacia_ecs::{GlobalTransform2D, GlobalTransform3D, LocalTransform2D};
use acacia_render3d::components::MeshFilter3D;
use glam::{Vec2, Vec3};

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
        let Some(center) = self.world_position_of(entity) else {
            return false;
        };
        if self.editor_2d_view_requested() && self.has_2d_editor_surface() {
            self.editor_camera_2d_position = Vec2::new(center.x, center.y);
            self.seed_editor_camera_2d();
            return true;
        }
        let mesh_bounds = self
            .app
            .world
            .get_component::<MeshFilter3D>(entity)
            .and_then(|filter| filter.mesh.get())
            .map(|mesh| (mesh.bounds.min, mesh.bounds.max));
        let radius = mesh_bounds
            .map(|(min, max)| {
                let min = Vec3::from_array(min);
                let max = Vec3::from_array(max);
                let extents = (max - min) * 0.5;
                let scale = self
                    .app
                    .world
                    .get_component::<GlobalTransform3D>(entity)
                    .map(|t| t.scale.abs())
                    .unwrap_or(Vec3::ONE);
                (extents * scale).length().max(0.5)
            })
            .unwrap_or(1.0);
        self.editor_camera.frame(center, radius);
        true
    }
}
