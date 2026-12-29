use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, Commands, Component, IncludeInactive};
use acacia_gpu::{BufferStore, FrameUploadBatch, GpuDevice};
use acacia_render3d::{MeshFilter, MeshVertexOverrideStore, SkinnedMeshGpuStore};
use std::collections::HashSet;

use crate::cloth_data::Cloth;

/// Simulated particle positions the renderer draws the cloth's mesh at. Only
/// the positions upload; the GPU rebuilds the mesh's normals and tangents.
#[derive(Clone, Debug, Default, Component)]
pub struct ClothMeshOutput {
    positions: Vec<[f32; 3]>,
    dirty: bool,
}

impl ClothMeshOutput {
    pub fn from_cloth(cloth: &Cloth) -> Self {
        let mut output = Self::default();
        output.sync_from_cloth(cloth);
        output
    }

    pub fn positions(&self) -> &[[f32; 3]] {
        &self.positions
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn sync_from_cloth(&mut self, cloth: &Cloth) -> bool {
        let positions = cloth
            .particles
            .iter()
            .map(|particle| particle.position.to_array())
            .collect::<Vec<_>>();
        self.sync_from_positions(&positions)
    }

    fn sync_from_positions(&mut self, positions: &[[f32; 3]]) -> bool {
        if self.positions == positions {
            return false;
        }
        self.positions.clear();
        self.positions.extend_from_slice(positions);
        self.dirty = true;
        true
    }

    fn mark_clean(&mut self) {
        self.dirty = false;
    }
}

type ClothMeshOutputSyncQuery<'a> = (Entity, Option<&'a Cloth>, Option<&'a mut ClothMeshOutput>);

type ClothMeshOutputUploadQuery<'a> = (
    Entity,
    &'a Cloth,
    Option<&'a MeshFilter>,
    Option<&'a mut ClothMeshOutput>,
);

type ClothRenderResources<'a> = (
    Option<Res<'a, GpuDevice>>,
    Option<ResMut<'a, BufferStore>>,
    Option<ResMut<'a, FrameUploadBatch>>,
    Option<ResMut<'a, SkinnedMeshGpuStore>>,
    Option<ResMut<'a, MeshVertexOverrideStore>>,
    Option<Res<'a, acacia_render3d::RuntimeMeshRegistry>>,
);

/// Synchronize simulated particle positions into a render-facing component.
pub fn cloth_mesh_output_sync_system(
    mut items: Query<'_, ClothMeshOutputSyncQuery<'_>, Active>,
    mut commands: Commands<'_>,
) {
    for (entity, cloth, output) in items.iter_mut() {
        match (cloth, output) {
            (Some(cloth), Some(mut output)) => {
                output.sync_from_cloth(cloth);
            }
            (Some(cloth), None) => {
                commands.insert(entity, ClothMeshOutput::from_cloth(cloth));
            }
            (None, Some(_)) => {
                commands.remove::<ClothMeshOutput>(entity);
            }
            (None, None) => {}
        }
    }
}

/// Stream changed cloth positions to the GPU, which rebuilds the mesh's
/// vertices from them into a persistent buffer published as its override.
pub fn cloth_mesh_output_upload_system(
    mut items: Query<'_, ClothMeshOutputUploadQuery<'_>, IncludeInactive>,
    render: ClothRenderResources<'_>,
) {
    let (Some(gpu), Some(mut buffers), Some(mut uploads), Some(mut store), Some(mut overrides), runtime_meshes) =
        render
    else {
        return;
    };
    let runtime_meshes = runtime_meshes.as_deref();
    let mut live_cloths = HashSet::new();

    items.each_mut(|(activity, (entity, cloth, mesh, output))| {
        // A disabled cloth, or one on an inactive entity, keeps its buffers
        // resident but uploads nothing and stops deforming the mesh. A
        // removed cloth is not visited and is released as stale below.
        live_cloths.insert(entity);
        if !activity.is_active() {
            overrides.remove(entity);
            return;
        }

        let transient;
        let (positions, changed) = match &output {
            Some(output) => (output.positions(), output.is_dirty()),
            None => {
                transient = ClothMeshOutput::from_cloth(cloth);
                (transient.positions(), true)
            }
        };
        let buffer =
            match mesh.and_then(|filter| acacia_render3d::engine::mesh_filter_resolve_mesh(filter, runtime_meshes)) {
                Some(mesh) => {
                    store.prepare_position_stream(entity, mesh, positions, changed, &gpu, &mut buffers, &mut uploads)
                }
                None => {
                    store.remove_position_stream(entity, &mut buffers);
                    None
                }
            };
        if let Some(mut output) = output {
            output.mark_clean();
        }

        match buffer {
            Some(buffer) => overrides.insert(entity, buffer),
            None => {
                overrides.remove(entity);
            }
        }
    });

    store.retain_position_streams(&mut buffers, |entity, _| {
        let live = live_cloths.contains(&entity);
        if !live {
            overrides.remove(entity);
        }
        live
    });
}

#[cfg(test)]
#[path = "tests/mesh_output/mod.rs"]
mod tests;
