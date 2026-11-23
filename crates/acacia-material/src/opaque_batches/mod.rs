//! Unified GPU batch builder, visibility compaction, transparent cull/sort
//! planning, and indirect draw execution.

use std::ops::Range;
use std::sync::Arc;

use acacia_ecs::Resource;
use acacia_gpu::{GpuBindGroupId, GpuBufferId, GpuRenderPipelineId};
use acacia_render3d::DrawIndexedIndirectArgs;
use glam::Vec3;

use acacia_core::AlphaMode;

use crate::draw::DrawShader;

pub mod builder;
pub mod compact;
pub mod draw;
pub(crate) mod hiz_cull;
pub(crate) mod hiz_history;
pub(crate) mod transparent;

pub(crate) use builder::{build_gpu_culled_batches, build_opaque_batches};
pub use compact::AcaciaOpaqueCompactionFeature;

/// Transient graph buffer holding compacted [`DrawIndexedIndirectArgs`] records.
pub(crate) const OPAQUE_INDIRECT_ARGS_BUFFER: &str = "opaque_indirect_args";

/// Transient graph buffer holding compacted [`acacia_render3d::InstanceData`] rows.
pub(crate) const OPAQUE_COMPACTED_INSTANCES_BUFFER: &str = "opaque_compacted_instances";

/// Transient graph buffer holding phase-1 HiZ-filtered compaction input words.
pub(crate) const OPAQUE_HIZ_PHASE1_INPUT_BUFFER: &str = "opaque_hiz_phase1_input";

/// Transient graph buffer holding `[rejected_count, batch_offsets..., rejected_items...]` for phase 2.
pub(crate) const OPAQUE_HIZ_PHASE2_INPUT_BUFFER: &str = "opaque_hiz_phase2_input";

/// Transient graph buffer holding phase-2 HiZ-filtered rejected items before compaction.
pub(crate) const OPAQUE_HIZ_PHASE2_FILTERED_BUFFER: &str = "opaque_hiz_phase2_filtered";

/// Transient graph buffer holding phase-2 recovered [`DrawIndexedIndirectArgs`] records.
pub(crate) const OPAQUE_PHASE2_INDIRECT_ARGS_BUFFER: &str = "opaque_phase2_indirect_args";

/// Transient graph buffer holding phase-2 recovered [`acacia_render3d::InstanceData`] rows.
pub(crate) const OPAQUE_PHASE2_COMPACTED_INSTANCES_BUFFER: &str = "opaque_phase2_compacted_instances";

/// Sentinel encoded in `visibility_index` for entries that bypass per-entity bitset lookup.
pub const ALWAYS_VISIBLE_SENTINEL: u32 = u32::MAX;

/// Sentinel encoded in `gi_override` to keep the table slot's baked GI row unchanged.
pub const KEEP_GI_SENTINEL: u32 = u32::MAX;

/// Alpha pipeline family shared by Lit, Unlit, and Stylized opaque batches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AlphaVariant {
    Opaque,
    Cutoff,
    Blend,
}

impl From<AlphaMode> for AlphaVariant {
    fn from(mode: AlphaMode) -> Self {
        match mode {
            AlphaMode::Opaque => Self::Opaque,
            AlphaMode::Cutoff(_) => Self::Cutoff,
            AlphaMode::Blend => Self::Blend,
        }
    }
}

/// Render pass bucket partitioning the main view's opaque draw workload.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(usize)]
pub enum OpaqueBucket {
    GBuffer = 0,
    ForwardPbr = 1,
    ForwardTransmissive = 2,
    Unlit = 3,
    Lit = 4,
    Stylized = 5,
    AuthoredOpaque = 6,
}

impl OpaqueBucket {
    pub const COUNT: usize = 7;

    pub const fn index(self) -> usize {
        self as usize
    }
}

