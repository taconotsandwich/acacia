use std::collections::HashMap;

use acacia_ecs::{Resource, World};
use acacia_gpu::{BufferDescriptor, BufferHandle, BufferStore, GpuDevice};
use bytemuck::{Pod, Zeroable};

use crate::feature::{PipelineSlot, RenderFeature};
use crate::graph::RenderGraph;

/// Mirrors wgpu's `DrawIndexedIndirectArgs` layout for indirect draw calls.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct DrawIndexedIndirectArgs {
    pub index_count: u32,
    pub instance_count: u32,
    pub first_index: u32,
    pub base_vertex: i32,
    pub first_instance: u32,
}

// Compile-time assertion: DrawIndexedIndirectArgs must be exactly 20 bytes.
const _: () = assert!(
    std::mem::size_of::<DrawIndexedIndirectArgs>() == 20,
    "DrawIndexedIndirectArgs must be exactly 20 bytes"
);

/// A batch of instances sharing the same pipeline and mesh.
#[derive(Debug, Clone)]
pub struct IndirectDrawBatch {
    /// Index into the indirect args buffer.
    pub args_index: u32,
    /// Pipeline key for selecting the correct render pipeline.
    pub pipeline_key: u64,
    /// Mesh index/id for vertex+index buffer binding.
    pub mesh_id: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndirectDrawConfig {
    pub max_draws: u32,
    pub compact_draws: bool,
}

impl Default for IndirectDrawConfig {
    fn default() -> Self {
        Self {
            max_draws: 100_000,
            compact_draws: true,
        }
    }
}

/// ECS resource holding indirect draw arguments and batch metadata.
pub struct IndirectDrawBuffer {
    /// Per-batch draw arguments.
    args: Vec<DrawIndexedIndirectArgs>,
    /// Batch metadata for CPU-side iteration.
    batches: Vec<IndirectDrawBatch>,
    /// Byte offsets into the GPU indirect args buffer by entity index.
    entity_offsets: HashMap<u32, u64>,
    gpu_buffer: Option<BufferHandle>,
    gpu_capacity_bytes: u64,
    dirty: bool,
    config: IndirectDrawConfig,
}

impl Resource for IndirectDrawBuffer {}

impl IndirectDrawBuffer {
    pub fn new() -> Self {
        Self::with_config(IndirectDrawConfig::default())
    }

    pub fn with_config(config: IndirectDrawConfig) -> Self {
        Self {
            args: Vec::new(),
            batches: Vec::new(),
            entity_offsets: HashMap::new(),
            gpu_buffer: None,
            gpu_capacity_bytes: 0,
            dirty: false,
            config,
        }
    }

    pub fn clear(&mut self) {
        self.args.clear();
        self.batches.clear();
        self.entity_offsets.clear();
        self.dirty = true;
    }

    pub fn push_batch(&mut self, batch: IndirectDrawBatch, args: DrawIndexedIndirectArgs) {
        if self.args.len() >= self.config.max_draws as usize {
            return;
        }
        self.args.push(args);
        self.batches.push(batch);
        self.dirty = true;
    }

    pub fn push_draw(&mut self, entity_index: u32, args: DrawIndexedIndirectArgs) -> Option<u64> {
        if self.args.len() >= self.config.max_draws as usize {
            return None;
        }
        let offset = self.args.len() as u64 * std::mem::size_of::<DrawIndexedIndirectArgs>() as u64;
        let args_index = self.args.len() as u32;
        self.args.push(args);
        self.batches.push(IndirectDrawBatch {
            args_index,
            pipeline_key: 0,
            mesh_id: 0,
        });
        self.entity_offsets.insert(entity_index, offset);
        self.dirty = true;
        Some(offset)
    }

    pub fn args(&self) -> &[DrawIndexedIndirectArgs] {
        &self.args
    }

    pub fn batches(&self) -> &[IndirectDrawBatch] {
        &self.batches
    }

    pub fn args_as_bytes(&self) -> &[u8] {
        bytemuck::cast_slice(&self.args)
    }

    pub fn batch_count(&self) -> usize {
        self.batches.len()
    }

    pub fn config(&self) -> IndirectDrawConfig {
        self.config
    }

    pub fn set_config(&mut self, config: IndirectDrawConfig) {
        if self.config != config {
            self.config = config;
            self.clear();
        }
    }

    pub fn offset_for_entity(&self, entity_index: u32) -> Option<u64> {
        self.entity_offsets.get(&entity_index).copied()
    }

    pub fn gpu_buffer(&self) -> Option<BufferHandle> {
        self.gpu_buffer
    }

