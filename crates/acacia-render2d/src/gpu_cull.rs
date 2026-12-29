//! GPU sprite culling, bitonic sorting (`KeyedSort`), instance packing, and
//! slice indirect-draw argument generation.

mod special_buffers;

use std::sync::{Mutex, PoisonError};

use acacia_ecs::Resource;
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, Buffer, ComputePass,
    ComputePipeline, ComputePipelineDescriptor, PipelineCompilationOptions, PipelineLayoutDescriptor, TextureView,
};
use acacia_gpu::{BINDLESS_TEXTURE_ARRAY_SIZE, GpuDevice, GpuDeviceId, GpuError, GpuTextureId, TextureStore};
use acacia_render::keyed_sort::{KeyedSort, KeyedSortLayout};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferDescriptor, BufferUsages,
    GraphicsFeatures, ShaderStages,
};
use acacia_shader::{ShaderError, ShaderLibrary};
use bytemuck::{bytes_of, cast_slice};

use crate::atlas_index::{SpriteAtlasIndex, SpriteNormalIndex};
#[cfg(test)]
use crate::gpu_table::encode_slice_boundary_key;
use crate::gpu_table::{
    DrawIndexedIndirectArgs, PreparedMaskedSpriteDraw, PreparedMaterialSpriteDraw, PreparedPolygonDraw,
    SpriteCullParams,
};
use crate::instance::{INSTANCE_ALPHA_STRAIGHT, INSTANCE_TARGET_SRGB_ENCODE, SpriteInstance};
use crate::pipeline::compile_sprite_cull_shader;
use crate::render_resources::SpriteRenderResources;
use crate::sprite_asset::SpriteAlphaEncoding;
use crate::sprite_mask::{MaskStencilOp, PreparedSpriteMaskDraw, SpriteMaskInteraction};

use special_buffers::{InstanceSliceBuffer, PairedInstanceSliceBuffer};

const WORKGROUP_SIZE: u32 = 64;
const SORT_KEY_WORDS: u32 = 4;
const MIN_SORT_CAPACITY: usize = 64;
const MIN_SLICE_CAPACITY: usize = 16;
pub(crate) const MAX_PARAMS_SLOTS: usize = 8;

struct CachedParamsSlot {
    bytes: [u8; std::mem::size_of::<SpriteCullParams>()],
    buffer: Buffer,
    bg0: BindGroup,
}

/// Compute the bindless atlas and normal-map array capacities the device
/// supports within `max_sampled_array_elements`.
pub(crate) fn bindless_capacities(features: GraphicsFeatures, max_sampled_array_elements: u32) -> (u32, u32) {
    let required =
        GraphicsFeatures::TEXTURE_BINDING_ARRAY | GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX;
    if !features.contains(required) || max_sampled_array_elements == 0 {
        return (0, 0);
    }
    let atlas_cap = BINDLESS_TEXTURE_ARRAY_SIZE.min(max_sampled_array_elements);
    let normal_cap = max_sampled_array_elements
        .saturating_sub(atlas_cap)
        .min(BINDLESS_TEXTURE_ARRAY_SIZE);
    (atlas_cap, normal_cap)
}

/// Whether the current frame's atlases (and normal maps when lit) fit in the
/// bindless arrays.
pub(crate) fn can_use_bindless(
    atlas_count: usize,
    normal_count: usize,
    lit: bool,
    atlas_cap: u32,
    normal_cap: u32,
) -> bool {
    atlas_cap > 0
        && atlas_count <= atlas_cap as usize
        && (!lit || (normal_cap > 0 && normal_count <= normal_cap as usize))
}

/// Whether the GPU indirect draw path can draw every slice for this view:
/// either bindless covers all atlases/normals or at most one atlas (and one
/// normal when lit) is bound with one uniform effective filter mode, and either
/// `INDIRECT_FIRST_INSTANCE` is present or there is only one slice (`first_instance == 0`).
pub(crate) fn can_use_gpu_indirect(
    use_bindless: bool,
    atlas_count: usize,
    normal_count: usize,
    lit: bool,
    supports_first_instance: bool,
    slice_count: u32,
    uniform_non_bindless_filter: bool,
) -> bool {
    let texture_binding_ok =
        use_bindless || (atlas_count <= 1 && uniform_non_bindless_filter && (!lit || normal_count <= 1));
    let slice_offset_ok = supports_first_instance || slice_count <= 1;
    texture_binding_ok && slice_offset_ok
}

/// Next power-of-two entry capacity for [`KeyedSort`] (`>= 64`).
#[inline]
pub(crate) fn next_sort_capacity(required: usize) -> u32 {
    let min_cap = required.max(MIN_SORT_CAPACITY);
    let cap = min_cap.next_power_of_two();
    u32::try_from(cap).expect("sprite sort capacity fits in u32")
}

