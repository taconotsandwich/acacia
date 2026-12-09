use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::{AssetId, Entity, MaterialPipelineKind};
use acacia_ecs::Resource;
use acacia_gpu::{
    BindGroupStore, BufferStore, FrameUploadBatch, GpuBindGroupId, GpuBindGroupLayoutId, GpuBufferId, GpuDevice,
    GpuRenderPipelineId, GpuSamplerId, GpuTextureId, RuntimeTexture, SamplerCache, Tex2DRegistry, TextureStore,
};
use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_render3d::gpu_mesh::GpuMesh;
use acacia_render3d::{
    DrawIndexedIndirectArgs, IndirectDrawBuffer, InstanceBuffer, InstanceData, InstanceRange, MaterialId,
    MultiBatchCull,
};
use acacia_rhi::Handle as GpuHandle;
use glam::{Mat4, Vec3};

use crate::material::{AlphaMode, Material, MaterialGpuSignature, MaterialPassMask, MaterialStore};
use crate::sort_key::SortKey;
use acacia_render::material::MaterialPassPhase;

mod lists;
mod material_bind_groups;
mod material_texture_upload;
mod model_bind_groups;

pub use lists::{BindlessDraw, DrawLists, GpuDrivenDraw, MultiBatchDraw};
pub use material_bind_groups::{DefaultMaterialBindGroups, MaterialBindGroupStore};
pub use material_texture_upload::upload_image_texture;
pub use model_bind_groups::{
    ModelBindGroupStore, ModelBindGroupUpdateResources, create_model_bind_group, create_model_bind_group_layout,
};

/// A single draw command.
pub struct DrawCommand {
    pub entity_index: u32,
    pub material_id: MaterialId,
    pub gpu_mesh: GpuMesh,
    pub vertex_buffer_override: Option<GpuBufferId>,
    pub model_matrix: Mat4,
    pub bounds_center: Vec3,
    pub bounds_radius: f32,
    pub material_bind_groups: MaterialPassBindGroups,
    pub model_bind_group: GpuBindGroupId,
    /// Previous deformed vertices for this frame, when the geometry moved.
    pub previous_vertex_buffer: Option<GpuBufferId>,
    /// True when the entity's model matrix or deformation changed this frame.
    pub moving: bool,
    pub alpha_mode: AlphaMode,
    pub pipeline_kind: MaterialPipelineKind,
    pub material_passes: MaterialPassMask,
    pub casts_shadows: bool,
    pub indirect_args_offset: Option<u64>,
    pub sort_key: SortKey,
    /// True when this entity is in an LOD crossfade transition this frame
    /// (its `LodCrossfade` component is non-zero). When set, the draw loop
    /// selects the `LOD_CROSSFADE`-enabled pipeline variant so the shader can
    /// apply the dither pattern.
    pub crossfade: bool,
    /// True when the material is double-sided (`Material::double_sided`). When
    /// set, the draw loop selects the cull-disabled pipeline variant so back
    /// faces are rasterized and the shader flips their shading normal.
    pub double_sided: bool,
    /// Range in a resident static instance buffer, or a single model draw.
    pub instances: Option<InstanceRange>,
    /// Signed LOD dither factor this draw writes to its instance row. While
    /// an entity crossfades, its current level draws with the `LodCrossfade`
    /// factor and its next coarser level with the negated factor, so the two
    /// dither complementary pixels; every other draw has `0.0`.
    pub(crate) lod_fade: f32,
    /// This draw's row of the frame instance buffer, numbered when
    /// [`DrawLists`] rebuilds the buffer. A static draw reads its `instances`
    /// range instead.
    pub(crate) instance_row: u32,
}

pub struct AuthoredDrawCommand {
    pub entity_index: u32,
    pub material_id: MaterialId,
    pub gpu_mesh: GpuMesh,
    pub vertex_buffer_override: Option<GpuBufferId>,
    pub model_matrix: Mat4,
    pub bounds_center: Vec3,
    pub bounds_radius: f32,
    pub material_bind_group: GpuBindGroupId,
    pub model_bind_group: GpuBindGroupId,
    pub pipelines: Arc<[GpuRenderPipelineId]>,
    pub phase: MaterialPassPhase,
    pub indirect_args_offset: Option<u64>,
    pub sort_key: SortKey,
    pub crossfade: bool,
}

impl AuthoredDrawCommand {
    pub fn vertex_buffer(&self) -> GpuBufferId {
        self.vertex_buffer_override.unwrap_or(self.gpu_mesh.vertex_buffer)
    }
}

impl DrawCommand {
    /// The instances this draw reads: its static batch range, or its own row
    /// of the frame instance buffer.
    pub fn instance_range(&self) -> std::ops::Range<u32> {
        self.instances
            .map_or(self.instance_row..self.instance_row + 1, |range| {
                range.first..range.end()
            })
    }

    pub fn vertex_buffer(&self) -> GpuBufferId {
        self.vertex_buffer_override.unwrap_or(self.gpu_mesh.vertex_buffer)
    }

    pub fn material_bind_group_for(&self, pass: MaterialPassMask) -> Option<GpuBindGroupId> {
        self.material_bind_groups.for_pass(pass)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MaterialPassBindGroups {
    pub depth: Option<GpuBindGroupId>,
    pub gbuffer: Option<GpuBindGroupId>,
    pub forward: Option<GpuBindGroupId>,
    pub forward_pbr: Option<GpuBindGroupId>,
    pub forward_transmissive: Option<GpuBindGroupId>,
    pub shadow: Option<GpuBindGroupId>,
    pub transparent: Option<GpuBindGroupId>,
}

impl MaterialPassBindGroups {
    pub fn for_passes(passes: MaterialPassMask, bind_group: GpuBindGroupId) -> Self {
        Self {
            depth: passes.contains(MaterialPassMask::DEPTH).then_some(bind_group),
            gbuffer: passes.contains(MaterialPassMask::GBUFFER).then_some(bind_group),
            forward: passes.contains(MaterialPassMask::FORWARD).then_some(bind_group),
            forward_pbr: passes.contains(MaterialPassMask::FORWARD_PBR).then_some(bind_group),
            forward_transmissive: passes
                .contains(MaterialPassMask::FORWARD_TRANSMISSIVE)
                .then_some(bind_group),
            shadow: passes.contains(MaterialPassMask::SHADOW).then_some(bind_group),
            transparent: passes.contains(MaterialPassMask::TRANSPARENT).then_some(bind_group),
        }
    }

    pub fn for_pass(self, pass: MaterialPassMask) -> Option<GpuBindGroupId> {
        if pass == MaterialPassMask::DEPTH {
            return self.depth;
        }
        if pass == MaterialPassMask::GBUFFER {
            return self.gbuffer;
        }
        if pass == MaterialPassMask::FORWARD {
            return self.forward;
        }
        if pass == MaterialPassMask::FORWARD_PBR {
            return self.forward_pbr;
        }
        if pass == MaterialPassMask::FORWARD_TRANSMISSIVE {
            return self.forward_transmissive;
        }
        if pass == MaterialPassMask::SHADOW {
            return self.shadow;
        }
        if pass == MaterialPassMask::TRANSPARENT {
            return self.transparent;
        }
        None
    }
}
