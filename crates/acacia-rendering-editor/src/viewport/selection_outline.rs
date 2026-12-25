use acacia_core::Entity;
use acacia_ecs::WorldTransform3D;
use acacia_editor_theme::viewport::{rgba_f32, with_alpha};
use acacia_render::{OutlineKind, OutlineShape, OutlineStyle, SelectionOutline};
use glam::{Mat4, Vec3};

use super::ViewportRenderer;
use super::picking2d;

/// Width of the ring around the selection, in logical pixels.
pub const SELECTION_RING_PX: f32 = 2.0;
/// Width of the ring around the node under the pointer, in logical pixels.
pub const HOVER_RING_PX: f32 = 1.0;
/// Opacity of the accent on selected nodes other than the active one.
pub const SELECTED_RING_ALPHA: f32 = 0.6;
/// Opacity of `--text-2` on the ring around the node under the pointer.
pub const HOVER_RING_ALPHA: f32 = 0.6;
/// The opacity the ring keeps where other geometry hides its node.
pub const HIDDEN_RING_OPACITY: f32 = 0.35;

impl ViewportRenderer {
    /// What the outline pass rings in the next editor frame: the mesh
    /// triangles or sprite quad of each selected node, the active node last,
    /// and of the node under the pointer. The hovered node is picked here,
    /// once a frame; it is left out when selected, while a gizmo drag runs
    /// and while the camera moves.
    pub fn selection_outline(&self) -> SelectionOutline {
        let selected: Vec<Entity> = self.selected_entities().collect();
        let mut shapes = Vec::with_capacity(selected.len() + 1);
        if let Some(hovered) = self.hovered_entity().filter(|entity| !selected.contains(entity)) {
            shapes.push(self.outline_shape(hovered, OutlineKind::Hovered));
        }
        let active = self.selected_entity();
        for &entity in &selected {
            let kind = if Some(entity) == active {
                OutlineKind::Active
            } else {
                OutlineKind::Selected
            };
            shapes.push(self.outline_shape(entity, kind));
        }
        shapes.retain(|shape| !shape.triangles.is_empty());
        SelectionOutline {
            style: self.outline_style(),
            shapes,
        }
    }

    /// Hand the outline pass what the next frame rings: nothing on the
    /// runtime surface or over a frame drawn in place of the authored world.
    pub(super) fn publish_selection_outline(&mut self, editor: bool) {
        let outline = if editor && self.frame_override.is_none() {
            self.selection_outline()
        } else {
            SelectionOutline {
                style: self.outline_style(),
                shapes: Vec::new(),
            }
        };
        self.app.world.insert_resource(outline);
    }

    /// The ring's colors from the palette and its widths in buffer pixels.
    fn outline_style(&self) -> OutlineStyle {
        let palette = self.palette();
        let scale = self.scale_factor as f32;
        OutlineStyle {
            active: rgba_f32(palette.accent),
            selected: rgba_f32(with_alpha(palette.accent, SELECTED_RING_ALPHA)),
            hovered: rgba_f32(with_alpha(palette.text_2, HOVER_RING_ALPHA)),
            hidden_opacity: HIDDEN_RING_OPACITY,
            selection_width: SELECTION_RING_PX * scale,
            hover_width: HOVER_RING_PX * scale,
        }
    }

    /// The node under the resting pointer, unless a gizmo drag runs.
    fn hovered_entity(&self) -> Option<Entity> {
        if self.gizmo_drag.is_some() {
            return None;
        }
        let (x, y) = self.hover_point?;
        if self.orientation_at(f64::from(x), f64::from(y)).is_some() {
            return None;
        }
        let node = self.pick_node_at(x, y)?;
        self.entity_of(&node)
    }

    fn outline_shape(&self, entity: Entity, kind: OutlineKind) -> OutlineShape {
        let mut triangles = self.mesh_outline_triangles(entity);
        triangles.extend(self.sprite_outline_triangles(entity));
        OutlineShape { kind, triangles }
    }

    /// The world triangles of `entity`'s loaded mesh.
    fn mesh_outline_triangles(&self, entity: Entity) -> Vec<[[f32; 3]; 3]> {
        let Some(view) = self.view_3d.as_ref() else {
            return Vec::new();
        };
        let Some(transform) = self.app.world.get_component::<WorldTransform3D>(entity) else {
            return Vec::new();
        };
        view.mesh_triangles(&self.app.world, entity)
            .into_iter()
            .map(|triangle| {
                triangle.map(|corner| {
                    (transform.position() + transform.rotation() * (corner * transform.scale())).to_array()
                })
            })
            .collect()
    }

    /// `entity`'s sprite quad on the z = 0 plane, as two triangles.
    fn sprite_outline_triangles(&self, entity: Entity) -> Vec<[[f32; 3]; 3]> {
        let Some(corners) = picking2d::sprite_corners(self, entity) else {
            return Vec::new();
        };
        let [a, b, c, d] = corners.map(|corner| corner.extend(0.0).to_array());
        vec![[a, b, c], [a, c, d]]
    }

    pub(super) fn project_to_screen(&self, world: Vec3, view_proj: Mat4) -> Option<(i32, i32)> {
        let camera = acacia_gizmos::GizmoCameraView::from_view_proj(
            self.editor_camera.eye(),
            (self.editor_camera.target() - self.editor_camera.eye())
                .try_normalize()
                .unwrap_or(Vec3::NEG_Z),
            Vec3::Y,
            view_proj,
            glam::Vec2::new(self.width.max(1) as f32, self.height.max(1) as f32),
            super::camera::EDITOR_CAMERA_FOV_Y,
        );
        camera
            .world_to_screen(world)
            .map(|point| (point.x.round() as i32, point.y.round() as i32))
    }
}
