use std::collections::HashSet;

use acacia_gpu::CachedBindGroupEntry;
use acacia_shader::{ShaderGraphPropertyType, ShaderGraphReflection};

use super::*;
use crate::material::AlphaMode;
use crate::shader_graph::ShaderGraphMaterial;

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReflectedTextureLayout {
    property_type: ShaderGraphPropertyType,
    texture_binding: u32,
    sampler_binding: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ReflectedLayoutSignature {
    has_uniforms: bool,
    textures: Vec<ReflectedTextureLayout>,
}

impl ReflectedLayoutSignature {
    fn from_reflection(reflection: &ShaderGraphReflection) -> Self {
        let mut textures = reflection
            .textures
            .iter()
            .map(|texture| ReflectedTextureLayout {
                property_type: texture.property_type,
                texture_binding: texture.texture_binding,
                sampler_binding: texture.sampler_binding,
            })
            .collect::<Vec<_>>();
        textures.sort_by_key(|texture| (texture.texture_binding, texture.sampler_binding));
        Self {
            has_uniforms: reflection.uniform_size > 0,
            textures,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReflectedTextureSignature {
    asset: Option<AssetId>,
    ready: bool,
    texture: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ReflectedMaterialSignature {
    layout: ReflectedLayoutSignature,
    uniform_bytes: Vec<u8>,
    textures: Vec<ReflectedTextureSignature>,
    sampler: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PreparedMaterialBinding {
    pub layout: GpuBindGroupLayoutId,
    pub bind_group: GpuBindGroupId,
}

impl MaterialBindGroupStore {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn get_or_update_reflected(
        &mut self,
        material_id: MaterialId,
        material: &ShaderGraphMaterial,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &mut TextureStore,
        samplers: &SamplerCache,
        white_texture: GpuTextureId,
        sampler: GpuSamplerId,
    ) -> Result<PreparedMaterialBinding, String> {
        let reflection = material
            .reflection()
            .ok_or_else(|| "shader graph material reflection is not ready".to_owned())?;
        validate_reflected_layout(reflection)?;
        let layout_signature = ReflectedLayoutSignature::from_reflection(reflection);
        let mut resolved_textures = Vec::with_capacity(reflection.textures.len());
        let mut texture_signatures = Vec::with_capacity(reflection.textures.len());

        for texture in &reflection.textures {
            if texture.property_type != ShaderGraphPropertyType::Texture2D {
                return Err(format!(
                    "shader graph texture '{}' requires a {:?} runtime image, \
                     but material image assets are two-dimensional",
                    texture.name, texture.property_type
                ));
            }
            let asset = material.texture_handle(&texture.name);
            let (resolved, ready) =
                self.texture_for_asset_source(asset, TextureColorSpace::Srgb, gpu, textures, white_texture);
            resolved_textures.push(resolved);
            texture_signatures.push(ReflectedTextureSignature {
                asset: asset.map(Handle::id),
                ready,
                texture: resolved.value(),
            });
        }

        let signature = ReflectedMaterialSignature {
            layout: layout_signature.clone(),
            uniform_bytes: reflected_uniform_bytes(material, reflection)?,
            textures: texture_signatures,
            sampler: sampler.value(),
        };
        let frame = self.frame;
        if let Some(entry) = self.entries.get_mut(&material_id)
            && let MaterialBindGroupSignature::Reflected(cached) = &entry.signature
            && *cached == signature
        {
            entry.last_used_frame = frame;
            return Ok(PreparedMaterialBinding {
                layout: entry
                    .layout
                    .expect("reflected binding entries reference their pooled layout"),
                bind_group: entry.bind_group,
            });
        }

        let layout = if let Some((_, layout)) = self
            .reflected_layouts
            .iter()
            .find(|(signature, _)| *signature == layout_signature)
        {
            *layout
        } else {
            let layout = create_reflected_layout(reflection, gpu, bind_groups);
            self.reflected_layouts.push((layout_signature.clone(), layout));
            layout
        };

        let (uniform_buffer, bind_group) = create_reflected_bind_group(
            &signature.uniform_bytes,
            reflection,
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
            layout,
            &resolved_textures,
            sampler,
        )?;

        let previous = self.entries.insert(
            material_id,
            MaterialBindGroupEntry {
                buffer: uniform_buffer,
                bind_group,
                layout: Some(layout),
                signature: MaterialBindGroupSignature::Reflected(signature),
                last_used_frame: frame,
            },
        );
        if let Some(previous) = previous {
            if let Some(buffer) = previous.buffer {
                let _ = buffers.destroy(buffer);
            }
            let _ = bind_groups.destroy_group(previous.bind_group);
        }

        Ok(PreparedMaterialBinding { layout, bind_group })
    }
}

fn validate_reflected_layout(reflection: &ShaderGraphReflection) -> Result<(), String> {
    let mut bindings = HashSet::new();
    if reflection.uniform_size > 0 {
        bindings.insert(0);
    }
    for texture in &reflection.textures {
        if !bindings.insert(texture.texture_binding) {
            return Err(format!(
                "shader graph material layout uses binding {} more than once",
                texture.texture_binding
            ));
        }
        if !bindings.insert(texture.sampler_binding) {
            return Err(format!(
                "shader graph material layout uses binding {} more than once",
                texture.sampler_binding
            ));
        }
    }
    Ok(())
}

fn create_reflected_layout(
    reflection: &ShaderGraphReflection,
    gpu: &GpuDevice,
    bind_groups: &mut BindGroupStore,
) -> GpuBindGroupLayoutId {
    let mut entries = Vec::new();
    if reflection.uniform_size > 0 {
        entries.push(acacia_rhi::BindGroupLayoutEntry {
            binding: 0,
            visibility: acacia_rhi::ShaderStages::FRAGMENT,
            ty: acacia_rhi::BindingType::Buffer {
                ty: acacia_rhi::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
    }
    for texture in &reflection.textures {
        let view_dimension = match texture.property_type {
            ShaderGraphPropertyType::Texture2D => acacia_rhi::TextureViewDimension::D2,
            _ => unreachable!("reflection validated texture property types"),
        };
        entries.push(acacia_rhi::BindGroupLayoutEntry {
            binding: texture.texture_binding,
            visibility: acacia_rhi::ShaderStages::FRAGMENT,
            ty: acacia_rhi::BindingType::Texture {
                sample_type: acacia_rhi::TextureSampleType::Float { filterable: true },
                view_dimension,
                multisampled: false,
            },
            count: None,
        });
        entries.push(acacia_rhi::BindGroupLayoutEntry {
            binding: texture.sampler_binding,
            visibility: acacia_rhi::ShaderStages::FRAGMENT,
            ty: acacia_rhi::BindingType::Sampler(acacia_rhi::SamplerBindingType::Filtering),
            count: None,
        });
    }
    bind_groups.create_layout(
        gpu,
        &acacia_rhi::BindGroupLayoutDescriptor {
            label: Some("shader_graph_material".to_owned()),
            entries,
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn create_reflected_bind_group(
    uniform_bytes: &[u8],
    reflection: &ShaderGraphReflection,
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    bind_groups: &mut BindGroupStore,
    textures: &TextureStore,
    samplers: &SamplerCache,
    layout: GpuBindGroupLayoutId,
    resolved_textures: &[GpuTextureId],
    sampler: GpuSamplerId,
) -> Result<(Option<GpuBufferId>, GpuBindGroupId), String> {
    let mut entries = Vec::new();
    let uniform_buffer = if reflection.uniform_size == 0 {
        None
    } else {
        let buffer = buffers.create_init(
            gpu,
            "shader_graph_material",
            uniform_bytes,
            acacia_rhi::BufferUsages::UNIFORM,
        );
        entries.push(CachedBindGroupEntry::Buffer {
            binding: 0,
            handle: buffer,
        });
        Some(buffer)
    };

    for (slot, texture) in reflection.textures.iter().enumerate() {
        entries.push(CachedBindGroupEntry::TextureView {
            binding: texture.texture_binding,
            handle: resolved_textures[slot],
        });
        entries.push(CachedBindGroupEntry::Sampler {
            binding: texture.sampler_binding,
            handle: sampler,
        });
    }
    match bind_groups.create_group(gpu, layout, &entries, buffers, textures, samplers) {
        Ok(bind_group) => Ok((uniform_buffer, bind_group)),
        Err(error) => {
            if let Some(buffer) = uniform_buffer {
                let _ = buffers.destroy(buffer);
            }
            Err(error.to_string())
        }
    }
}

fn reflected_uniform_bytes(
    material: &ShaderGraphMaterial,
    reflection: &ShaderGraphReflection,
) -> Result<Vec<u8>, String> {
    let mut bytes = material.uniform_bytes().to_vec();
    let start = reflection.alpha_cutoff_offset as usize;
    let end = start
        .checked_add(4)
        .filter(|end| *end <= bytes.len())
        .ok_or_else(|| "shader graph alpha cutoff exceeds its uniform buffer".to_owned())?;
    let cutoff = match material.alpha_mode {
        AlphaMode::Cutoff(value) => value,
        AlphaMode::Opaque | AlphaMode::Blend => 0.0,
    };
    bytes[start..end].copy_from_slice(&cutoff.to_le_bytes());
    Ok(bytes)
}

#[cfg(test)]
#[path = "../../tests/draw/material_bind_groups/graph/mod.rs"]
mod tests;
