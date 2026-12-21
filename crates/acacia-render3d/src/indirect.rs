use std::collections::HashMap;

use acacia_ecs::Resource;
use acacia_gpu::api::{BindGroup, BindingResource, Buffer, BufferBinding, RenderPass};
use acacia_gpu::{BufferStore, FrameUploadBatch, GpuBufferId, GpuDevice};
use acacia_rhi::BufferDescriptor;
use bytemuck::{Pod, Zeroable};

use crate::gpu_cull::MultiBatchCull;

use acacia_core::{SettingBlock, SettingSchema};
use acacia_render::RenderPassEvent;
use acacia_render::config::FeatureSettingError;
use acacia_render::config::settings::{bool_field, setting_bool, setting_u32, u32_field};
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};

/// Mirrors wgpu's `DrawIndexedIndirectArgs` layout for indirect draw calls.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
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

/// True when the adapter's feature mask allows a non-zero `first_instance` in
/// indirect draw arguments.
#[must_use]
pub(crate) fn features_support_indirect_first_instance(features: acacia_rhi::GraphicsFeatures) -> bool {
    features.contains(acacia_rhi::GraphicsFeatures::INDIRECT_FIRST_INSTANCE)
}

/// True when indirect arguments may start past instance 0. Without
/// `INDIRECT_FIRST_INSTANCE` a non-zero `first_instance` is invalid (WebGPU
/// rejects or ignores it), so draws that index the instance table directly
/// draw without indirect arguments, and GPU-driven batches move their
/// `visible_indices` binding instead (see [`CulledDraws`]).
#[must_use]
pub fn supports_indirect_first_instance(gpu: &GpuDevice) -> bool {
    features_support_indirect_first_instance(gpu.features())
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
        self.pass.multi_draw_indexed_indirect(self.buffer, base_offset, count);
    }
}

/// The instances in each `visible_indices` segment of a multi-batch cull
/// are a multiple of this, so every segment starts at a storage offset any
/// device accepts (`min_storage_buffer_offset_alignment` is at most 256).
pub const CULL_SEGMENT_INSTANCES: u32 = 64;

/// How a pass draws what a GPU cull kept: one batch reading the whole
/// `visible_indices` list, or the per-batch segments of a multi-batch cull.
/// The draw group binds `visible_indices` with a dynamic offset. With
/// `INDIRECT_FIRST_INSTANCE` each batch's `first_instance` selects its
/// segment and one dispatch draws every batch; without it every batch starts
/// at instance 0 and the group is rebound at each batch's segment instead.
#[derive(Clone, Copy, Debug)]
pub struct CulledDraws {
    batches: Option<MultiBatchCull>,
    segments_by_first_instance: bool,
    multi_draw: bool,
}

/// Abstraction over the bind-group and indirect-draw commands a culled draw
/// issues, so unit tests can judge segment selection without a GPU device.
pub(crate) trait CulledDrawTarget: IndirectDispatcher {
    fn set_visible_bind_group(&mut self, dynamic_offset: u32);
}

struct RenderPassCulledTarget<'a, 'pass, 'encoder> {
    pass: &'a mut RenderPass<'encoder>,
    index: u32,
    group: &'pass BindGroup,
    indirect: &'pass Buffer,
}

impl IndirectDispatcher for RenderPassCulledTarget<'_, '_, '_> {
    fn draw_indexed_indirect(&mut self, offset: u64) {
        self.pass.draw_indexed_indirect(self.indirect, offset);
    }

    fn multi_draw_indexed_indirect(&mut self, base_offset: u64, count: u32) {
        self.pass.multi_draw_indexed_indirect(self.indirect, base_offset, count);
    }
}

impl CulledDrawTarget for RenderPassCulledTarget<'_, '_, '_> {
    fn set_visible_bind_group(&mut self, dynamic_offset: u32) {
        self.pass.set_bind_group(self.index, self.group, &[dynamic_offset]);
    }
}

impl CulledDraws {
    #[must_use]
    pub fn new(gpu: &GpuDevice, batches: Option<MultiBatchCull>) -> Self {
        Self::from_capabilities(
            batches,
            supports_indirect_first_instance(gpu),
            gpu.supports_multi_draw_indirect(),
        )
    }

    #[must_use]
    pub(crate) fn from_capabilities(
        batches: Option<MultiBatchCull>,
        segments_by_first_instance: bool,
        multi_draw: bool,
    ) -> Self {
        Self {
            batches,
            segments_by_first_instance,
            multi_draw,
        }
    }

    pub(crate) fn segment_binding_size(&self) -> Option<u64> {
        match self.batches {
            Some(cull) if !self.segments_by_first_instance => Some(u64::from(cull.max_per_batch) * 4),
            _ => None,
        }
    }

