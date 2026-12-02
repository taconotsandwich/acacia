//! The read-only markers a package preview shows in an isolated asset
//! preview, drawn by the normal GPU mesh path.

use acacia_core::{AssetId, Entity};
use acacia_ecs::{GlobalTransform3D, World};
use acacia_editor::package::PreviewMarkers;
use acacia_loader::Handle;
use acacia_material::{MaterialStore, UnlitMaterial};
use acacia_mesh::{Mesh, cube_mesh};
use acacia_render3d::components::{MaterialId, MeshFilter3D, MeshRenderer3D};
use glam::{Quat, Vec3};

/// The palette a [`PreviewMarker`](acacia_editor::package::PreviewMarker)'s
/// colour indexes.
const COLORS: [[f32; 4]; 6] = [
    [0.18, 0.55, 0.95, 1.0],
    [0.95, 0.40, 0.16, 1.0],
    [1.0, 0.85, 0.18, 1.0],
    [0.95, 0.15, 0.12, 1.0],
    [0.25, 0.85, 0.20, 1.0],
    [0.15, 0.40, 1.0, 1.0],
];

/// Spawn one cube per marker, each coloured from [`COLORS`].
pub(super) fn spawn(world: &mut World, markers: &PreviewMarkers) -> Vec<Entity> {
    let mesh = Handle::<Mesh>::new(AssetId::new());
    mesh.set_loading();
    mesh.set_loaded(cube_mesh());
    let materials: [MaterialId; 6] = std::array::from_fn(|index| {
        MaterialId(AssetId::from_stable_name(&format!(
            "acacia://editor/skeleton-preview/color/{index}"
        )))
    });
    if let Some(store) = world.get_resource_mut::<MaterialStore>() {
        for (material, color) in materials.iter().zip(COLORS) {
            store.insert(
                *material,
                UnlitMaterial {
                    base_color: acacia_core::Color::new(color[0], color[1], color[2], color[3]),
                    ..Default::default()
                },
            );
        }
    }
    let mut spawned = Vec::with_capacity(markers.markers.len());
    for marker in &markers.markers {
        let entity = world.spawn();
        world.add_component(
            entity,
            MeshFilter3D {
                mesh: mesh.clone(),
                lod_meshes: Vec::new(),
            },
        );
        world.add_component(
            entity,
            MeshRenderer3D {
                material: materials[marker.color % materials.len()],
                casts_shadows: false,
                ..Default::default()
            },
        );
        world.add_component(
            entity,
            GlobalTransform3D {
                position: Vec3::from_array(marker.position),
                rotation: Quat::from_array(marker.rotation),
                scale: Vec3::from_array(marker.scale),
            },
        );
        spawned.push(entity);
    }
    spawned
}
