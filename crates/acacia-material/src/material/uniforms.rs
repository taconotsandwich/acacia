use acacia_gpu::{
    BindGroupStore, BufferStore, GpuBindGroupId, GpuBindGroupLayoutId, GpuBufferId, GpuDevice, SamplerCache,
    TextureStore,
};

use super::MaterialTextureBindings;
use crate::lit::{LitMaterial, LitMaterialUniforms};
use crate::pbr::{PbrMaterial, PbrMaterialUniforms};
use crate::stylized::{StylizedMaterial, StylizedMaterialUniforms};
use crate::unlit::{UnlitMaterial, UnlitMaterialUniforms};

/// A built-in material's group-3 uniform block, packed for one set of
/// resolved textures. Packing is apart from creating the buffer, so the same
/// bytes can fill a new buffer or replace a buffer's contents in place.
#[derive(Clone, Copy)]
pub enum MaterialUniforms {
    Unlit(UnlitMaterialUniforms),
    Lit(LitMaterialUniforms),
    Pbr(PbrMaterialUniforms),
    Stylized(StylizedMaterialUniforms),
}

impl MaterialUniforms {
    /// The block as its uniform buffer holds it.
    pub fn bytes(&self) -> &[u8] {
        match self {
            Self::Unlit(uniforms) => bytemuck::bytes_of(uniforms),
            Self::Lit(uniforms) => bytemuck::bytes_of(uniforms),
            Self::Pbr(uniforms) => bytemuck::bytes_of(uniforms),
            Self::Stylized(uniforms) => bytemuck::bytes_of(uniforms),
        }
    }

    /// Create a uniform buffer holding the block and the group-3 bind group
    /// that binds it with `texture_bindings`, in the kind's layout.
    ///
    /// # Panics
    ///
    /// When a PBR or stylized block meets texture bindings of another kind.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn create_bind_group(
        &self,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: GpuBindGroupLayoutId,
        texture_bindings: MaterialTextureBindings,
    ) -> (GpuBufferId, GpuBindGroupId) {
        let base = texture_bindings.base();
        match (self, texture_bindings) {
            (Self::Unlit(uniforms), _) => UnlitMaterial::create_bind_group_raw(
                gpu,
                buffers,
                bind_groups,
                textures,
                samplers,
                layout,
                uniforms,
                base.texture,
                base.sampler,
            ),
            (Self::Lit(uniforms), _) => LitMaterial::create_bind_group_raw(
                gpu,
                buffers,
                bind_groups,
                textures,
                samplers,
                layout,
                uniforms,
                base.texture,
                base.sampler,
            ),
            (Self::Pbr(uniforms), MaterialTextureBindings::Pbr(bindings)) => PbrMaterial::create_bind_group_raw_full(
                gpu,
                buffers,
                bind_groups,
                textures,
                samplers,
                layout,
                uniforms,
                bindings.base.texture,
                bindings.sampler_handles(),
                Some(bindings.normal.texture),
                Some(bindings.emissive.texture),
                Some(bindings.metallic_roughness.texture),
                Some(bindings.clearcoat.texture),
                Some(bindings.clearcoat_normal.texture),
                Some(bindings.sheen_color.texture),
                Some(bindings.specular.texture),
                Some(bindings.transmission.texture),
                Some(bindings.anisotropy.texture),
            ),
            (Self::Stylized(uniforms), MaterialTextureBindings::Stylized(bindings)) => {
                StylizedMaterial::create_bind_group_raw_full(
                    gpu,
                    buffers,
                    bind_groups,
                    textures,
                    samplers,
                    layout,
                    uniforms,
                    bindings.base.texture,
                    bindings.base.sampler,
                    Some(bindings.normal.texture),
                    Some(bindings.matcap.texture),
                    Some(bindings.shade.texture),
                    Some(bindings.shade_mask.texture),
                    Some(bindings.matcap_mask.texture),
                    Some(bindings.rim_mask.texture),
                    Some(bindings.outline_mask.texture),
                )
            }
            (Self::Pbr(_), _) => panic!("PBR material received non-PBR texture bindings"),
            (Self::Stylized(_), _) => panic!("stylized material received non-stylized texture bindings"),
        }
    }
}

#[cfg(test)]
#[path = "../tests/material/uniforms/mod.rs"]
mod tests;
