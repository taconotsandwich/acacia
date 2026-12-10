//! The 3D authoring guides: the frustums of the world's cameras, its baked
//! lighting, and the shapes of its lights. Cameras and lights draw while the
//! painter shows their gizmo kind.

use acacia_core::Entity;
use acacia_ecs::{Active, GlobalTransform3D, World};
use acacia_editor::theme::viewport::{ViewportPalette, rgba_u8};
use acacia_editor_host::world_view::extensions::WorldViewGuidePainter;
use acacia_editor_protocol::viewport::GizmoKind;
use acacia_render3d::Camera3D;
use glam::{Mat4, Vec3};

mod lighting;
pub(super) mod lights;

/// What the guides draw from: the world, the editor camera they skip, the
/// selected entities in selection order (the active one last), the
/// view-projection and the palette they draw with.
pub(super) struct GuideView<'a> {
    pub world: &'a World,
    pub editor_camera: Entity,
    pub selection: &'a [Entity],
    pub view_proj: Mat4,
    pub palette: &'a ViewportPalette,
}

impl GuideView<'_> {
    /// Whether `entity` is selected, which draws its guide in the accent.
    fn selected(&self, entity: Entity) -> bool {
        self.selection.contains(&entity)
    }

    /// The active entity: the last selected.
    fn active(&self) -> Option<Entity> {
        self.selection.last().copied()
    }

    /// The color of `entity`'s guide: the guide color, the accent when
    /// selected.
    fn color(&self, entity: Entity) -> [u8; 4] {
        rgba_u8(self.palette.guide(self.selected(entity)))
    }
}

pub(super) fn draw(view: &GuideView<'_>, painter: &mut dyn WorldViewGuidePainter) {
    if painter.shows(GizmoKind::Camera) {
        draw_camera_frustums(view, painter);
    }
    lighting::draw_baked_lighting_guides(view, painter);
    if painter.shows(GizmoKind::Light) {
        lights::draw(view, painter);
    }
}

fn draw_camera_frustums(view: &GuideView<'_>, painter: &mut dyn WorldViewGuidePainter) {
    view.world.for_each_instance::<Camera3D>(Active, |entity, camera| {
        if entity == view.editor_camera {
            return;
        }
        let Some(transform) = view.world.get_component::<GlobalTransform3D>(entity) else {
            return;
        };
        draw_camera3d_frustum(painter, camera, &transform, view.view_proj, view.color(entity));
    });
}

fn draw_camera3d_frustum(
    painter: &mut dyn WorldViewGuidePainter,
    camera: &Camera3D,
    transform: &GlobalTransform3D,
    editor_view_proj: Mat4,
    color: [u8; 4],
) {
    let camera_view_proj = camera.projection_matrix() * camera.view_matrix(transform);
    let inv = camera_view_proj.inverse();
    let corners = [
        Vec3::new(-1.0, -1.0, 0.0),
        Vec3::new(1.0, -1.0, 0.0),
        Vec3::new(1.0, 1.0, 0.0),
        Vec3::new(-1.0, 1.0, 0.0),
        Vec3::new(-1.0, -1.0, 1.0),
        Vec3::new(1.0, -1.0, 1.0),
        Vec3::new(1.0, 1.0, 1.0),
        Vec3::new(-1.0, 1.0, 1.0),
    ]
    .map(|corner| inv.project_point3(corner));
    for (a, b) in acacia_render::WIRE_BOX_EDGES {
        painter.segment_3d(corners[a], corners[b], editor_view_proj, color);
    }
}
