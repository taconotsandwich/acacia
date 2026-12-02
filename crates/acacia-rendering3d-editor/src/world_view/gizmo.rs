//! The transform gizmo's axis boxes and tips, drawn as unlit meshes.

use acacia_app::App;
use acacia_core::{AssetId, Color, Entity};
use acacia_ecs::{GlobalTransform3D, World};
use acacia_loader::Handle;
use acacia_material::{MaterialStore, UnlitMaterial};
use acacia_mesh::{Mesh, cube_mesh};
use acacia_render3d::components::{MaterialId, MeshFilter3D, MeshRenderer3D};
use glam::{Quat, Vec3};

const GIZMO_AXIS_COLORS: [[f32; 4]; 3] = [
    [0.90, 0.22, 0.20, 1.0],
    [0.30, 0.85, 0.28, 1.0],
    [0.28, 0.48, 0.95, 1.0],
];

/// Thin axis-box half-thickness as a fraction of the on-screen gizmo length.
const GIZMO_THICKNESS: f32 = 0.06;

pub(super) fn spawn_gizmo_entities(app: &mut App) -> ([Entity; 3], [Entity; 3]) {
    let mesh = Handle::<Mesh>::new(AssetId::new());
    mesh.set_loading();
    mesh.set_loaded(cube_mesh());

    let axes = std::array::from_fn(|i| spawn_gizmo_entity(app, mesh.clone(), GIZMO_AXIS_COLORS[i]));
    let tips = std::array::from_fn(|i| spawn_gizmo_entity(app, mesh.clone(), GIZMO_AXIS_COLORS[i]));
    (axes, tips)
}

fn spawn_gizmo_entity(app: &mut App, mesh: Handle<Mesh>, base_color: [f32; 4]) -> Entity {
    let entity = app.world.spawn();
    let material = MaterialId(AssetId::new());
    if let Some(store) = app.world.get_resource_mut::<MaterialStore>() {
        store.insert(
            material,
            UnlitMaterial {
                base_color: Color::new(base_color[0], base_color[1], base_color[2], base_color[3]),
                ..Default::default()
            },
        );
    }
    app.world.add_component(
        entity,
        MeshFilter3D {
            mesh,
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        entity,
        MeshRenderer3D {
            material,
            ..Default::default()
        },
    );
    app.world.add_component(
        entity,
        GlobalTransform3D {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    app.world.set_component_enabled::<MeshRenderer3D>(entity, false);
    entity
}

/// Position, size, and show the gizmo axis boxes at `placement`, or hide
/// them. The view places them each frame before the engine tick (mirrors how
/// the camera transform is pushed) so transform propagation never clobbers
/// them.
pub(super) fn place(world: &mut World, axes: [Entity; 3], tips: [Entity; 3], placement: Option<(Vec3, f32)>) {
    for (i, &entity) in axes.iter().enumerate() {
        match placement {
            Some((origin, scale)) => {
                let dir = [Vec3::X, Vec3::Y, Vec3::Z][i];
                let thick = scale * GIZMO_THICKNESS;
                // Unit cube stretched into a thin bar of length `scale` along
                // its axis, centred halfway out from the origin.
                let box_scale = Vec3::ONE * thick + dir * (scale - thick);
                if let Some(transform) = world.get_component_mut::<GlobalTransform3D>(entity) {
                    transform.position = origin + dir * (scale * 0.5);
                    transform.rotation = Quat::IDENTITY;
                    transform.scale = box_scale;
                }
                world.set_component_enabled::<MeshRenderer3D>(entity, true);
            }
            None => {
                world.set_component_enabled::<MeshRenderer3D>(entity, false);
            }
        }
    }
    for (i, &entity) in tips.iter().enumerate() {
        match placement {
            Some((origin, scale)) => {
                let dir = [Vec3::X, Vec3::Y, Vec3::Z][i];
                if let Some(transform) = world.get_component_mut::<GlobalTransform3D>(entity) {
                    transform.position = origin + dir * scale;
                    transform.rotation = Quat::IDENTITY;
                    transform.scale = Vec3::splat(scale * 0.16);
                }
                world.set_component_enabled::<MeshRenderer3D>(entity, true);
            }
            None => {
                world.set_component_enabled::<MeshRenderer3D>(entity, false);
            }
        }
    }
}
