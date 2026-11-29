//! The 3D authoring guides: the frustums of the world's cameras, its baked
//! lighting, and a marker at every light.

use acacia_core::Entity;
use acacia_ecs::{Active, GlobalTransform3D, World};
use acacia_editor_host::world_view::extensions::WorldViewGuidePainter;
use acacia_editor_host::world_view::geometry;
use acacia_light3d::{DirectionalLight3D, DiscLight, PointLight3D, RectLight, SpotLight3D};
use acacia_render3d::Camera3D;
use glam::{Mat4, Vec3};

mod lighting;

const EDITOR_GUIDE_CAMERA: [u8; 4] = [86, 166, 255, 190];
const EDITOR_GUIDE_CAMERA_SELECTED: [u8; 4] = [122, 210, 255, 255];
const EDITOR_GUIDE_LIGHT_POINT: [u8; 4] = [255, 214, 89, 190];
const EDITOR_GUIDE_LIGHT_POINT_SELECTED: [u8; 4] = [255, 235, 140, 255];
const EDITOR_GUIDE_LIGHT_SPOT: [u8; 4] = [255, 160, 64, 190];
const EDITOR_GUIDE_LIGHT_SPOT_SELECTED: [u8; 4] = [255, 190, 110, 255];
const EDITOR_GUIDE_LIGHT_DIRECTIONAL: [u8; 4] = [235, 235, 255, 190];
const EDITOR_GUIDE_LIGHT_DIRECTIONAL_SELECTED: [u8; 4] = [255, 255, 255, 255];
const EDITOR_GUIDE_LIGHT_AREA: [u8; 4] = [255, 196, 120, 190];
const EDITOR_GUIDE_LIGHT_AREA_SELECTED: [u8; 4] = [255, 222, 170, 255];

/// World-space radius of the light icon octahedron and the length of the
/// directional/spot direction indicator. Fixed rather than distance-scaled
/// (unlike the selection gizmo): a light guide is a sparse authoring marker,
/// not an interactive drag handle.
const LIGHT_ICON_RADIUS: f32 = 0.35;
const LIGHT_DIRECTION_LENGTH: f32 = 0.8;

/// What the guides draw from: the world, the editor camera they skip, the
/// selected entity and the view-projection they draw with.
pub(super) struct GuideView<'a> {
    pub world: &'a World,
    pub editor_camera: Entity,
    pub selected: Option<Entity>,
    pub view_proj: Mat4,
}

pub(super) fn draw(view: &GuideView<'_>, painter: &mut dyn WorldViewGuidePainter) {
    draw_camera_frustums(view, painter);
    draw_light_guides(view, painter);
}