/// Number of 64-thread workgroups required to cover `items`.
#[inline]
pub(crate) fn compute_workgroups(items: u32) -> u32 {
    items.div_ceil(WORKGROUP_SIZE)
}

/// Pack `KeyedSortLayout::passes()` into a uniform buffer with each pass
/// aligned to `min_uniform_offset_alignment` (`>= 16`). Returns the buffer
/// bytes and the dynamic offset for each pass.
pub(crate) fn build_pass_uniform_buffer(layout: KeyedSortLayout, min_align: u32) -> (Vec<u8>, Vec<u32>) {
    let passes = layout.passes();
    let stride = min_align.max(16) as usize;
    if passes.is_empty() {
        return (vec![0u8; stride], Vec::new());
    }
    let mut bytes = vec![0u8; passes.len() * stride];
    let mut offsets = Vec::with_capacity(passes.len());
    for (i, pass) in passes.iter().enumerate() {
        let offset = i * stride;
        let src = bytes_of(pass);
        bytes[offset..offset + src.len()].copy_from_slice(src);
        offsets.push(offset as u32);
    }
    (bytes, offsets)
}

/// Deduplicated slice schedule for interleaving GPU-sorted sprites with
/// CPU-ordered non-sprite draws (contributors and world UI).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SliceSchedule {
    /// Distinct boundary keys uploaded to `slice_keys` (`K` entries).
    pub boundary_keys: Vec<[u32; 4]>,
    /// For each boundary `b in 0..K`, the range `start..end` in the sorted
    /// non-sprite draw list that executes immediately after sprite slice `b`.
    pub non_sprite_groups: Vec<std::ops::Range<usize>>,
}

impl SliceSchedule {
    /// Total number of indirect sprite slices (`K + 1`).
    pub(crate) fn slice_count(&self) -> u32 {
        (self.boundary_keys.len() + 1) as u32
    }
}

/// Partition sorted non-sprite 4-word boundary keys into distinct boundary
/// groups so `cs_build_slices` produces `K + 1` indirect sprite slices
/// interleaved between them in exact sort-key order.
pub(crate) fn build_slice_schedule_from_boundaries(sorted_boundaries: &[[u32; 4]]) -> SliceSchedule {
    let mut schedule = SliceSchedule::default();
    let mut i = 0usize;
    while i < sorted_boundaries.len() {
        let boundary = sorted_boundaries[i];
        let start = i;
        i += 1;
        while i < sorted_boundaries.len() && sorted_boundaries[i] == boundary {
            i += 1;
        }
        schedule.boundary_keys.push(boundary);
        schedule.non_sprite_groups.push(start..i);
    }
    schedule
}

/// Partition sorted non-sprite `u128` draw keys into distinct boundary groups.
#[cfg(test)]
pub(crate) fn build_slice_schedule(sorted_non_sprite_keys: &[u128]) -> SliceSchedule {
    let boundaries: Vec<[u32; 4]> = sorted_non_sprite_keys
        .iter()
        .map(|&key| encode_slice_boundary_key(key))
        .collect();
    build_slice_schedule_from_boundaries(&boundaries)
}

