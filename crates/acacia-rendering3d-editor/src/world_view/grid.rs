//! The ground grid the 3D view draws under the world.

use acacia_core::{Aabb3D, Color};
use acacia_ecs::GlobalTransform3D;
use acacia_editor::theme::viewport::{
    AXIS_X, AXIS_Z, CANVAS_BG, GRID_3D_FADE_OUTER_FRACTION, GRID_AXIS_ALPHA, GRID_MINOR_ALPHA, rgba_u8,
};
use acacia_editor::theme::{Rgba8, TEXT};
use acacia_loader::Handle;
use acacia_material::{MaterialStore, UnlitMaterial};
use acacia_mesh::{Mesh, MeshVertexAttributes, cube_mesh};
use acacia_render3d::components::{MaterialId, MeshFilter3D, MeshRenderer3D};
use glam::{Quat, Vec3};

pub const EDITOR_GRID_HALF_EXTENT: f32 = 50.0;
pub const EDITOR_GRID_LINE_COUNT: i32 = 50;
pub const EDITOR_GRID_LINE_THICKNESS: f32 = 0.006;
pub const EDITOR_GRID_AXIS_THICKNESS_MULTIPLIER: f32 = 3.0;
/// The grid is opaque: each line color is its token at the grid's opacity,
/// composited over the viewport canvas color.
pub const EDITOR_GRID_MINOR_COLOR: Color = over_canvas(TEXT, GRID_MINOR_ALPHA);
pub const EDITOR_GRID_X_AXIS_COLOR: Color = over_canvas(AXIS_X, GRID_AXIS_ALPHA);
pub const EDITOR_GRID_Z_AXIS_COLOR: Color = over_canvas(AXIS_Z, GRID_AXIS_ALPHA);
/// The canvas color the grid fades into at its edge.
pub const EDITOR_GRID_CANVAS_COLOR: Color = over_canvas(CANVAS_BG, 0.0);
/// Each bar is built in this many pieces along its length: the inner part
/// and the two ends that fade into the canvas.
pub const EDITOR_GRID_BAR_PIECES: i32 = 3;

/// `color` at `alpha` over the canvas color, in sRGB.
const fn over_canvas(color: Rgba8, alpha: f32) -> Color {
    let [red, green, blue, _] = rgba_u8(color);
    let [canvas_red, canvas_green, canvas_blue, _] = rgba_u8(CANVAS_BG);
    Color::new(
        mix_channel(canvas_red, red, alpha),
        mix_channel(canvas_green, green, alpha),
        mix_channel(canvas_blue, blue, alpha),
        1.0,
    )
}

const fn mix_channel(under: u8, over: u8, alpha: f32) -> f32 {
    (under as f32 * (1.0 - alpha) + over as f32 * alpha) / 255.0
}

/// `color` at a vertex `position` of a grid reaching `half` from its
/// center: as is up to `inner`, then fading linearly into the canvas color
/// at `half`.
fn faded(color: Color, position: [f32; 3], inner: f32, half: f32) -> Color {
    let reach = position[0].abs().max(position[2].abs());
    let fade = ((reach - inner) / (half - inner).max(f32::EPSILON)).clamp(0.0, 1.0);
    let canvas = EDITOR_GRID_CANVAS_COLOR;
    Color::new(
        color.r + (canvas.r - color.r) * fade,
        color.g + (canvas.g - color.g) * fade,
        color.b + (canvas.b - color.b) * fade,
        1.0,
    )
}

