use std::sync::Arc;

use acacia_core::Entity;
use acacia_gpu::api::BindGroup;
use acacia_gpu::{BufferStore, FrameUploadBatch, GpuBufferId, GpuDevice};
use acacia_mesh::{Mesh, SurfaceVertex};
use acacia_rhi::BufferUsages;

use super::SkinnedMeshGpuStore;
use super::gpu::{DispatchOwner, SkinnedMeshDispatch, collect_unkept_entities};
use super::inputs::{VERTEX_WORDS, deform_input_usages, deform_output_usages};
use super::pipeline::SurfaceBindings;
use super::topology::{FLAG_POSITION_STREAM, FLAG_REGENERATE_NORMALS, SurfaceFrameParams};

/// A mesh whose positions come from the CPU each frame, such as simulated
/// cloth. Only positions upload; the surface-frame kernel writes them with
/// rebuilt normals and tangents into a persistent vertex buffer.
pub(super) struct PositionStreamEntry {
    mesh: Arc<Mesh>,
    output: GpuBufferId,
    positions: GpuBufferId,
    params: GpuBufferId,
    bind_group: BindGroup,
    deformer_generation: u64,
    vertex_count: u32,
    queued_batch: Option<u64>,
}

impl SkinnedMeshGpuStore {
    /// The persistent vertex buffer of `entity`'s mesh drawn at `positions`.
    /// Positions upload when `positions_changed` or the buffer is new. None,
    /// and no buffer, when the positions do not match the mesh or no deformer
    /// is installed.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_position_stream(
        &mut self,
        entity: Entity,
        mesh: Arc<Mesh>,
        positions: &[[f32; 3]],
        positions_changed: bool,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        uploads: &mut FrameUploadBatch,
    ) -> Option<GpuBufferId> {
        self.accept_position_stream_inputs(entity, &mesh, positions, buffers)?;
        let vertex_count = mesh.vertex_count();
        let Some(deformer) = self.deformer.clone() else {
            self.remove_position_stream(entity, buffers);
            return None;
        };
        let needs_recreate = self.position_streams.get(&entity).is_none_or(|entry| {
            needs_position_stream_recreate(
                entry.deformer_generation,
                self.deformer_generation,
                Arc::ptr_eq(&entry.mesh, &mesh),
            )
        });
        let mut entry = if needs_recreate {
            self.remove_position_stream(entity, buffers);
            let (topology, triangle_offset) = self.acquire_topology(&mesh, gpu, buffers)?;
            let output = buffers.create_init(
                gpu,
                "position_stream_vertices",
                &SurfaceVertex::encode(&attribute_vertices(&mesh, positions)),
                deform_output_usages(),
            );
            let positions = buffers.create_init(
                gpu,
                "position_stream_positions",
                bytemuck::cast_slice(positions),
                deform_input_usages(),
            );
            let params_value = position_stream_params(vertex_count, triangle_offset);
            let params = buffers.create_init(
                gpu,
                "position_stream_params",
                bytemuck::bytes_of(&params_value),
                BufferUsages::UNIFORM,
            );
            let bind_group = deformer.create_surface_bind_group(
                gpu,
                buffers,
                &SurfaceBindings {
                    topology,
                    positions,
                    output,
                    params,
                },
            );
            let Ok(bind_group) = bind_group else {
                for handle in [output, positions, params] {
                    let _ = buffers.destroy(handle);
                }
                self.topologies.release(&mesh, buffers);
                return None;
            };
            PositionStreamEntry {
                mesh,
                output,
                positions,
                params,
                bind_group,
                deformer_generation: self.deformer_generation,
                vertex_count: vertex_count as u32,
                queued_batch: None,
            }
        } else {
            let entry = &self.position_streams[&entity];
            let Some(bytes) = position_stream_changed_bytes(positions, positions_changed) else {
                return Some(entry.output);
            };
            if uploads.write(buffers, entry.positions, 0, bytes).is_err() {
                self.remove_position_stream(entity, buffers);
                return None;
            }
            self.position_streams
                .remove(&entity)
                .expect("checked position stream entry disappeared")
        };
        let output = entry.output;
        let dispatch = SkinnedMeshDispatch {
            bind_group: entry.bind_group.clone(),
            vertex_count: entry.vertex_count,
        };
        self.queue_dispatch(
            DispatchOwner::PositionStream(entity),
            &mut entry.queued_batch,
            None,
            Some(dispatch),
        );
        self.position_streams.insert(entity, entry);
        Some(output)
    }

    /// The current position stream output of `entity`.
    pub fn position_stream(&self, entity: Entity) -> Option<GpuBufferId> {
        self.position_streams.get(&entity).map(|entry| entry.output)
    }

    /// Releases `entity`'s position stream buffers and returns the output
    /// they held.
    pub fn remove_position_stream(&mut self, entity: Entity, buffers: &mut BufferStore) -> Option<GpuBufferId> {
        let entry = self.position_streams.remove(&entity)?;
        for handle in [entry.output, entry.positions, entry.params] {
            let _ = buffers.destroy(handle);
        }
        self.topologies.release(&entry.mesh, buffers);
        self.drop_pending(DispatchOwner::PositionStream(entity));
        Some(entry.output)
    }

    pub(super) fn accept_position_stream_inputs(
        &mut self,
        entity: Entity,
        mesh: &Mesh,
        positions: &[[f32; 3]],
        buffers: &mut BufferStore,
    ) -> Option<()> {
        if !valid_position_stream_inputs(mesh, positions) {
            self.remove_position_stream(entity, buffers);
            return None;
        }
        Some(())
    }

    /// Keeps the position streams `keep` accepts, given each entity and its
    /// output, and releases the rest. Returns how many were released.
    pub fn retain_position_streams(
        &mut self,
        buffers: &mut BufferStore,
        keep: impl FnMut(Entity, GpuBufferId) -> bool,
    ) -> usize {
        let released = collect_unkept_entities(
            self.position_streams
                .iter()
                .map(|(entity, entry)| (*entity, entry.output)),
            keep,
        );
        for entity in &released {
            self.remove_position_stream(*entity, buffers);
        }
        released.len()
    }
}