/// Non-sprite draw interleaved with GPU-sorted sprite slices inside the 2D
/// painter pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NonSpriteDrawKind {
    Contributor {
        contributor_index: usize,
        item_index: usize,
        mask_interaction: SpriteMaskInteraction,
    },
    #[cfg(feature = "ui-integration")]
    WorldUI(usize),
    WorldText(usize),
    PolygonSprite(usize),
    MaskedSprite(usize),
    MaterialSprite(usize),
    MaskOp {
        mask_index: usize,
        op: MaskStencilOp,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NonSpriteDraw {
    pub boundary_key: [u32; 4],
    pub kind: NonSpriteDrawKind,
}

impl NonSpriteDraw {
    #[inline]
    pub(crate) fn kind_tie_rank(&self) -> u8 {
        match self.kind {
            NonSpriteDrawKind::MaskOp {
                op: MaskStencilOp::Increment,
                ..
            } => 0,
            NonSpriteDrawKind::MaskOp {
                op: MaskStencilOp::Decrement,
                ..
            } => 2,
            _ => 1,
        }
    }
}

/// View-local state produced by the `sprite_cull` compute pass and consumed by
/// the graphics pass (`sprites` / `world_sprites`) and `world_sprite_motion`.
#[derive(Clone, Debug, Default)]
pub(crate) struct PreparedGpuView {
    pub gpu_indirect_ok: bool,
    pub use_bindless: bool,
    pub uniform_filter_mode: Option<acacia_core::FilterMode>,
    pub params: SpriteCullParams,
    pub schedule: SliceSchedule,
    pub non_sprite_draws: Vec<NonSpriteDraw>,
    pub polygon_draws: Vec<PreparedPolygonDraw>,
    pub masked_draws: Vec<PreparedMaskedSpriteDraw>,
    pub material_draws: Vec<PreparedMaterialSpriteDraw>,
    pub mask_draws: Vec<PreparedSpriteMaskDraw>,
}

/// Compute pipelines and bind-group layouts for GPU sprite culling, sorting,
/// packing, and slice construction. Built once on [`SpriteRenderResources`].
/// Every pipeline layout stays within the downlevel 4-storage-buffer limit.
pub(crate) struct SpriteCullPipelines {
    pub keyed_sort: KeyedSort,
    pub bgl0: BindGroupLayout,
    pub bgl1_table: BindGroupLayout,
    pub bgl1_slices: BindGroupLayout,
    pub bgl2_instances: BindGroupLayout,
    pub bgl2_meta: BindGroupLayout,
    pub cs_clear: ComputePipeline,
    pub cs_cull: ComputePipeline,
    pub cs_pack: ComputePipeline,
    pub cs_pack_meta: ComputePipeline,
    pub cs_build_slices: ComputePipeline,
}

impl SpriteCullPipelines {
    pub(crate) fn new(gpu: &GpuDevice, shaders: &ShaderLibrary) -> Result<Self, ShaderError> {
        let keyed_sort = KeyedSort::new(gpu, shaders)?;
        let module = compile_sprite_cull_shader(gpu, shaders)?;
        let entry = |binding, ty| BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let storage = |read_only| BindingType::Buffer {
            ty: BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let bgl0 = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                entry(
                    0,
                    BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(1, storage(false)),
                entry(2, storage(false)),
            ])
            .with_label("acacia.render2d.cull_bgl0"),
        )?;
        let bgl1_table = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![entry(0, storage(true))])
                .with_label("acacia.render2d.cull_bgl1_table"),
        )?;
        let bgl1_slices = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![entry(1, storage(true)), entry(2, storage(false))])
                .with_label("acacia.render2d.cull_bgl1_slices"),
        )?;
        let bgl2_instances = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![entry(0, storage(false))])
                .with_label("acacia.render2d.cull_bgl2_instances"),
        )?;
        let bgl2_meta = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![entry(1, storage(false))])
                .with_label("acacia.render2d.cull_bgl2_meta"),
        )?;

        let make = |label, entry_point, layouts: &[Option<&BindGroupLayout>]| -> Result<ComputePipeline, GpuError> {
            let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: layouts,
                immediate_size: 0,
            })?;
            gpu.create_compute_pipeline(&ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                module: &module,
                entry_point: Some(entry_point),
                compilation_options: PipelineCompilationOptions::default(),
                cache: None,
            })
        };

        Ok(Self {
            keyed_sort,
            cs_clear: make("acacia.render2d.cs_clear", "cs_clear", &[Some(&bgl0)])?,
            cs_cull: make("acacia.render2d.cs_cull", "cs_cull", &[Some(&bgl0), Some(&bgl1_table)])?,
            cs_pack: make(
                "acacia.render2d.cs_pack",
                "cs_pack",
                &[Some(&bgl0), Some(&bgl1_table), Some(&bgl2_instances)],
            )?,
            cs_pack_meta: make(
                "acacia.render2d.cs_pack_meta",
                "cs_pack_meta",
                &[Some(&bgl0), Some(&bgl1_table), Some(&bgl2_meta)],
            )?,
            cs_build_slices: make(
                "acacia.render2d.cs_build_slices",
                "cs_build_slices",
                &[Some(&bgl0), Some(&bgl1_slices)],
            )?,
            bgl0,
            bgl1_table,
            bgl1_slices,
            bgl2_instances,
            bgl2_meta,
        })
    }
}

/// Snapshot of GPU buffers produced by [`SpriteGpuCuller::prepare_and_encode`]
/// for the graphics and motion passes to bind.
#[derive(Clone)]
pub(crate) struct GpuPreparedDrawBuffers {
    /// Holds current `SpriteInstance`s in `0..current_bytes` and previous-frame
    /// transforms in `current_bytes..2 * current_bytes`.
    pub sorted_instances: Buffer,
    pub current_bytes: u64,
    pub indirect_args: Buffer,
    pub bindless_atlas_bg: Option<BindGroup>,
    #[cfg(feature = "lighting-2d")]
    pub bindless_normal_bg: Option<BindGroup>,
}

