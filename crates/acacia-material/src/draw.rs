use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::{AssetId, Entity};
use acacia_ecs::Resource;
use acacia_gpu::{
    BindGroupEntry, BindGroupHandle, BindGroupLayoutHandle, BindGroupStore, BufferHandle,
    BufferStore, FrameUploadBatch, GpuDevice, Handle as GpuHandle, RenderPipelineHandle,
    RuntimeTexture, SamplerCache, SamplerHandle, Tex2DRegistry, TextureHandle, TextureStore,
};
use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_render3d::gpu_mesh::GpuMesh;
use acacia_render3d::{
    DrawIndexedIndirectArgs, IndirectDrawBuffer, InstanceBuffer, InstanceData, InstanceRange,
    MaterialId,
};
use glam::{Mat4, Vec3};

use crate::material::{
    AlphaMode, Material, MaterialGpuSignature, MaterialPassMask, MaterialPipelineKind,
    MaterialStore,
};
use crate::sort_key::SortKey;
use crate::MaterialPassPhase;

mod lists;
mod material_bind_groups;
mod material_texture_upload;
mod model_bind_groups;

pub use lists::{BindlessDraw, DrawLists, GpuDrivenDraw, MultiBatchDraw};
pub use material_bind_groups::{DefaultMaterialBindGroups, MaterialBindGroupStore};
pub(crate) use material_texture_upload::image_wgpu_format;
pub use material_texture_upload::{upload_image_texture, UploadColorSpace};
pub use model_bind_groups::{
    create_model_bind_group, create_model_bind_group_layout, ModelBindGroupStore,
    ModelBindGroupUpdateResources,
};

/// A single draw command.
pub struct DrawCommand {
    pub entity_index: u32,
    pub material_id: MaterialId,
    pub gpu_mesh: GpuMesh,
    pub vertex_buffer_override: Option<BufferHandle>,
    pub model_matrix: Mat4,
    pub bounds_center: Vec3,
    pub bounds_radius: f32,
    pub material_bind_groups: MaterialPassBindGroups,
    pub model_bind_group: BindGroupHandle,
    /// Previous deformed vertices for this frame, when the geometry moved.
    pub previous_vertex_buffer: Option<BufferHandle>,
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
}

pub struct AuthoredDrawCommand {
    pub entity_index: u32,
    pub material_id: MaterialId,
    pub gpu_mesh: GpuMesh,
    pub vertex_buffer_override: Option<BufferHandle>,
    pub model_matrix: Mat4,
    pub bounds_center: Vec3,
    pub bounds_radius: f32,
    pub material_bind_group: BindGroupHandle,
    pub model_bind_group: BindGroupHandle,
    pub pipelines: Arc<[RenderPipelineHandle]>,
    pub phase: MaterialPassPhase,
    pub indirect_args_offset: Option<u64>,
    pub sort_key: SortKey,
    pub crossfade: bool,
}

impl AuthoredDrawCommand {
    pub fn vertex_buffer(&self) -> BufferHandle {
        self.vertex_buffer_override
            .unwrap_or(self.gpu_mesh.vertex_buffer)
    }
}

impl DrawCommand {
    pub fn instance_range(&self) -> std::ops::Range<u32> {
        self.instances
            .map_or(0..1, |range| range.first..range.end())
    }

    pub fn vertex_buffer(&self) -> BufferHandle {
        self.vertex_buffer_override
            .unwrap_or(self.gpu_mesh.vertex_buffer)
    }

    pub fn material_bind_group_for(&self, pass: MaterialPassMask) -> Option<BindGroupHandle> {
        self.material_bind_groups.for_pass(pass)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MaterialPassBindGroups {
    pub depth: Option<BindGroupHandle>,
    pub gbuffer: Option<BindGroupHandle>,
    pub forward: Option<BindGroupHandle>,
    pub forward_pbr: Option<BindGroupHandle>,
    pub forward_transmissive: Option<BindGroupHandle>,
    pub shadow: Option<BindGroupHandle>,
    pub transparent: Option<BindGroupHandle>,
}

impl MaterialPassBindGroups {
    pub fn for_passes(passes: MaterialPassMask, bind_group: BindGroupHandle) -> Self {
        Self {
            depth: passes
                .contains(MaterialPassMask::DEPTH)
                .then_some(bind_group),
            gbuffer: passes
                .contains(MaterialPassMask::GBUFFER)
                .then_some(bind_group),
            forward: passes
                .contains(MaterialPassMask::FORWARD)
                .then_some(bind_group),
            forward_pbr: passes
                .contains(MaterialPassMask::FORWARD_PBR)
                .then_some(bind_group),
            forward_transmissive: passes
                .contains(MaterialPassMask::FORWARD_TRANSMISSIVE)
                .then_some(bind_group),
            shadow: passes
                .contains(MaterialPassMask::SHADOW)
                .then_some(bind_group),
            transparent: passes
                .contains(MaterialPassMask::TRANSPARENT)
                .then_some(bind_group),
        }
    }

    pub fn for_pass(self, pass: MaterialPassMask) -> Option<BindGroupHandle> {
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