fn valid_position_stream_inputs(mesh: &Mesh, positions: &[[f32; 3]]) -> bool {
    let vertex_count = mesh.vertex_count();
    vertex_count > 0 && positions.len() == vertex_count
}

fn needs_position_stream_recreate(entry_generation: u64, deformer_generation: u64, same_mesh: bool) -> bool {
    entry_generation != deformer_generation || !same_mesh
}

fn position_stream_params(vertex_count: usize, triangle_offset: u32) -> SurfaceFrameParams {
    SurfaceFrameParams {
        vertex_count: vertex_count as u32,
        vertex_words: VERTEX_WORDS,
        flags: FLAG_REGENERATE_NORMALS + FLAG_POSITION_STREAM,
        generated_start: 0,
        triangle_offset,
        padding: [0; 3],
    }
}

fn position_stream_changed_bytes(positions: &[[f32; 3]], positions_changed: bool) -> Option<&[u8]> {
    positions_changed.then(|| bytemuck::cast_slice(positions))
}

/// The vertex attributes the surface-frame kernel leaves in place, as the
/// cloth vertex builder fills them: authored UVs when every vertex has one,
/// colors, and lightmap UVs.
fn attribute_vertices(mesh: &Mesh, positions: &[[f32; 3]]) -> Vec<SurfaceVertex> {
    let raw_uvs = acacia_mesh::engine::uvs(mesh);
    let uvs = (raw_uvs.len() == positions.len()).then_some(raw_uvs);
    let lightmap_uvs = acacia_mesh::engine::lightmap_uvs(mesh);
    let colors = acacia_mesh::engine::colors(mesh);
    positions
        .iter()
        .enumerate()
        .map(|(index, &position)| SurfaceVertex {
            position,
            normal: [0.0, 1.0, 0.0],
            uv: uvs.map_or([0.0, 0.0], |uvs| uvs[index]),
            color: colors
                .get(index)
                .map(|c| [c.r(), c.g(), c.b(), c.a()])
                .unwrap_or([1.0, 1.0, 1.0, 1.0]),
            tangent: [1.0, 0.0, 0.0, 1.0],
            lightmap_uv: lightmap_uvs.and_then(|uvs| uvs.get(index)).copied().unwrap_or([0.0; 2]),
        })
        .collect()
}

#[cfg(test)]
#[path = "../tests/skinned_mesh/position_stream.rs"]
mod tests;