/// Per-world GPU scratch buffers and cached bind groups for GPU sprite
/// culling, sorting, packing, and bindless drawing.
#[derive(Default)]
pub(crate) struct SpriteGpuCuller {
    device: Option<GpuDeviceId>,
    params_slots: Vec<CachedParamsSlot>,
    pub(crate) params_next_evict: usize,
    counters_buffer: Option<Buffer>,
    sort_entries_buffer: Option<Buffer>,
    sort_passes_buffer: Option<Buffer>,
    sort_offsets: Vec<u32>,
    sort_layout: Option<KeyedSortLayout>,
    sort_bind_group: Option<BindGroup>,
    sorted_instances_buffer: Option<Buffer>,
    sorted_meta_buffer: Option<Buffer>,
    slice_keys_buffer: Option<Buffer>,
    slice_keys_snapshot: acacia_gpu::UploadSnapshot,
    indirect_args_buffer: Option<Buffer>,
    sort_capacity: u32,
    slice_capacity: usize,

    cull_bg1_table: Option<BindGroup>,
    cull_bg1_table_gen: u64,
    cull_bg1_slices: Option<BindGroup>,
    cull_bg2_instances: Option<BindGroup>,
    cull_bg2_meta: Option<BindGroup>,

    bindless_atlas_bg: Option<BindGroup>,
    bindless_atlas_rev: u64,
    bindless_atlas_sort_cap: u32,

    #[cfg(feature = "lighting-2d")]
    bindless_normal_bg: Option<BindGroup>,
    #[cfg(feature = "lighting-2d")]
    bindless_normal_rev: u64,

    polygon_instances: PairedInstanceSliceBuffer,
    masked_instances: InstanceSliceBuffer,
    material_instances: PairedInstanceSliceBuffer,
    mask_instances: InstanceSliceBuffer,

    last_view: PreparedGpuView,
}

/// Thread-safe resource wrapper for [`SpriteGpuCuller`] so render-graph
/// execute closures (which receive `&World`) can encode and bind GPU buffers.
#[derive(Default)]
pub(crate) struct SpriteGpuCullerResource(Mutex<SpriteGpuCuller>);

impl Resource for SpriteGpuCullerResource {}

impl SpriteGpuCullerResource {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, SpriteGpuCuller> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl SpriteGpuCuller {
    pub(crate) fn set_prepared_view(&mut self, view: PreparedGpuView) {
        self.last_view = view;
    }

    pub(crate) fn prepared_view(&self) -> &PreparedGpuView {
        &self.last_view
    }

    /// Ensure the reusable polygon sprite instance vertex buffer holds current
    /// instances in `[0..half_bytes)` and previous-frame instances in
    /// `[half_bytes..2 * half_bytes)`. Static frames perform zero allocations
    /// and zero GPU uploads.
    pub(crate) fn ensure_polygon_instances_buffer(
        &mut self,
        gpu: &GpuDevice,
        draws: &[PreparedPolygonDraw],
    ) -> Result<Option<(Buffer, u64)>, GpuError> {
        if draws.is_empty() {
            return Ok(None);
        }
        if self.device != Some(gpu.id()) {
            *self = Self::default();
            self.device = Some(gpu.id());
        }
        self.polygon_instances.upload_paired(
            gpu,
            "acacia.render2d.polygon_instances",
            draws.iter().map(|d| d.instance),
            draws.iter().map(|d| d.previous),
        )
    }

    pub(crate) fn ensure_material_instances_buffer(
        &mut self,
        gpu: &GpuDevice,
        draws: &[PreparedMaterialSpriteDraw],
        target_srgb_encode: bool,
    ) -> Result<Option<(Buffer, u64)>, GpuError> {
        if draws.is_empty() {
            return Ok(None);
        }
        if self.device != Some(gpu.id()) {
            *self = Self::default();
            self.device = Some(gpu.id());
        }
        self.material_instances.upload_paired(
            gpu,
            "acacia.render2d.material_instances",
            draws.iter().map(|d| {
                let mut instance = d.instance;
                instance.flags_atlas &= !(INSTANCE_ALPHA_STRAIGHT | INSTANCE_TARGET_SRGB_ENCODE);
                if d.alpha_mode == SpriteAlphaEncoding::Straight {
                    instance.flags_atlas |= INSTANCE_ALPHA_STRAIGHT;
                }
                if target_srgb_encode {
                    instance.flags_atlas |= INSTANCE_TARGET_SRGB_ENCODE;
                }
                instance
            }),
            draws.iter().map(|d| d.previous),
        )
    }

