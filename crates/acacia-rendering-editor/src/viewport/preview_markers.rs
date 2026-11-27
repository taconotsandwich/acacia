macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_core::AssetId;
use acacia_ecs::GlobalTransform3D;
use acacia_editor::package::PreviewMarkers;
use acacia_loader::Handle;
use acacia_material::{MaterialStore, UnlitMaterial};
use acacia_mesh::{Mesh, cube_mesh};
use acacia_render3d::components::{MaterialId, MeshFilter3D, MeshRenderer3D};
use glam::{Quat, Vec3};

use super::ViewportRenderer;
use acacia_editor_host::viewport_contract::ViewportViewMode;

/// The palette a [`PreviewMarker`](acacia_editor::package::PreviewMarker)'s
/// colour indexes.
#[doc(hidden)]
$test_visibility const COLORS: [[f32; 4]; 6] = [
    [0.18, 0.55, 0.95, 1.0],
    [0.95, 0.40, 0.16, 1.0],
    [1.0, 0.85, 0.18, 1.0],
    [0.95, 0.15, 0.12, 1.0],
    [0.25, 0.85, 0.20, 1.0],
    [0.15, 0.40, 1.0, 1.0],
];

impl ViewportRenderer {
    /// Add a package preview's read-only markers to an isolated asset
    /// preview, framing their bounds when `frame` is set. The caller clears
    /// the previous preview through `reload_world`; all markers join that
    /// same lifetime and are rendered by the normal GPU mesh path.
    #[doc(hidden)]
    $test_visibility fn show_preview_markers(&mut self, markers: &PreviewMarkers, frame: bool) {
        let mesh = Handle::<Mesh>::new(AssetId::new());
        mesh.set_loading();
        mesh.set_loaded(cube_mesh());
        let materials: [MaterialId; 6] = std::array::from_fn(|index| {
            MaterialId(AssetId::from_stable_name(&format!(
                "acacia://editor/skeleton-preview/color/{index}"
            )))
        });
        if let Some(store) = self.app.world.get_resource_mut::<MaterialStore>() {
            for (material, color) in materials.iter().zip(COLORS) {
                store.insert(
                    *material,
                    UnlitMaterial {
                        base_color: color,
                        ..Default::default()
                    },
                );
            }
        }
        for marker in &markers.markers {
            let entity = self.app.world.spawn();
            self.app.world.add_component(
                entity,
                MeshFilter3D {
                    mesh: mesh.clone(),
                    lod_meshes: Vec::new(),
                },
            );
            self.app.world.add_component(
                entity,
                MeshRenderer3D {
                    material: materials[marker.color % materials.len()],
                    casts_shadows: false,
                    ..Default::default()
                },
            );
            self.app.world.add_component(
                entity,
                GlobalTransform3D {
                    position: Vec3::from_array(marker.position),
                    rotation: Quat::from_array(marker.rotation),
                    scale: Vec3::from_array(marker.scale),
                },
            );
            self.world_entities.push(entity);
        }
        self.set_selection(None);
        self.set_view_mode(ViewportViewMode::D3);
        if frame {
            let min = Vec3::from_array(markers.bounds_min);
            let max = Vec3::from_array(markers.bounds_max);
            self.editor_camera
                .frame((min + max) * 0.5, ((max - min).length() * 0.6).max(0.1));
        }
    }
}

    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));