    /// The `visible_indices` binding of the draw group: the whole list, or
    /// one batch's segment that the draw moves by the dynamic offset.
    #[must_use]
    pub fn visible_binding<'a>(&self, visible: &'a Buffer) -> BindingResource<'a> {
        match self.segment_binding_size() {
            Some(size) => BindingResource::Buffer(BufferBinding {
                buffer: visible,
                offset: 0,
                size: Some(size),
            }),
            None => visible.as_entire_binding(),
        }
    }

    pub(crate) fn draw_calls<T: CulledDrawTarget + ?Sized>(&self, target: &mut T) {
        match self.batches {
            None => {
                target.set_visible_bind_group(0);
                target.draw_indexed_indirect(0);
            }
            Some(cull) if self.segments_by_first_instance => {
                target.set_visible_bind_group(0);
                dispatch_indirect_draws(target, self.multi_draw, 0, cull.batch_count);
            }
            Some(cull) => {
                for batch in 0..cull.batch_count {
                    target.set_visible_bind_group(batch * cull.max_per_batch * 4);
                    target.draw_indexed_indirect(u64::from(batch) * INDIRECT_ARGS_STRIDE);
                }
            }
        }
    }

    /// Bind `group` at `index` and draw every batch from `indirect`.
    pub fn draw(&self, pass: &mut RenderPass<'_>, index: u32, group: &BindGroup, indirect: &Buffer) {
        let mut target = RenderPassCulledTarget {
            pass,
            index,
            group,
            indirect,
        };
        self.draw_calls(&mut target);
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

/// ECS resource holding indirect draw arguments and batch metadata.
pub struct IndirectDrawBuffer {
    /// Per-batch draw arguments.
    args: Vec<DrawIndexedIndirectArgs>,
    /// Batch metadata for CPU-side iteration.
    batches: Vec<IndirectDrawBatch>,
    /// Byte offsets into the GPU indirect args buffer by entity index.
    entity_offsets: HashMap<u32, u64>,
    gpu_buffer: Option<GpuBufferId>,
    gpu_capacity_bytes: u64,
    uploaded_args: Vec<DrawIndexedIndirectArgs>,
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
            uploaded_args: Vec::new(),
            config,
        }
    }

    pub fn clear(&mut self) {
        self.args.clear();
        self.batches.clear();
        self.entity_offsets.clear();
    }

    pub fn push_batch(&mut self, batch: IndirectDrawBatch, args: DrawIndexedIndirectArgs) {
        if self.args.len() >= self.config.max_draws as usize {
            return;
        }
        self.args.push(args);
        self.batches.push(batch);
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

    pub fn gpu_buffer(&self) -> Option<GpuBufferId> {
        self.gpu_buffer
    }

    fn needs_upload(&self) -> bool {
        self.uploaded_args != self.args
    }

    pub fn upload(
        &mut self,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        uploads: &mut FrameUploadBatch,
    ) -> Option<GpuBufferId> {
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
                &BufferDescriptor::labeled(
                    "indirect_draw_args",
                    capacity,
                    acacia_rhi::BufferUsages::INDIRECT
                        | acacia_rhi::BufferUsages::STORAGE
                        | acacia_rhi::BufferUsages::COPY_DST,
                ),
            ));
            self.gpu_capacity_bytes = capacity;
            self.uploaded_args.clear();
        }

        let handle = self.gpu_buffer?;
        if self.needs_upload() {
            if uploads.write(buffers, handle, 0, self.args_as_bytes()).is_err() {
                return None;
            }
            self.uploaded_args.clone_from(&self.args);
        }
        Some(handle)
    }
}

impl Default for IndirectDrawBuffer {
    fn default() -> Self {
        Self::new()
    }
}

pub struct AcaciaIndirectDrawFeature {
    pub config: IndirectDrawConfig,
}

impl AcaciaIndirectDrawFeature {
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

impl Default for AcaciaIndirectDrawFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl AcaciaRenderFeature for AcaciaIndirectDrawFeature {
    fn id(&self) -> &'static str {
        "acacia::indirect_draw"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::BeforeRendering)
    }

    fn order(&self) -> i32 {
        200
    }

    fn name(&self) -> &str {
        "Indirect Draw"
    }

    fn description(&self) -> &str {
        "Compacts visible draw commands into a GPU indirect argument buffer"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            let size = self.indirect_args_size();
            graph.add_compute_pass("prepare_indirect_draws", |b| {
                b.write_buffer(
                    "indirect_draw_args",
                    acacia_rhi::BufferUsages::INDIRECT
                        | acacia_rhi::BufferUsages::STORAGE
                        | acacia_rhi::BufferUsages::COPY_DST,
                    size,
                );
                b.set_compute_execute(|_ctx, _res| {});
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaIndirectDrawFeature {
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Buffer("indirect_draw_args".into())]
    }

    fn settings_schema(&self) -> SettingSchema {
        SettingSchema::new(
            self.id().to_owned(),
            vec![
                u32_field("max_draws", 100_000, 1, None),
                bool_field("compact_draws", true),
            ],
        )
        .expect("indirect draw settings schema")
    }

    fn apply_settings(&mut self, settings: &SettingBlock) -> Result<(), FeatureSettingError> {
        self.config = IndirectDrawConfig {
            max_draws: setting_u32(settings, "max_draws")?,
            compact_draws: setting_bool(settings, "compact_draws")?,
        };
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/indirect/mod.rs"]
mod tests;