    pub(crate) fn ensure_masked_instances_buffer(
        &mut self,
        gpu: &GpuDevice,
        draws: &[PreparedMaskedSpriteDraw],
    ) -> Result<Option<(Buffer, u64)>, GpuError> {
        if draws.is_empty() {
            return Ok(None);
        }
        if self.device != Some(gpu.id()) {
            *self = Self::default();
            self.device = Some(gpu.id());
        }
        self.masked_instances.upload_instances(
            gpu,
            "acacia.render2d.masked_instances",
            draws.iter().map(|d| d.instance),
        )
    }

    pub(crate) fn ensure_mask_instances_buffer(
        &mut self,
        gpu: &GpuDevice,
        draws: &[PreparedSpriteMaskDraw],
    ) -> Result<Option<(Buffer, u64)>, GpuError> {
        if draws.is_empty() {
            return Ok(None);
        }
        if self.device != Some(gpu.id()) {
            *self = Self::default();
            self.device = Some(gpu.id());
        }
        self.mask_instances
            .upload_instances(gpu, "acacia.render2d.mask_instances", draws.iter().map(|d| d.instance))
    }

    /// Ensure buffers exist for `sprite_count` and `slice_count`, upload view
    /// parameters and boundary keys, and encode the GPU cull -> sort -> pack
    /// -> build-slices compute dispatches into `pass`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_and_encode(
        &mut self,
        gpu: &GpuDevice,
        resources: &SpriteRenderResources,
        table_buffer: &Buffer,
        table_generation: u64,
        pass: &mut ComputePass<'_>,
        mut params: SpriteCullParams,
        boundary_keys: &[[u32; 4]],
    ) -> Result<(), GpuError> {
        if self.device != Some(gpu.id()) {
            *self = Self::default();
            self.device = Some(gpu.id());
        }
        let required_sort_cap = next_sort_capacity(params.sprite_count as usize);
        let required_slices = (boundary_keys.len() + 1).max(MIN_SLICE_CAPACITY);
        self.ensure_buffers(gpu, resources, required_sort_cap, required_slices)?;
        self.ensure_cull_bind_groups(gpu, resources, table_buffer, table_generation)?;

        params.sort_capacity = self.sort_capacity;
        params.slice_count = (boundary_keys.len() + 1) as u32;

        let bg0 = self.ensure_params_bg0(gpu, resources, &params)?;

        let slice_keys_buf = self.slice_keys_buffer.as_ref().expect("slice keys buffer allocated");
        if !boundary_keys.is_empty() {
            self.slice_keys_snapshot
                .write_if_changed(gpu, slice_keys_buf, 0, cast_slice(boundary_keys))?;
        }

        let bg1_table = self.cull_bg1_table.as_ref().expect("cull bg1_table built");
        let bg1_slices = self.cull_bg1_slices.as_ref().expect("cull bg1_slices built");
        let bg2_instances = self.cull_bg2_instances.as_ref().expect("cull bg2_instances built");
        let bg2_meta = self.cull_bg2_meta.as_ref().expect("cull bg2_meta built");
        let cull = &resources.cull_pipelines;

        // 1. Clear counters and fill sort entries with SORT_PADDING.
        pass.set_pipeline(&cull.cs_clear);
        pass.set_bind_group(0, &bg0, &[]);
        pass.dispatch_workgroups(compute_workgroups(self.sort_capacity), 1, 1);

        // 2. Cull sprites against layer mask, visibility, atlas readiness, and viewport.
        if params.sprite_count > 0 {
            pass.set_pipeline(&cull.cs_cull);
            pass.set_bind_group(0, &bg0, &[]);
            pass.set_bind_group(1, bg1_table, &[]);
            pass.dispatch_workgroups(compute_workgroups(params.sprite_count), 1, 1);
        }

        // 3. Sort live entries by (layer, order, depth, translucent, atlas, entity).
        if let (Some(sort_bg), Some(sort_layout)) = (self.sort_bind_group.as_ref(), self.sort_layout)
            && !self.sort_offsets.is_empty()
        {
            cull.keyed_sort.encode(pass, sort_bg, sort_layout, &self.sort_offsets);
        }

        // 4. Pack sorted SpriteInstance + previous-frame transforms, and sorted metadata.
        let sort_groups = compute_workgroups(self.sort_capacity);
        pass.set_pipeline(&cull.cs_pack);
        pass.set_bind_group(0, &bg0, &[]);
        pass.set_bind_group(1, bg1_table, &[]);
        pass.set_bind_group(2, bg2_instances, &[]);
        pass.dispatch_workgroups(sort_groups, 1, 1);

        pass.set_pipeline(&cull.cs_pack_meta);
        pass.set_bind_group(0, &bg0, &[]);
        pass.set_bind_group(1, bg1_table, &[]);
        pass.set_bind_group(2, bg2_meta, &[]);
        pass.dispatch_workgroups(sort_groups, 1, 1);

        // 5. Binary-search sorted entries against contributor/WorldUI boundaries.
        pass.set_pipeline(&cull.cs_build_slices);
        pass.set_bind_group(0, &bg0, &[]);
        pass.set_bind_group(1, bg1_slices, &[]);
        pass.dispatch_workgroups(compute_workgroups(params.slice_count), 1, 1);

        Ok(())
    }

