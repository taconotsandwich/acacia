//! The 3D renderer's imported meshes and materials, read out of the
//! project's import store into a world drawn outside the World View, and
//! the placeholders that stand in for what the store cannot serve.

use acacia_core::{Asset, AssetId, Entity};
use acacia_ecs::{IncludeInactive, World};
use acacia_editor_runtime::imported_assets::ImportedAssetHydrator;
use acacia_loader::{ArtifactReader, AssetServer, Handle};
use acacia_material::{AuthoredMaterialStore, MaterialStore, UnlitMaterial};
use acacia_mesh::{Mesh, cube_mesh};
use acacia_render::material::MaterialInstance;
use acacia_render3d::SkinnedMeshRenderer3D;
use acacia_render3d::components::{MaterialId, MeshFilter3D, MeshRenderer3D};

const RENDER3D: ImportedAssetHydrator = ImportedAssetHydrator {
    package: "acacia-rendering3d",
    order: 10,
    hydrate,
    stand_in: Some(inject_placeholder_geometry),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(RENDER3D);
}

/// Hydrate the world's imported mesh and material handles, through the crate
/// the World View hydrates with.
fn hydrate(world: &mut World, artifacts: &dyn ArtifactReader) -> usize {
    acacia_world_hydrate::hydrate_mesh_assets(world, artifacts)
        + acacia_world_hydrate::hydrate_material_assets(world, artifacts, artifacts)
}

/// Give every unresolved mesh renderer a placeholder cube and default material
/// so offscreen editor screenshots show world structure instead of an empty
/// frame. Renderers whose mesh and material already resolve are left untouched.
fn inject_placeholder_geometry(world: &mut World) {
    let placeholder = Handle::<Mesh>::new(AssetId::new());
    placeholder.set_loading();
    placeholder.set_loaded(cube_mesh());

    let mut renderers: Vec<(Entity, MaterialId)> = Vec::new();
    world.for_each_instance::<MeshRenderer3D>(IncludeInactive, |entity, renderer| {
        renderers.push((entity, renderer.material));
    });

    for (entity, material) in renderers {
        let needs_mesh = world
            .get_component::<MeshFilter3D>(entity)
            .map(|filter| filter.mesh.get().is_none())
            .unwrap_or(true);
        if needs_mesh {
            world.add_component(
                entity,
                MeshFilter3D {
                    mesh: placeholder.clone(),
                    lod_meshes: Vec::new(),
                },
            );
            // Draw-list collection routes any entity carrying
            // `SkinnedMeshRenderer3D` down the skinned path only, and that path
            // drops the entity unless the skin's influences match the mesh
            // vertex for vertex. The placeholder cube never will, so a skinned
            // renderer with an unresolved mesh would vanish instead of standing
            // in. Drop the marker and let it draw as ordinary geometry.
            world.remove_component::<SkinnedMeshRenderer3D>(entity);
        }

        let has_material = world
            .get_resource::<MaterialStore>()
            .is_some_and(|store| store.contains(material))
            || world
                .get_resource::<AuthoredMaterialStore>()
                .is_some_and(|store| store.contains(material))
            || world.get_resource::<AssetServer>().is_some_and(|server| {
                server.type_name_for_id(material.0).as_deref() == Some(MaterialInstance::TYPE_NAME)
            });
        if !has_material && let Some(store) = world.get_resource_mut::<MaterialStore>() {
            store.insert(
                material,
                UnlitMaterial {
                    base_color: acacia_core::Color::new(0.85, 0.45, 0.25, 1.0),
                    ..Default::default()
                },
            );
        }
    }
}

#[cfg(test)]
#[path = "tests/imported_assets.rs"]
mod tests;
