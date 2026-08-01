use std::collections::HashMap;

use acacia_ecs::{Resource, World};
use acacia_gpu::api::{Buffer, RenderPass};
use acacia_gpu::{BufferDescriptor, BufferHandle, BufferStore, GpuDevice};
use bytemuck::{Pod, Zeroable};

use acacia_render::config::settings::{setting_bool, setting_u32_at_least};
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;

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

/// Stride between consecutive `DrawIndexedIndirectArgs` entries in a packed
/// indirect-args buffer, in bytes.
pub const INDIRECT_ARGS_STRIDE: u64 = std::mem::size_of::<DrawIndexedIndirectArgs>() as u64;

/// Returns `true` when the runtime should batch `count` contiguous indirect
/// draw calls into a single `multi_draw_indexed_indirect`. Returns `false` when
/// the device lacks multi-draw support (fallback to per-entry direct draws) or
/// when batching would not save a call (count <= 1).
#[inline]
pub fn should_use_multi_draw(supports_multi_draw: bool, count: u32) -> bool {
    count > 1 && supports_multi_draw
}

/// Abstraction over the dispatch surface so the branch logic can be exercised
/// in unit tests without a real GPU. The production implementation records
/// Acacia RHI commands; test implementations can record calls into a `Vec`.
pub trait IndirectDispatcher {
    /// Issue a single indexed indirect draw at `offset` bytes into the args
    /// buffer.
    fn draw_indexed_indirect(&mut self, offset: u64);

    /// Issue a batched indexed indirect draw of `count` contiguous entries
    /// starting at `base_offset` bytes into the args buffer. Implementations
    /// MAY assume the device supports multi-draw indirect --
    /// callers must check via [`should_use_multi_draw`] before invoking.
    fn multi_draw_indexed_indirect(&mut self, base_offset: u64, count: u32);
}

/// Dispatch `count` consecutive indirect draws starting at `base_offset`.
///
/// When `supports_multi_draw` is true and `count > 1`, the helper
/// issues a single `multi_draw_indexed_indirect`. Otherwise it falls back to
/// `count` individual `draw_indexed_indirect` calls at successive offsets
/// `base_offset + i * INDIRECT_ARGS_STRIDE`.
///
/// The fallback path is correct on every Acacia backend (it relies only on the
/// always-available `draw_indexed_indirect`) but is slower for large batches
/// because each draw call crosses the CPU/GPU boundary.
pub fn dispatch_indirect_draws<D: IndirectDispatcher + ?Sized>(
    dispatcher: &mut D,
    supports_multi_draw: bool,
    base_offset: u64,
    count: u32,
) {
    if count == 0 {
        return;
    }
    if should_use_multi_draw(supports_multi_draw, count) {
        dispatcher.multi_draw_indexed_indirect(base_offset, count);
    } else {
        for i in 0..u64::from(count) {
            dispatcher.draw_indexed_indirect(base_offset + i * INDIRECT_ARGS_STRIDE);
        }
    }
}

/// Records indirect draws into an Acacia render pass.
pub struct RenderPassDispatcher<'a, 'encoder> {
    pass: &'a mut RenderPass<'encoder>,
    buffer: &'a Buffer,
}

impl<'a, 'encoder> RenderPassDispatcher<'a, 'encoder> {
    pub fn new(pass: &'a mut RenderPass<'encoder>, buffer: &'a Buffer) -> Self {
        Self { pass, buffer }
    }
}

impl IndirectDispatcher for RenderPassDispatcher<'_, '_> {
    fn draw_indexed_indirect(&mut self, offset: u64) {
        self.pass.draw_indexed_indirect(self.buffer, offset);
    }

    fn multi_draw_indexed_indirect(&mut self, base_offset: u64, count: u32) {
        self.pass
            .multi_draw_indexed_indirect(self.buffer, base_offset, count);
    }
}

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