    /// Return the current sorted instance buffer (after resizing/pre-allocating
    /// if needed) so `SpriteInstanceBuffer` can expose it to callers and tests.
    pub(crate) fn ensure_sorted_instances_buffer(
        &mut self,
        gpu: &GpuDevice,
        resources: &SpriteRenderResources,
        sprite_count: usize,
    ) -> Result<(Buffer, usize), GpuError> {
        if self.device != Some(gpu.id()) {
            *self = Self::default();
            self.device = Some(gpu.id());
        }
        let required_sort_cap = next_sort_capacity(sprite_count);
        let required_slices = self.slice_capacity.max(MIN_SLICE_CAPACITY);
        self.ensure_buffers(gpu, resources, required_sort_cap, required_slices)?;
        Ok((
            self.sorted_instances_buffer
                .as_ref()
                .expect("sorted instances buffer allocated")
                .clone(),
            self.sort_capacity as usize,
        ))
    }

    /// Return the GPU draw buffers and (re)build cached bindless texture-array
    /// bind groups when atlas/normal metadata revisions changed.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_buffers(
        &mut self,
        gpu: &GpuDevice,
        resources: &SpriteRenderResources,
        textures: &TextureStore,
        atlas_index: &SpriteAtlasIndex,
        normal_index: &SpriteNormalIndex,
        use_bindless: bool,
        lit: bool,
    ) -> Result<Option<GpuPreparedDrawBuffers>, GpuError> {
        let (Some(sorted_instances), Some(indirect_args)) =
            (self.sorted_instances_buffer.clone(), self.indirect_args_buffer.clone())
        else {
            return Ok(None);
        };
        let bindless_atlas_bg = if use_bindless {
            Some(self.ensure_bindless_atlas_bg(gpu, resources, textures, atlas_index)?)
        } else {
            None
        };
        #[cfg(feature = "lighting-2d")]
        let bindless_normal_bg = if use_bindless && lit {
            Some(self.ensure_bindless_normal_bg(gpu, resources, textures, normal_index)?)
        } else {
            None
        };
        #[cfg(not(feature = "lighting-2d"))]
        let _ = (normal_index, lit);
        let current_bytes = (self.sort_capacity as usize * std::mem::size_of::<SpriteInstance>()) as u64;
        Ok(Some(GpuPreparedDrawBuffers {
            sorted_instances,
            current_bytes,
            indirect_args,
            bindless_atlas_bg,
            #[cfg(feature = "lighting-2d")]
            bindless_normal_bg,
        }))
    }

    pub(crate) fn ensure_buffers(
        &mut self,
        gpu: &GpuDevice,
        resources: &SpriteRenderResources,
        required_sort_cap: u32,
        required_slices: usize,
    ) -> Result<(), GpuError> {
        if self.counters_buffer.is_none() {
            self.counters_buffer = Some(gpu.create_buffer(&BufferDescriptor::labeled(
                "acacia.render2d.cull_counters",
                16,
                BufferUsages::STORAGE | BufferUsages::COPY_SRC,
            ))?);
        }

        if required_sort_cap > self.sort_capacity || self.sort_entries_buffer.is_none() {
            let layout = KeyedSortLayout::new(required_sort_cap, SORT_KEY_WORDS);
            let cap = layout.count();
            let sort_entries = gpu.create_buffer(&BufferDescriptor::labeled(
                "acacia.render2d.sort_entries",
                layout.bytes(),
                BufferUsages::STORAGE | BufferUsages::COPY_SRC,
            ))?;
            let (pass_bytes, pass_offsets) =
                build_pass_uniform_buffer(layout, gpu.limits().min_uniform_buffer_offset_alignment);
            let sort_passes = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
                label: Some("acacia.render2d.sort_passes"),
                contents: &pass_bytes,
                usage: BufferUsages::UNIFORM,
            })?;
            let sort_bg = resources.cull_pipelines.keyed_sort.bind_group(
                gpu,
                &sort_passes,
                &sort_entries,
                acacia_rhi::BindGroupLifetime::Persistent,
            )?;

            let inst_bytes = (cap as usize * std::mem::size_of::<SpriteInstance>() * 2) as u64;
            let sorted_instances = gpu.create_buffer(&BufferDescriptor::labeled(
                "acacia.render2d.sorted_instances",
                inst_bytes,
                BufferUsages::VERTEX | BufferUsages::STORAGE | BufferUsages::COPY_SRC,
            ))?;
            let sorted_meta = gpu.create_buffer(&BufferDescriptor::labeled(
                "acacia.render2d.sorted_meta",
                u64::from(cap) * 4,
                BufferUsages::STORAGE,
            ))?;

            self.sort_entries_buffer = Some(sort_entries);
            self.sort_passes_buffer = Some(sort_passes);
            self.sort_offsets = pass_offsets;
            self.sort_layout = Some(layout);
            self.sort_bind_group = Some(sort_bg);
            self.sorted_instances_buffer = Some(sorted_instances);
            self.sorted_meta_buffer = Some(sorted_meta);
            self.sort_capacity = cap;
            self.params_slots.clear();
            self.params_next_evict = 0;
            self.cull_bg2_instances = None;
            self.cull_bg2_meta = None;
            self.bindless_atlas_bg = None;
        }

        if required_slices > self.slice_capacity || self.slice_keys_buffer.is_none() {
            let cap = required_slices.next_power_of_two().max(MIN_SLICE_CAPACITY);
            self.slice_keys_buffer = Some(gpu.create_buffer(&BufferDescriptor::labeled(
                "acacia.render2d.slice_keys",
                (cap * 16) as u64,
                BufferUsages::STORAGE | BufferUsages::COPY_DST,
            ))?);
            self.slice_keys_snapshot.invalidate();
            self.indirect_args_buffer = Some(gpu.create_buffer(&BufferDescriptor::labeled(
                "acacia.render2d.indirect_args",
                (cap * std::mem::size_of::<DrawIndexedIndirectArgs>()) as u64,
                BufferUsages::INDIRECT | BufferUsages::STORAGE | BufferUsages::COPY_SRC,
            ))?);
            self.slice_capacity = cap;
            self.cull_bg1_slices = None;
        }
        Ok(())
    }

    pub(crate) fn ensure_params_bg0(
        &mut self,
        gpu: &GpuDevice,
        resources: &SpriteRenderResources,
        params: &SpriteCullParams,
    ) -> Result<BindGroup, GpuError> {
        let mut raw = [0u8; std::mem::size_of::<SpriteCullParams>()];
        raw.copy_from_slice(bytes_of(params));
        if let Some(slot) = self.params_slots.iter().find(|slot| slot.bytes == raw) {
            return Ok(slot.bg0.clone());
        }
        if self.params_slots.len() < MAX_PARAMS_SLOTS {
            let buffer = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
                label: Some("acacia.render2d.cull_params"),
                contents: &raw,
                usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            })?;
            let bg0 = gpu.create_bind_group(&BindGroupDescriptor {
                label: Some("acacia.render2d.cull_bg0"),
                layout: &resources.cull_pipelines.bgl0,
                lifetime: acacia_rhi::BindGroupLifetime::Persistent,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: self.sort_entries_buffer.as_ref().unwrap().as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: self.counters_buffer.as_ref().unwrap().as_entire_binding(),
                    },
                ],
            })?;
            self.params_slots.push(CachedParamsSlot {
                bytes: raw,
                buffer,
                bg0: bg0.clone(),
            });
            return Ok(bg0);
        }
        let idx = self.params_next_evict % self.params_slots.len();
        self.params_next_evict = (idx + 1) % self.params_slots.len();
        let slot = &mut self.params_slots[idx];
        gpu.write_buffer(&slot.buffer, 0, &raw)?;
        slot.bytes = raw;
        Ok(slot.bg0.clone())
    }

    fn ensure_cull_bind_groups(
        &mut self,
        gpu: &GpuDevice,
        resources: &SpriteRenderResources,
        table_buffer: &Buffer,
        table_generation: u64,
    ) -> Result<(), GpuError> {
        let cull = &resources.cull_pipelines;
        if self.cull_bg1_table.is_none() || self.cull_bg1_table_gen != table_generation {
            self.cull_bg1_table = Some(gpu.create_bind_group(&BindGroupDescriptor {
                label: Some("acacia.render2d.cull_bg1_table"),
                layout: &cull.bgl1_table,
                lifetime: acacia_rhi::BindGroupLifetime::Persistent,
                entries: &[BindGroupEntry {
                    binding: 0,
                    resource: table_buffer.as_entire_binding(),
                }],
            })?);
            self.cull_bg1_table_gen = table_generation;
        }
        if self.cull_bg1_slices.is_none() {
            self.cull_bg1_slices = Some(gpu.create_bind_group(&BindGroupDescriptor {
                label: Some("acacia.render2d.cull_bg1_slices"),
                layout: &cull.bgl1_slices,
                lifetime: acacia_rhi::BindGroupLifetime::Persistent,
                entries: &[
                    BindGroupEntry {
                        binding: 1,
                        resource: self.slice_keys_buffer.as_ref().unwrap().as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: self.indirect_args_buffer.as_ref().unwrap().as_entire_binding(),
                    },
                ],
            })?);
        }
        if self.cull_bg2_instances.is_none() {
            self.cull_bg2_instances = Some(gpu.create_bind_group(&BindGroupDescriptor {
                label: Some("acacia.render2d.cull_bg2_instances"),
                layout: &cull.bgl2_instances,
                lifetime: acacia_rhi::BindGroupLifetime::Persistent,
                entries: &[BindGroupEntry {
                    binding: 0,
                    resource: self.sorted_instances_buffer.as_ref().unwrap().as_entire_binding(),
                }],
            })?);
        }
        if self.cull_bg2_meta.is_none() {
            self.cull_bg2_meta = Some(gpu.create_bind_group(&BindGroupDescriptor {
                label: Some("acacia.render2d.cull_bg2_meta"),
                layout: &cull.bgl2_meta,
                lifetime: acacia_rhi::BindGroupLifetime::Persistent,
                entries: &[BindGroupEntry {
                    binding: 1,
                    resource: self.sorted_meta_buffer.as_ref().unwrap().as_entire_binding(),
                }],
            })?);
        }
        Ok(())
    }

    fn ensure_bindless_atlas_bg(
        &mut self,
        gpu: &GpuDevice,
        resources: &SpriteRenderResources,
        textures: &TextureStore,
        atlas_index: &SpriteAtlasIndex,
    ) -> Result<BindGroup, GpuError> {
        let rev = atlas_index.metadata_revision();
        if let Some(bg) = &self.bindless_atlas_bg
            && self.bindless_atlas_rev == rev
            && self.bindless_atlas_sort_cap == self.sort_capacity
        {
            return Ok(bg.clone());
        }
        let layout = resources
            .bindless_atlas_bgl
            .as_ref()
            .expect("bindless atlas layout present when use_bindless is true");
        let cap = resources.bindless_atlas_capacity as usize;
        let fallback_view = textures
            .view(resources.fallback_atlas_texture)
            .expect("fallback atlas texture present in TextureStore");
        let mut views: Vec<&TextureView> = Vec::with_capacity(cap);
        for slot in 0..cap {
            let view = atlas_index
                .entries()
                .get(slot)
                .filter(|entry| entry.texture != GpuTextureId::PLACEHOLDER)
                .and_then(|entry| textures.view(entry.texture).ok())
                .unwrap_or(fallback_view);
            views.push(view);
        }
        let bg = gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("acacia.render2d.bindless_atlas_bg"),
            layout,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureViewArray(&views),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&resources.nearest_sampler),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(&resources.linear_sampler),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: self.sorted_meta_buffer.as_ref().unwrap().as_entire_binding(),
                },
            ],
        })?;
        self.bindless_atlas_bg = Some(bg.clone());
        self.bindless_atlas_rev = rev;
        self.bindless_atlas_sort_cap = self.sort_capacity;
        Ok(bg)
    }

    #[cfg(feature = "lighting-2d")]
    fn ensure_bindless_normal_bg(
        &mut self,
        gpu: &GpuDevice,
        resources: &SpriteRenderResources,
        textures: &TextureStore,
        normal_index: &SpriteNormalIndex,
    ) -> Result<BindGroup, GpuError> {
        let rev = normal_index.metadata_revision();
        if let Some(bg) = &self.bindless_normal_bg
            && self.bindless_normal_rev == rev
        {
            return Ok(bg.clone());
        }
        let layout = resources
            .bindless_normal_bgl
            .as_ref()
            .expect("bindless normal layout present when lit bindless is active");
        let cap = resources.bindless_normal_capacity as usize;
        let default_view = textures
            .view(resources.default_normal_texture)
            .expect("default normal texture present in TextureStore");
        let mut views: Vec<&TextureView> = Vec::with_capacity(cap);
        for slot in 0..cap {
            let view = normal_index
                .textures()
                .get(slot)
                .filter(|&&tex| tex != GpuTextureId::PLACEHOLDER)
                .and_then(|&tex| textures.view(tex).ok())
                .unwrap_or(default_view);
            views.push(view);
        }
        let bg = gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("acacia.render2d.bindless_normal_bg"),
            layout,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureViewArray(&views),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&resources.nearest_sampler),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(&resources.linear_sampler),
                },
            ],
        })?;
        self.bindless_normal_bg = Some(bg.clone());
        self.bindless_normal_rev = rev;
        Ok(bg)
    }
}

#[cfg(test)]
#[path = "tests/gpu_cull/mod.rs"]
mod tests;
