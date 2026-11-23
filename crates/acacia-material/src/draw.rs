use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::{AssetId, Entity, MaterialPipelineKind};
use acacia_ecs::Resource;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuBindGroupId, GpuBindGroupLayoutId, GpuBufferId, GpuDevice, GpuRenderPipelineId,
    GpuSamplerId, GpuTextureId, SamplerCache, TextureStore,
};
use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_render3d::gpu_mesh::GpuMesh;
use acacia_render3d::{InstanceRange, InstanceTable, MaterialId};
use glam::{Mat4, Vec3};

use crate::material::{Material, MaterialGpuSignature, MaterialPassMask, MaterialStore};
use crate::sort_key::SortKey;
use acacia_core::AlphaMode;
use acacia_render::material::MaterialPassTag;

mod lists;
mod material_bind_groups;
mod material_texture_upload;

pub use lists::DrawLists;
pub(crate) use material_bind_groups::{
    AuthoredObjectValues, ObjectMaterialStore, TextureUsers, prepare_object_materials,
};
pub use material_bind_groups::{DefaultMaterialBindGroups, MaterialBindGroupStore};
pub use material_texture_upload::upload_image_texture;

/// The program family a draw's passes request their variants from: the
/// built-in one of its pipeline kind, or an authored surface's packaged
/// program, resolved once per frame for the material shader.
#[derive(Clone, Default)]
pub enum DrawShader {
    #[default]
    Builtin,
    Pbr(Arc<crate::pbr::PbrProgramPipelines>),
    Unlit(Arc<crate::unlit::UnlitProgramPipelines>),
}

impl std::fmt::Debug for DrawShader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Builtin => "Builtin",
            Self::Pbr(_) => "Pbr",
            Self::Unlit(_) => "Unlit",
        })
    }
}

impl DrawShader {
    /// What tells two programs apart. Built-in draws sort first, then
    /// authored programs by material layout.
    fn identity(&self) -> (u8, u64, usize) {
        match self {
            Self::Builtin => (0, 0, 0),
            Self::Pbr(program) => (1, program.material_bg_layout.value(), Arc::as_ptr(program) as usize),
            Self::Unlit(program) => (2, program.material_bg_layout.value(), Arc::as_ptr(program) as usize),
        }
    }
}

impl PartialEq for DrawShader {
    fn eq(&self, other: &Self) -> bool {
        self.identity() == other.identity()
    }
}

impl Eq for DrawShader {}

impl std::hash::Hash for DrawShader {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.identity().hash(state);
    }
}

impl Ord for DrawShader {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.identity().cmp(&other.identity())
    }
}

impl PartialOrd for DrawShader {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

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
    /// The entity's record in the [`InstanceTable`](acacia_render3d::InstanceTable).
    pub slot: u32,
    /// Previous deformed vertices for this frame, when the geometry moved.
    pub previous_vertex_buffer: Option<GpuBufferId>,
    /// True when the entity's model matrix or deformation changed this frame.
    pub moving: bool,
    pub alpha_mode: AlphaMode,
    pub pipeline_kind: MaterialPipelineKind,
    pub shader: DrawShader,
    pub pipeline_override: Option<GpuRenderPipelineId>,
    pub material_passes: MaterialPassMask,
    pub shadow_casting_mode: acacia_core::ShadowCastingMode,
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
    /// A static batch's range in the instance table, drawn instead of `slot`.
    pub instances: Option<InstanceRange>,
    /// Signed LOD dither factor recorded on the draw's table slot, kept for
    /// unit tests that call draw emission without an `InstanceTable`.
    #[cfg(test)]
    pub(crate) lod_fade: f32,
}

pub struct AuthoredDrawCommand {
    pub entity: Entity,
    pub material_id: MaterialId,
    pub gpu_mesh: GpuMesh,
    pub vertex_buffer_override: Option<GpuBufferId>,
    pub model_matrix: Mat4,
    pub bounds_center: Vec3,
    pub bounds_radius: f32,
    pub material_bind_group: GpuBindGroupId,
    /// The entity's record in the [`InstanceTable`](acacia_render3d::InstanceTable).
    pub slot: u32,
    pub pipelines: Arc<[GpuRenderPipelineId]>,
    pub tag: MaterialPassTag,
    pub sort_key: SortKey,
    pub crossfade: bool,
    /// A static batch's range in the instance table, drawn instead of `slot`.
    pub instances: Option<InstanceRange>,
}

impl AuthoredDrawCommand {
    pub fn vertex_buffer(&self) -> GpuBufferId {
        self.vertex_buffer_override.unwrap_or(self.gpu_mesh.vertex_buffer)
    }

    pub fn instance_range(&self) -> std::ops::Range<u32> {
        self.instances
            .map_or(self.slot..self.slot + 1, |range| range.first..range.end())
    }
}

impl DrawCommand {
    /// The instance table records this command draws.
    pub fn instance_range(&self) -> std::ops::Range<u32> {
        self.instances
            .map_or(self.slot..self.slot + 1, |range| range.first..range.end())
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
