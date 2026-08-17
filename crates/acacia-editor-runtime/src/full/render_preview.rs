#[cfg(feature = "editor-package-acacia-rendering3d")]
use acacia_core::{AssetId, Entity};
#[cfg(feature = "editor-package-acacia-rendering3d")]
use acacia_ecs::World;
#[cfg(feature = "editor-package-acacia-rendering3d")]
use acacia_loader::Handle;
#[cfg(feature = "editor-package-acacia-rendering3d")]
use acacia_material::{MaterialStore, UnlitMaterial};
#[cfg(feature = "editor-package-acacia-rendering3d")]
use acacia_mesh::{cube_mesh, Mesh};
#[cfg(feature = "editor-package-acacia-rendering3d")]
use acacia_render3d::components::{MaterialId, MeshFilter3D, MeshRenderer3D};

#[cfg(feature = "editor-package-acacia-rendering")]
pub(super) fn summarize_pixels(pixels: &[u8]) -> (bool, f32) {
    if pixels.len() < 4 {
        return (false, 0.0);
    }
    let first = &pixels[0..3];
    let mut non_blank = false;
    let mut luma_sum = 0.0f64;
    let mut count = 0u64;
    for px in pixels.chunks_exact(4) {
        if &px[0..3] != first {
            non_blank = true;
        }
        luma_sum += 0.2126 * px[0] as f64 + 0.7152 * px[1] as f64 + 0.0722 * px[2] as f64;
        count += 1;
    }
    let mean = if count > 0 {
        (luma_sum / count as f64) / 255.0
    } else {
        0.0
    };
    (non_blank, mean as f32)
}

/// Give every unresolved mesh renderer a placeholder cube and default material
/// so offscreen editor screenshots show world structure instead of an empty
/// frame. Renderers whose mesh and material already resolve are left untouched.
#[cfg(feature = "editor-package-acacia-rendering3d")]
pub(super) fn inject_placeholder_geometry(world: &mut World) {
    let placeholder = Handle::<Mesh>::new(AssetId::new());
    placeholder.set_loading();
    placeholder.set_loaded(cube_mesh());

    let renderers: Vec<(Entity, MaterialId)> = world
        .iter_all_instances::<MeshRenderer3D>()
        .iter()
        .map(|(entity, renderer)| (*entity, renderer.material))
        .collect();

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
        }

        let has_material = world
            .get_resource::<MaterialStore>()
            .is_some_and(|store| store.contains(material));
        if !has_material {
            if let Some(store) = world.get_resource_mut::<MaterialStore>() {
                store.insert(
                    material,
                    UnlitMaterial {
                        base_color: [0.85, 0.45, 0.25, 1.0],
                        ..Default::default()
                    },
                );
            }
        }
    }
}
