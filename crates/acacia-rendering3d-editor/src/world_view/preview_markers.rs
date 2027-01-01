//! The read-only markers a package preview shows in an isolated asset
//! preview, drawn by the normal GPU mesh path.

use acacia_core::{AssetId, Color, Entity};
use acacia_ecs::World;
use acacia_editor::package::PreviewMarkers;
use acacia_loader::Handle;
use acacia_material::{MaterialStore, UnlitMaterial};
use acacia_mesh::{Mesh, cube_mesh};
use acacia_render3d::components::{MaterialId, MeshRenderer};
use glam::{Quat, Vec3};

/// The palette a [`PreviewMarker`](acacia_editor::package::PreviewMarker)'s
/// colour indexes, as linear light.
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
    acacia_loader::engine::handle_set_loading(&mesh);
    acacia_loader::engine::handle_set_loaded(&mesh, cube_mesh());
    let materials: [MaterialId; 6] = std::array::from_fn(|index| {
        MaterialId(AssetId::from_stable_name(&format!(
            "acacia://editor/skeleton-preview/color/{index}"
        )))
    });
    if let Some(mut store) = world.get_resource_mut::<MaterialStore>() {
        for (material, light) in materials.iter().zip(COLORS) {
            store.insert(
                *material,
                UnlitMaterial::default().with_base_color(Color::from_linear(light.into())),
            );
        }
    }
    let mut spawned = Vec::with_capacity(markers.markers.len());
    for marker in &markers.markers {
        let entity = world.spawn();
        world.add_component(entity, acacia_render3d::engine::mesh_filter_from_handle(mesh.clone()));
        world.add_component(
            entity,
            MeshRenderer::default()
                .with_material(materials[marker.color % materials.len()].into())
                .with_shadow_casting_mode(acacia_core::ShadowCastingMode::Off),
        );
        world.add_component(
            entity,
            acacia_ecs::engine::world_transform_3d(
                Vec3::from_array(marker.position),
                Quat::from_array(marker.rotation),
                Vec3::from_array(marker.scale),
            ),
        );
        spawned.push(entity);
    }
    spawned
}

#[cfg(test)]
#[path = "../tests/world_view/preview_markers.rs"]
mod tests;