pub(super) fn spawn_editor_grid(app: &mut acacia_app::App) -> acacia_core::Entity {
    let grid_mesh = Handle::<Mesh>::new(acacia_core::AssetId::new());
    grid_mesh.set_loading();
    grid_mesh.set_loaded(build_grid_mesh(
        EDITOR_GRID_HALF_EXTENT,
        EDITOR_GRID_LINE_COUNT,
        EDITOR_GRID_LINE_THICKNESS,
    ));
    let grid_material = MaterialId(acacia_core::AssetId::new());
    if let Some(store) = app.world.get_resource_mut::<MaterialStore>() {
        store.insert(
            grid_material,
            UnlitMaterial {
                base_color: Color::WHITE,
                ..Default::default()
            },
        );
    }
    let grid_entity = app.world.spawn();
    app.world.add_component(
        grid_entity,
        MeshFilter3D {
            mesh: grid_mesh,
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        grid_entity,
        MeshRenderer3D {
            material: grid_material,
            ..Default::default()
        },
    );
    app.world.add_component(
        grid_entity,
        GlobalTransform3D {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    grid_entity
}

/// Build one mesh for a ground grid on the XZ plane: `2*lines+1` thin bars each
/// way across `[-half, half]`. The center X/Z axes are thicker and take the
/// theme's axis colors, while all minor lines remain subdued; every line
/// fades into the canvas color toward the grid's edge. Each bar is
/// `EDITOR_GRID_BAR_PIECES` transformed copies of the unit cube, so winding,
/// normals and UVs match the proven cube path (no cull surprises in the
/// unlit pipeline).
pub fn build_grid_mesh(half: f32, lines: i32, thickness: f32) -> Mesh {
    let unit = cube_mesh();
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut colors = Vec::new();
    let mut tangents = Vec::new();
    let mut indices = Vec::new();
    let inner = half * (1.0 - GRID_3D_FADE_OUTER_FRACTION);
    let mut add_bar = |center: [f32; 3], scale: [f32; 3], color: Color| {
        let base = positions.len() as u32;
        for p in &unit.positions {
            let position = [
                p[0] * scale[0] + center[0],
                p[1] * scale[1] + center[1],
                p[2] * scale[2] + center[2],
            ];
            positions.push(position);
            colors.push(faded(color, position, inner, half));
        }
        normals.extend_from_slice(&unit.normals);
        uvs.extend_from_slice(&unit.uvs);
        tangents.extend_from_slice(&unit.tangents);
        for index in &unit.indices {
            indices.push(base + index);
        }
    };
    let pieces = [(-half, -inner), (-inner, inner), (inner, half)];
    let lines = lines.max(1);
    let axis_thickness = thickness * EDITOR_GRID_AXIS_THICKNESS_MULTIPLIER;
    for i in -lines..=lines {
        let c = (i as f32 / lines as f32) * half;
        let on_axis = i == 0;
        let x_bar_thickness = if on_axis { axis_thickness } else { thickness };
        let z_bar_thickness = if on_axis { axis_thickness } else { thickness };
        let x_bar_color = if on_axis {
            EDITOR_GRID_X_AXIS_COLOR
        } else {
            EDITOR_GRID_MINOR_COLOR
        };
        let z_bar_color = if on_axis {
            EDITOR_GRID_Z_AXIS_COLOR
        } else {
            EDITOR_GRID_MINOR_COLOR
        };
        for (from, to) in pieces {
            let (middle, length) = ((from + to) * 0.5, to - from);
            add_bar(
                [middle, 0.0, c],
                [length, x_bar_thickness, x_bar_thickness],
                x_bar_color,
            );
            add_bar(
                [c, 0.0, middle],
                [z_bar_thickness, z_bar_thickness, length],
                z_bar_color,
            );
        }
    }
    let uv_sets = vec![uvs.clone()];
    Mesh {
        positions,
        normals,
        uvs,
        uv_sets,
        colors,
        tangents,
        indices,
        bounds: Aabb3D::new(
            Vec3::new(-half, -axis_thickness, -half),
            Vec3::new(half, axis_thickness, half),
        ),
        vertex_format: MeshVertexAttributes::PositionNormalUv,
        lods: Vec::new(),
    }
}

#[cfg(test)]
#[path = "../tests/world_view/grid.rs"]
mod tests;