    pub fn upload(&mut self, gpu: &GpuDevice, buffers: &mut BufferStore) -> Option<BufferHandle> {
        if self.args.is_empty() {
            return None;
        }

        let required_bytes = self.args_as_bytes().len() as u64;
        if self.gpu_buffer.is_none() || self.gpu_capacity_bytes < required_bytes {
            if let Some(old) = self.gpu_buffer.take() {
                let _ = buffers.destroy(old);
            }
            let capacity = required_bytes.max(1);
            self.gpu_buffer = Some(buffers.create(
                gpu,
                &BufferDescriptor {
                    label: "indirect_draw_args",
                    size: capacity,
                    usage: wgpu::BufferUsages::INDIRECT
                        | wgpu::BufferUsages::STORAGE
                        | wgpu::BufferUsages::COPY_DST,
                },
            ));
            self.gpu_capacity_bytes = capacity;
            self.dirty = true;
        }

        let handle = self.gpu_buffer?;
        if self.dirty {
            let bytes = self.args_as_bytes().to_vec();
            if buffers.write(gpu, handle, 0, &bytes).is_err() {
                return None;
            }
            self.dirty = false;
        }
        Some(handle)
    }
}

impl Default for IndirectDrawBuffer {
    fn default() -> Self {
        Self::new()
    }
}

pub struct IndirectDrawFeature {
    pub config: IndirectDrawConfig,
}

impl IndirectDrawFeature {
    pub fn new() -> Self {
        Self {
            config: IndirectDrawConfig::default(),
        }
    }

    pub fn with_config(config: IndirectDrawConfig) -> Self {
        Self { config }
    }

    pub fn indirect_args_size(&self) -> u64 {
        u64::from(self.config.max_draws) * std::mem::size_of::<DrawIndexedIndirectArgs>() as u64
    }
}

impl Default for IndirectDrawFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderFeature for IndirectDrawFeature {
    fn id(&self) -> &'static str {
        "acacia::indirect_draw"
    }

    fn name(&self) -> &str {
        "Indirect Draw"
    }

    fn description(&self) -> &str {
        "Compacts visible draw commands into a GPU indirect argument buffer"
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Buffer("indirect_draw_args".into())]
    }

    fn build(&self, graph: &mut RenderGraph, _world: &World) {
        let size = self.indirect_args_size();
        graph.add_compute_pass("prepare_indirect_draws", |b| {
            b.write_buffer(
                "indirect_draw_args",
                wgpu::BufferUsages::INDIRECT
                    | wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_DST,
                size,
            );
            b.set_compute_execute(|_ctx, _res| {});
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draw_indexed_indirect_args_size() {
        assert_eq!(std::mem::size_of::<DrawIndexedIndirectArgs>(), 20);
    }

    #[test]
    fn push_clear_batch_count() {
        let mut buf = IndirectDrawBuffer::new();
        assert_eq!(buf.batch_count(), 0);

        buf.push_batch(
            IndirectDrawBatch {
                args_index: 0,
                pipeline_key: 42,
                mesh_id: 1,
            },
            DrawIndexedIndirectArgs {
                index_count: 36,
                instance_count: 10,
                first_index: 0,
                base_vertex: 0,
                first_instance: 0,
            },
        );
        assert_eq!(buf.batch_count(), 1);
        assert_eq!(buf.args().len(), 1);
        assert_eq!(buf.args()[0].index_count, 36);
        assert_eq!(buf.args()[0].instance_count, 10);
        assert_eq!(buf.batches()[0].pipeline_key, 42);

        buf.push_batch(
            IndirectDrawBatch {
                args_index: 1,
                pipeline_key: 99,
                mesh_id: 2,
            },
            DrawIndexedIndirectArgs {
                index_count: 24,
                instance_count: 5,
                first_index: 0,
                base_vertex: 0,
                first_instance: 10,
            },
        );
        assert_eq!(buf.batch_count(), 2);

        buf.clear();
        assert_eq!(buf.batch_count(), 0);
        assert!(buf.args().is_empty());
        assert!(buf.batches().is_empty());
    }

    #[test]
    fn args_as_bytes_length() {
        let mut buf = IndirectDrawBuffer::new();
        assert!(buf.args_as_bytes().is_empty());

        buf.push_batch(
            IndirectDrawBatch {
                args_index: 0,
                pipeline_key: 0,
                mesh_id: 0,
            },
            DrawIndexedIndirectArgs::default(),
        );
        assert_eq!(buf.args_as_bytes().len(), 20);
    }

    #[test]
    fn push_draw_records_entity_offsets() {
        let mut buf = IndirectDrawBuffer::new();
        let offset = buf
            .push_draw(
                42,
                DrawIndexedIndirectArgs {
                    index_count: 6,
                    instance_count: 1,
                    first_index: 0,
                    base_vertex: 0,
                    first_instance: 0,
                },
            )
            .unwrap();
        assert_eq!(offset, 0);
        assert_eq!(buf.offset_for_entity(42), Some(0));
        assert_eq!(buf.batch_count(), 1);
    }

    #[test]
    fn indirect_feature_declares_args_buffer() {
        let feature = IndirectDrawFeature::with_config(IndirectDrawConfig {
            max_draws: 8,
            compact_draws: true,
        });
        assert_eq!(feature.id(), "acacia::indirect_draw");
        assert_eq!(feature.indirect_args_size(), 160);
        assert_eq!(
            feature.produces(),
            vec![PipelineSlot::Buffer("indirect_draw_args".into())]
        );
    }
}