/// Pipeline identity key carried by one batch or multi-draw run.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum BatchPipelineSpec {
    Pbr {
        crossfade: bool,
        double_sided: bool,
        shader: DrawShader,
    },
    Unlit {
        alpha: AlphaVariant,
        double_sided: bool,
        shader: DrawShader,
    },
    Lit {
        alpha: AlphaVariant,
        crossfade: bool,
    },
    Stylized {
        alpha: AlphaVariant,
        crossfade: bool,
    },
    ShaderGraph {
        pipeline: GpuRenderPipelineId,
        double_sided: bool,
    },
    Authored {
        pipelines: Arc<[GpuRenderPipelineId]>,
    },
}

impl BatchPipelineSpec {
    pub fn double_sided(&self) -> bool {
        match self {
            Self::ShaderGraph { double_sided, .. }
            | Self::Pbr { double_sided, .. }
            | Self::Unlit { double_sided, .. } => *double_sided,
            Self::Lit { .. } | Self::Stylized { .. } | Self::Authored { .. } => false,
        }
    }

    fn sort_tag(&self) -> (u8, u8, u8) {
        match self {
            Self::Pbr {
                crossfade,
                double_sided,
                ..
            } => (0, u8::from(*crossfade), u8::from(*double_sided)),
            Self::Unlit {
                alpha, double_sided, ..
            } => (1, *alpha as u8, u8::from(*double_sided)),
            Self::Lit { alpha, crossfade } => (2, *alpha as u8, u8::from(*crossfade)),
            Self::Stylized { alpha, crossfade } => (3, *alpha as u8, u8::from(*crossfade)),
            Self::ShaderGraph { double_sided, .. } => (5, u8::from(*double_sided), 0),
            Self::Authored { .. } => (4, 0, 0),
        }
    }
}

impl Ord for BatchPipelineSpec {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let ord = self.sort_tag().cmp(&other.sort_tag());
        if ord != std::cmp::Ordering::Equal {
            return ord;
        }
        match (self, other) {
            (Self::ShaderGraph { pipeline: a, .. }, Self::ShaderGraph { pipeline: b, .. }) => a.value().cmp(&b.value()),
            (Self::Authored { pipelines: a }, Self::Authored { pipelines: b }) => {
                a.iter().map(|h| h.value()).cmp(b.iter().map(|h| h.value()))
            }
            (Self::Pbr { shader: a, .. }, Self::Pbr { shader: b, .. })
            | (Self::Unlit { shader: a, .. }, Self::Unlit { shader: b, .. }) => a.cmp(b),
            _ => std::cmp::Ordering::Equal,
        }
    }
}

impl PartialOrd for BatchPipelineSpec {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Geometry batch sharing one pipeline state, material bind group, and mesh span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpaqueBatch {
    pub bucket: OpaqueBucket,
    pub pipeline: BatchPipelineSpec,
    pub deformed: bool,
    pub material_bind_group: GpuBindGroupId,
    pub vertex_buffer: GpuBufferId,
    pub index_buffer: GpuBufferId,
    pub first_index: u32,
    pub base_vertex: i32,
    pub index_count: u32,
    pub compact_offset: u32,
    pub max_instances: u32,
}

/// Contiguous sequence of batches sharing pipeline, material, and GPU buffer bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrawRun {
    pub bucket: OpaqueBucket,
    pub pipeline: BatchPipelineSpec,
    pub deformed: bool,
    pub material_bind_group: GpuBindGroupId,
    pub vertex_buffer: GpuBufferId,
    pub index_buffer: GpuBufferId,
    pub first_batch: u32,
    pub batch_count: u32,
}

/// How GPU compaction filters candidate instances for the active view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CompactCullMode {
    /// Main view: filter by `VisibilityBitset3D` words packed at the head of `compact_input`.
    VisibilityBitset,
    /// Extra cameras and probe captures: filter by frustum planes and `culling_mask`.
    FrustumAndLayer {
        frustum_planes: [[f32; 4]; 6],
        culling_mask: u32,
    },
}