/// Build an [`IndirectDrawConfig`] from a feature's authored settings.
///
/// The generic setting readers stay in `acacia-render`; this feature-kind
/// specific parser lives with the type it builds.
pub fn indirect_draw_config_from_settings(
    settings: &acacia_binary::Table,
) -> Result<IndirectDrawConfig, String> {
    Ok(IndirectDrawConfig {
        max_draws: setting_u32_at_least(
            settings,
            "max_draws",
            IndirectDrawConfig::default().max_draws,
            1,
        )?,
        compact_draws: setting_bool(
            settings,
            "compact_draws",
            IndirectDrawConfig::default().compact_draws,
        )?,
    })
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
                    usage: acacia_gpu::BufferUsages::INDIRECT
                        | acacia_gpu::BufferUsages::STORAGE
                        | acacia_gpu::BufferUsages::COPY_DST,
                },
            ));
            self.gpu_capacity_bytes = capacity;
            self.dirty = true;
        }

        let handle = self.gpu_buffer?;
        if self.dirty {
            if buffers.write(gpu, handle, 0, self.args_as_bytes()).is_err() {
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
                acacia_gpu::BufferUsages::INDIRECT
                    | acacia_gpu::BufferUsages::STORAGE
                    | acacia_gpu::BufferUsages::COPY_DST,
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

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum DispatchCall {
        Single { offset: u64 },
        Multi { base_offset: u64, count: u32 },
    }

    #[derive(Default)]
    struct TraceDispatcher {
        calls: Vec<DispatchCall>,
    }

    impl IndirectDispatcher for TraceDispatcher {
        fn draw_indexed_indirect(&mut self, offset: u64) {
            self.calls.push(DispatchCall::Single { offset });
        }
        fn multi_draw_indexed_indirect(&mut self, base_offset: u64, count: u32) {
            self.calls.push(DispatchCall::Multi { base_offset, count });
        }
    }

    #[test]
    fn should_use_multi_draw_requires_feature_and_more_than_one_entry() {
        assert!(!should_use_multi_draw(true, 0));
        assert!(!should_use_multi_draw(true, 1));
        assert!(should_use_multi_draw(true, 2));
        assert!(should_use_multi_draw(true, 1_000));

        assert!(!should_use_multi_draw(false, 0));
        assert!(!should_use_multi_draw(false, 1));
        assert!(!should_use_multi_draw(false, 2));
        assert!(!should_use_multi_draw(false, 1_000));
    }

    #[test]
    fn dispatch_zero_count_emits_no_calls() {
        let mut trace = TraceDispatcher::default();
        dispatch_indirect_draws(&mut trace, true, 0, 0);
        assert!(trace.calls.is_empty());

        let mut trace = TraceDispatcher::default();
        dispatch_indirect_draws(&mut trace, false, 0, 0);
        assert!(trace.calls.is_empty());
    }

    #[test]
    fn dispatch_single_count_uses_direct_draw_regardless_of_feature() {
        for supports_multi_draw in [true, false] {
            let mut trace = TraceDispatcher::default();
            dispatch_indirect_draws(&mut trace, supports_multi_draw, 40, 1);
            assert_eq!(trace.calls, vec![DispatchCall::Single { offset: 40 }]);
        }
    }

    #[test]
    fn dispatch_with_feature_collapses_to_single_multi_draw() {
        let mut trace = TraceDispatcher::default();
        dispatch_indirect_draws(&mut trace, true, 60, 4);
        assert_eq!(
            trace.calls,
            vec![DispatchCall::Multi {
                base_offset: 60,
                count: 4
            }]
        );
    }

    #[test]
    fn dispatch_without_feature_emits_n_direct_draws_at_stride_offsets() {
        let base = 100;
        let count = 4u32;
        let mut trace = TraceDispatcher::default();
        dispatch_indirect_draws(&mut trace, false, base, count);
        assert_eq!(
            trace.calls,
            vec![
                DispatchCall::Single { offset: 100 },
                DispatchCall::Single { offset: 120 },
                DispatchCall::Single { offset: 140 },
                DispatchCall::Single { offset: 160 },
            ]
        );
        assert_eq!(INDIRECT_ARGS_STRIDE, 20);
    }

    #[test]
    fn fallback_and_multi_path_cover_identical_buffer_ranges() {
        let base = 200;
        let count = 5u32;

        let mut fallback = TraceDispatcher::default();
        dispatch_indirect_draws(&mut fallback, false, base, count);

        let mut multi = TraceDispatcher::default();
        dispatch_indirect_draws(&mut multi, true, base, count);

        let fallback_byte_range: Vec<u64> = fallback
            .calls
            .iter()
            .map(|c| match c {
                DispatchCall::Single { offset } => *offset,
                DispatchCall::Multi { .. } => panic!("fallback path should not emit multi-draw"),
            })
            .collect();
        let expected: Vec<u64> = (0..u64::from(count))
            .map(|i| base + i * INDIRECT_ARGS_STRIDE)
            .collect();
        assert_eq!(fallback_byte_range, expected);

        assert_eq!(multi.calls.len(), 1);
        match &multi.calls[0] {
            DispatchCall::Multi {
                base_offset,
                count: c,
            } => {
                assert_eq!(*base_offset, base);
                assert_eq!(*c, count);
                let multi_range =
                    (*base_offset)..(*base_offset + u64::from(*c) * INDIRECT_ARGS_STRIDE);
                let fallback_range_start = *fallback_byte_range.first().unwrap();
                let fallback_range_end =
                    *fallback_byte_range.last().unwrap() + INDIRECT_ARGS_STRIDE;
                assert_eq!(multi_range.start, fallback_range_start);
                assert_eq!(multi_range.end, fallback_range_end);
            }
            DispatchCall::Single { .. } => panic!("multi path should emit a multi-draw"),
        }
    }
}
