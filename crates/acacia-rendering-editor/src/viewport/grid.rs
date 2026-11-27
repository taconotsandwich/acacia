macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_ecs::GlobalTransform3D;
use acacia_loader::Handle;
use acacia_material::{MaterialStore, UnlitMaterial};
use acacia_mesh::{BoundingBox, Mesh, VertexFormat, cube_mesh};
use acacia_render3d::components::{MaterialId, MeshFilter3D, MeshRenderer3D};
use glam::{Quat, Vec3};

#[doc(hidden)]
$test_visibility const EDITOR_GRID_HALF_EXTENT: f32 = 50.0;
#[doc(hidden)]
$test_visibility const EDITOR_GRID_LINE_COUNT: i32 = 50;
#[doc(hidden)]
$test_visibility const EDITOR_GRID_LINE_THICKNESS: f32 = 0.006;
#[doc(hidden)]
$test_visibility const EDITOR_GRID_AXIS_THICKNESS_MULTIPLIER: f32 = 3.0;
#[doc(hidden)]
$test_visibility const EDITOR_GRID_MINOR_COLOR: [f32; 4] = [0.28, 0.29, 0.31, 1.0];
#[doc(hidden)]
$test_visibility const EDITOR_GRID_X_AXIS_COLOR: [f32; 4] = [0.78, 0.22, 0.20, 1.0];
#[doc(hidden)]
$test_visibility const EDITOR_GRID_Z_AXIS_COLOR: [f32; 4] = [0.20, 0.38, 0.86, 1.0];

#[doc(hidden)]

$test_visibility fn spawn_editor_grid(app: &mut acacia_app::App) -> acacia_core::Entity {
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
                base_color: [1.0, 1.0, 1.0, 1.0],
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
/// way across `[-half, half]`. The center X/Z axes are thicker and carry Unity
/// scene-view colors, while all minor lines remain subdued. Each bar is a
/// transformed copy of the unit cube, so winding, normals and UVs match the
/// proven cube path (no cull surprises in the unlit pipeline).
#[doc(hidden)]
$test_visibility fn build_grid_mesh(half: f32, lines: i32, thickness: f32) -> Mesh {
    let unit = cube_mesh();
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut colors = Vec::new();
    let mut tangents = Vec::new();
    let mut indices = Vec::new();
    let mut add_bar = |center: [f32; 3], scale: [f32; 3], color: [f32; 4]| {
        let base = positions.len() as u32;
        for p in &unit.positions {
            positions.push([
                p[0] * scale[0] + center[0],
                p[1] * scale[1] + center[1],
                p[2] * scale[2] + center[2],
            ]);
            colors.push(color);
        }
        normals.extend_from_slice(&unit.normals);
        uvs.extend_from_slice(&unit.uvs);
        tangents.extend_from_slice(&unit.tangents);
        for index in &unit.indices {
            indices.push(base + index);
        }
    };
    let span = half * 2.0;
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
        add_bar(
            [0.0, 0.0, c],
            [span, x_bar_thickness, x_bar_thickness],
            x_bar_color,
        );
        add_bar(
            [c, 0.0, 0.0],
            [z_bar_thickness, z_bar_thickness, span],
            z_bar_color,
        );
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
        bounds: BoundingBox {
            min: [-half, -axis_thickness, -half],
            max: [half, axis_thickness, half],
        },
        vertex_format: VertexFormat::PositionNormalUv,
        lods: Vec::new(),
    }
}
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));
