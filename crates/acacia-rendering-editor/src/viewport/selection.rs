use acacia_core::{Entity, NodePose3D};
use acacia_ecs::{Parent, Transform2D, WorldTransform2D, WorldTransform3D};
use glam::{EulerRot, Quat, Vec2, Vec3};

use super::ViewportRenderer;
use super::camera::framed_view_height;
use super::picking2d;

impl ViewportRenderer {
    /// Mirror the host's selection, in selection order: every node is
    /// outlined, and the gizmo follows the last, the active node. An empty
    /// selection hides the gizmo. Cheap; pushed from `apply_refresh` when the
    /// selection changes.
    pub fn set_selection(&mut self, nodes: &[String]) {
        nodes.clone_into(&mut self.selection);
    }

    /// The selected node ids in selection order, the active node last.
    pub fn selection(&self) -> &[String] {
        &self.selection
    }

    /// The active node, which the gizmo is bound to, if any.
    pub fn selected_node_id(&self) -> Option<&str> {
        self.selection.last().map(String::as_str)
    }

    /// The loaded entities of the selected nodes, in selection order; nodes
    /// the view did not load are skipped.
    pub(super) fn selected_entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.selection.iter().filter_map(|node| self.entity_of(node))
    }

    /// World-space position the gizmo sits at: the selected node's world
    /// transform from the preview world, or `None` when nothing resolvable is
    /// selected — including a general node, which carries no transform of any
    /// kind, so the gizmo draws nothing and hit-tests/drags no-op.
    pub(super) fn selected_world_position(&self) -> Option<Vec3> {
        self.selected_world_pose().map(|pose| pose.position)
    }

    /// World-space pose (position, rotation, scale) of the selected node, or `None`
    /// when nothing resolvable with a transform is selected.
    pub(super) fn selected_world_pose(&self) -> Option<NodePose3D> {
        let entity = self.selected_entity()?;
        self.world_pose_of(entity)
    }

    /// World-space pose of the selected node's parent, or identity for a root.
    pub(super) fn selected_parent_world_pose(&self) -> NodePose3D {
        let Some(entity) = self.selected_entity() else {
            return NodePose3D::IDENTITY;
        };
        let Some(parent) = self.app.world.get_component::<Parent>(entity).map(|p| p.0) else {
            return NodePose3D::IDENTITY;
        };
        self.world_pose_of(parent).unwrap_or(NodePose3D::IDENTITY)
    }

    /// World-space `(size, center_offset)` in the selected node's local XY
    /// frame for [`acacia_core::GizmoTool::Rect`], or `None` when the node has
    /// no sprite or mesh bounds (triggering the fallback screen-scaled rect).
    pub(super) fn selected_rect_bounds(&self) -> Option<(Vec2, Vec2)> {
        let entity = self.selected_entity()?;
        let pose = self.world_pose_of(entity)?;
        if self.editor_2d_view_rect().is_some()
            && let Some(corners) = picking2d::sprite_corners(self, entity)
        {
            let origin = pose.position.truncate();
            let rot = pose.rotation.to_euler(EulerRot::ZYX).0;
            let (s, c) = rot.sin_cos();
            let u = Vec2::new(c, s);
            let v = Vec2::new(-s, c);
            let mut min_u = f32::INFINITY;
            let mut max_u = f32::NEG_INFINITY;
            let mut min_v = f32::INFINITY;
            let mut max_v = f32::NEG_INFINITY;
            for corner in corners {
                let rel = corner - origin;
                let cu = rel.dot(u);
                let cv = rel.dot(v);
                min_u = min_u.min(cu);
                max_u = max_u.max(cu);
                min_v = min_v.min(cv);
                max_v = max_v.max(cv);
            }
            let size = Vec2::new(max_u - min_u, max_v - min_v);
            if size.x.is_finite() && size.y.is_finite() && size.x > 1e-4 && size.y > 1e-4 {
                return Some((size, Vec2::new((min_u + max_u) * 0.5, (min_v + max_v) * 0.5)));
            }
        }
        if let Some((min, max)) = self
            .view_3d
            .as_ref()
            .and_then(|v| v.mesh_bounds(&self.app.world, entity))
        {
            let size = Vec2::new(
                (max.x - min.x).abs() * pose.scale.x.abs(),
                (max.y - min.y).abs() * pose.scale.y.abs(),
            );
            if size.x.is_finite() && size.y.is_finite() && size.x > 1e-4 && size.y > 1e-4 {
                let center = Vec2::new((min.x + max.x) * 0.5, (min.y + max.y) * 0.5);
                let offset = Vec2::new(center.x * pose.scale.x, center.y * pose.scale.y);
                return Some((size, offset));
            }
        }
        None
    }

    pub(super) fn selected_entity(&self) -> Option<Entity> {
        self.entity_of(self.selected_node_id()?)
    }

    /// World-space position of `entity` from the preview world's transforms, or
    /// `None` when it carries none (a general-node entity has no transform).
    fn world_position_of(&self, entity: Entity) -> Option<Vec3> {
        self.world_pose_of(entity).map(|pose| pose.position)
    }

    /// World-space pose of `entity` from the preview world's transforms, or
    /// `None` when it carries none.
    pub(super) fn world_pose_of(&self, entity: Entity) -> Option<NodePose3D> {
        self.app
            .world
            .get_component::<WorldTransform3D>(entity)
            .map(|t| NodePose3D::new(t.position(), t.rotation(), t.scale()))
            .or_else(|| {
                self.app.world.get_component::<WorldTransform2D>(entity).map(|t| {
                    NodePose3D::new(
                        Vec3::new(t.position().x, t.position().y, 0.0),
                        Quat::from_rotation_z(t.rotation()),
                        Vec3::new(t.scale().x, t.scale().y, 1.0),
                    )
                })
            })
            .or_else(|| {
                self.app.world.get_component::<Transform2D>(entity).map(|t| {
                    NodePose3D::new(
                        Vec3::new(t.local_position().x, t.local_position().y, 0.0),
                        Quat::from_rotation_z(t.local_rotation()),
                        Vec3::new(t.local_scale().x, t.local_scale().y, 1.0),
                    )
                })
            })
    }

    /// Frame the selected node in the editor camera. Returns false when no
    /// selected node resolves to a loaded viewport entity (or it has no
    /// transform, e.g. a general node — the caller then falls back to framing a
    /// resolved ancestor via [`frame_node`](Self::frame_node)).
    pub fn frame_selected(&mut self) -> bool {
        let Some(node_id) = self.selected_node_id().map(str::to_owned) else {
            return false;
        };
        self.frame_node(&node_id)
    }

    /// Frame a specific node id in the editor camera, independent of the gizmo
    /// selection. Returns false when the id resolves to no loaded entity or the
    /// entity carries no transform (a general node), which is the signal the
    /// caller uses to walk up to a frameable ancestor or no-op with a status.
    pub fn frame_node(&mut self, node_id: &str) -> bool {
        let Some(entity) = self.entity_of(node_id) else {
            return false;
        };
        let Some(position) = self.world_position_of(entity) else {
            return false;
        };
        let bounds = self.framing_bounds(entity);
        let center = bounds.map_or(position, |(center, _)| center);
        self.frame_at(center, bounds.map(|(_, radius)| radius));
        true
    }

    /// Frame node `node_id` by a box in its own space, with `center` and
    /// half-size `extents`, as a component editor gives it; a 2D node reads
    /// their x and y. Returns false when the id resolves to no loaded entity
    /// or the entity carries no transform.
    pub fn frame_node_bounds(&mut self, node_id: &str, center: Vec3, extents: Vec3) -> bool {
        let Some((center, radius)) = self
            .entity_of(node_id)
            .and_then(|entity| self.world_box(entity, center, extents))
        else {
            return false;
        };
        self.frame_at(center, Some(radius));
        true
    }

    pub(super) fn entity_of(&self, node_id: &str) -> Option<Entity> {
        self.entity_to_node
            .iter()
            .find_map(|(entity, id)| (id == node_id).then_some(*entity))
    }

    /// Frame a sphere at `center`, of `radius` when known, in the view the
    /// editor shows.
    fn frame_at(&mut self, center: Vec3, radius: Option<f32>) {
        if self.editor_2d_view_requested() {
            self.frame_in_2d_view(center, radius);
            return;
        }
        self.editor_camera.frame(center, radius.unwrap_or(1.0));
    }

    /// The world centre and radius of the box at `center` with half-size
    /// `extents` in `entity`'s space.
    fn world_box(&self, entity: Entity, center: Vec3, extents: Vec3) -> Option<(Vec3, f32)> {
        let world = &self.app.world;
        if let Some(transform) = world.get_component::<WorldTransform3D>(entity) {
            return Some((
                transform.position() + transform.rotation() * (center * transform.scale()),
                (extents * transform.scale().abs()).length(),
            ));
        }
        let (position, rotation, scale) = world
            .get_component::<WorldTransform2D>(entity)
            .map(|t| (t.position(), t.rotation(), t.scale()))
            .or_else(|| {
                world
                    .get_component::<Transform2D>(entity)
                    .map(|t| (t.local_position(), t.local_rotation(), t.local_scale()))
            })?;
        let offset = Vec2::from_angle(rotation).rotate(center.truncate() * scale);
        Some((
            (position + offset).extend(0.0),
            (extents.truncate() * scale.abs()).length(),
        ))
    }

    /// The world centre and radius of `entity`'s mesh bounds or sprite quad.
    pub(super) fn framing_bounds(&self, entity: Entity) -> Option<(Vec3, f32)> {
        self.mesh_framing_bounds(entity)
            .or_else(|| self.sprite_framing_bounds(entity))
    }

    fn mesh_framing_bounds(&self, entity: Entity) -> Option<(Vec3, f32)> {
        let (min, max) = self.view_3d.as_ref()?.mesh_bounds(&self.app.world, entity)?;
        let transform = self
            .app
            .world
            .get_component::<WorldTransform3D>(entity)
            .map(|transform| *transform)?;
        let center = transform.position() + transform.rotation() * ((min + max) * 0.5 * transform.scale());
        let radius = ((max - min) * 0.5 * transform.scale().abs()).length().max(0.5);
        Some((center, radius))
    }

    fn sprite_framing_bounds(&self, entity: Entity) -> Option<(Vec3, f32)> {
        let corners = picking2d::sprite_corners(self, entity)?;
        let center = (corners[0] + corners[2]) * 0.5;
        Some((center.extend(0.0), corners[0].distance(corners[2]) * 0.5))
    }

    /// Centre the 2D view on `center` and, for known bounds, zoom it to show
    /// them as the 3D view frames them.
    fn frame_in_2d_view(&mut self, center: Vec3, radius: Option<f32>) {
        self.frame_editor_camera_2d(center.truncate(), radius.map(framed_view_height));
    }
}