fn draw_camera_frustums(view: &GuideView<'_>, painter: &mut dyn WorldViewGuidePainter) {
    view.world
        .for_each_instance::<Camera3D>(Active, |entity, camera| {
            if entity == view.editor_camera {
                return;
            }
            let Some(transform) = view.world.get_component::<GlobalTransform3D>(entity) else {
                return;
            };
            let color = if Some(entity) == view.selected {
                EDITOR_GUIDE_CAMERA_SELECTED
            } else {
                EDITOR_GUIDE_CAMERA
            };
            draw_camera3d_frustum(painter, camera, &transform, view.view_proj, color);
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
    const EDGES: [(usize, usize); 12] = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    for (a, b) in EDGES {
        painter.segment_3d(corners[a], corners[b], editor_view_proj, color);
    }
}

/// Draw a small marker at every light's position (and a direction
/// indicator for directional/spot lights) so an unlit scene still shows
/// where lights are (dogfood E15: adding a light gave zero visual
/// confirmation). 3D-only -- no 2D light component exists in the engine
/// today, so the view skips it while the editor camera is in 2D mode.
fn draw_light_guides(view: &GuideView<'_>, painter: &mut dyn WorldViewGuidePainter) {
    let world = view.world;
    let view_proj = view.view_proj;
    let selected = view.selected;
    lighting::draw_baked_lighting_guides(view, painter);

    world.for_each_instance::<PointLight3D>(Active, |entity, _light| {
        let Some(transform) = world.get_component::<GlobalTransform3D>(entity) else {
            return;
        };
        let color = if Some(entity) == selected {
            EDITOR_GUIDE_LIGHT_POINT_SELECTED
        } else {
            EDITOR_GUIDE_LIGHT_POINT
        };
        draw_light_icon(painter, transform.position, view_proj, color);
    });

    world.for_each_instance::<SpotLight3D>(Active, |entity, _light| {
        let Some(transform) = world.get_component::<GlobalTransform3D>(entity) else {
            return;
        };
        let color = if Some(entity) == selected {
            EDITOR_GUIDE_LIGHT_SPOT_SELECTED
        } else {
            EDITOR_GUIDE_LIGHT_SPOT
        };
        draw_light_icon(painter, transform.position, view_proj, color);
        draw_light_direction(painter, &transform, view_proj, color);
    });

    world.for_each_instance::<DirectionalLight3D>(Active, |entity, _light| {
        let Some(transform) = world.get_component::<GlobalTransform3D>(entity) else {
            return;
        };
        let color = if Some(entity) == selected {
            EDITOR_GUIDE_LIGHT_DIRECTIONAL_SELECTED
        } else {
            EDITOR_GUIDE_LIGHT_DIRECTIONAL
        };
        draw_light_icon(painter, transform.position, view_proj, color);
        draw_light_direction(painter, &transform, view_proj, color);
    });

    // An area light emits from its outline's front face, its +Z; the light
    // takes its size from the component, not the node's scale.
    let area_color = |entity| {
        if Some(entity) == selected {
            EDITOR_GUIDE_LIGHT_AREA_SELECTED
        } else {
            EDITOR_GUIDE_LIGHT_AREA
        }
    };
    world.for_each_instance::<RectLight>(Active, |entity, light| {
        let Some(transform) = world.get_component::<GlobalTransform3D>(entity) else {
            return;
        };
        let color = area_color(entity);
        geometry::wire_rect(
            transform.position,
            transform.rotation,
            light.size,
            &mut |from, to| painter.segment_3d(from, to, view_proj, color),
        );
        draw_light_direction(painter, &transform, view_proj, color);
    });
    world.for_each_instance::<DiscLight>(Active, |entity, light| {
        let Some(transform) = world.get_component::<GlobalTransform3D>(entity) else {
            return;
        };
        let color = area_color(entity);
        geometry::wire_disc(
            transform.position,
            transform.rotation * Vec3::Z,
            light.radius,
            &mut |from, to| painter.segment_3d(from, to, view_proj, color),
        );
        draw_light_direction(painter, &transform, view_proj, color);
    });
}

/// Small wireframe octahedron ("light bulb" marker) centered on `position`,
/// following the same connect-the-edges template as the camera frustum.
fn draw_light_icon(
    painter: &mut dyn WorldViewGuidePainter,
    position: Vec3,
    view_proj: Mat4,
    color: [u8; 4],
) {
    let r = LIGHT_ICON_RADIUS;
    let local = [
        Vec3::new(0.0, r, 0.0),  // 0: +Y pole
        Vec3::new(0.0, -r, 0.0), // 1: -Y pole
        Vec3::new(r, 0.0, 0.0),  // 2: +X equator
        Vec3::new(-r, 0.0, 0.0), // 3: -X equator
        Vec3::new(0.0, 0.0, r),  // 4: +Z equator
        Vec3::new(0.0, 0.0, -r), // 5: -Z equator
    ];
    // Each pole connects to every equator point; no equator-to-equator
    // edges, matching a standard octahedron wireframe.
    const EDGES: [(usize, usize); 8] = [
        (0, 2),
        (0, 3),
        (0, 4),
        (0, 5),
        (1, 2),
        (1, 3),
        (1, 4),
        (1, 5),
    ];
    for (a, b) in EDGES {
        painter.segment_3d(position + local[a], position + local[b], view_proj, color);
    }
}

/// Short indicator from a directional/spot light's position toward where it
/// points. Local +Z is forward (matches `Camera3D::view_matrix` and the C#
/// `Transform3D.Forward` convention).
fn draw_light_direction(
    painter: &mut dyn WorldViewGuidePainter,
    transform: &GlobalTransform3D,
    view_proj: Mat4,
    color: [u8; 4],
) {
    let forward = transform.rotation * Vec3::Z;
    let tip = transform.position + forward * LIGHT_DIRECTION_LENGTH;
    painter.segment_3d(transform.position, tip, view_proj, color);
}

#[cfg(test)]
#[path = "../tests/world_view/guides.rs"]
mod tests;