/// Planned view batches and GPU compaction/culling inputs for the active frame.
pub struct OpaqueBatches {
    batches: Vec<OpaqueBatch>,
    runs: Vec<DrawRun>,
    bucket_runs: [Range<usize>; OpaqueBucket::COUNT],
    transparent: Option<Arc<transparent::TransparentPlan>>,
    view_camera_position: Option<Vec3>,
    planned_for_view: bool,
    indirect_templates: Vec<DrawIndexedIndirectArgs>,
    compact_input_words: Vec<u32>,
    cull_mode: CompactCullMode,
    item_count: u32,
    visibility_word_count: u32,
    items_word_offset: u32,
    total_compacted_slots: u32,
    supports_indirect_first_instance: bool,
}

impl Resource for OpaqueBatches {}

impl OpaqueBatches {
    pub fn empty() -> Self {
        Self {
            batches: Vec::new(),
            runs: Vec::new(),
            bucket_runs: std::array::from_fn(|_| 0..0),
            transparent: None,
            view_camera_position: None,
            planned_for_view: false,
            indirect_templates: Vec::new(),
            compact_input_words: Vec::new(),
            cull_mode: CompactCullMode::VisibilityBitset,
            item_count: 0,
            visibility_word_count: 0,
            items_word_offset: 0,
            total_compacted_slots: 0,
            supports_indirect_first_instance: true,
        }
    }

    pub fn clear(&mut self) {
        self.batches.clear();
        self.runs.clear();
        self.bucket_runs = std::array::from_fn(|_| 0..0);
        self.transparent = None;
        self.view_camera_position = None;
        self.planned_for_view = false;
        self.indirect_templates.clear();
        self.compact_input_words.clear();
        self.cull_mode = CompactCullMode::VisibilityBitset;
        self.item_count = 0;
        self.visibility_word_count = 0;
        self.items_word_offset = 0;
        self.total_compacted_slots = 0;
    }

    pub fn is_empty(&self) -> bool {
        self.item_count == 0 || self.indirect_templates.is_empty()
    }

    pub fn cull_mode(&self) -> CompactCullMode {
        self.cull_mode
    }

    pub fn is_frustum_culled(&self) -> bool {
        matches!(self.cull_mode, CompactCullMode::FrustumAndLayer { .. })
    }

    pub fn batches(&self) -> &[OpaqueBatch] {
        &self.batches
    }

    pub(crate) fn transparent_plan(&self) -> Option<&Arc<transparent::TransparentPlan>> {
        self.transparent.as_ref()
    }

    pub(crate) fn view_camera_position(&self) -> Option<Vec3> {
        self.view_camera_position
    }

    pub(crate) fn is_planned(&self) -> bool {
        self.planned_for_view
    }

    pub(crate) fn with_view_transparent(
        mut self,
        transparent: Option<transparent::TransparentPlan>,
        view_camera_position: Option<Vec3>,
    ) -> Self {
        self.transparent = transparent.map(Arc::new);
        self.view_camera_position = view_camera_position;
        self.planned_for_view = true;
        self
    }

    pub fn runs_for(&self, bucket: OpaqueBucket) -> &[DrawRun] {
        let range = self.bucket_runs[bucket.index()].clone();
        &self.runs[range]
    }

    pub fn has_bucket(&self, bucket: OpaqueBucket) -> bool {
        !self.runs_for(bucket).is_empty()
    }

    pub fn indirect_templates(&self) -> &[DrawIndexedIndirectArgs] {
        &self.indirect_templates
    }

    pub fn compact_input_words(&self) -> &[u32] {
        &self.compact_input_words
    }

    pub fn item_count(&self) -> u32 {
        self.item_count
    }

    pub fn visibility_word_count(&self) -> u32 {
        self.visibility_word_count
    }

    pub fn items_word_offset(&self) -> u32 {
        self.items_word_offset
    }

    pub fn total_compacted_slots(&self) -> u32 {
        self.total_compacted_slots
    }

    pub fn supports_indirect_first_instance(&self) -> bool {
        self.supports_indirect_first_instance
    }
}

impl Default for OpaqueBatches {
    fn default() -> Self {
        Self::empty()
    }
}

#[cfg(test)]
#[path = "../tests/opaque_batches/mod.rs"]
mod tests;
