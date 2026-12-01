use super::*;
use acacia_gpu::CachedBindGroupEntry;

impl PbrMaterial {
    pub fn bind_group_layout(gpu: &GpuDevice, bind_groups: &mut BindGroupStore) -> GpuBindGroupLayoutId {
        let mut entries = vec![acacia_rhi::BindGroupLayoutEntry {
            binding: 0,
            visibility: acacia_rhi::ShaderStages::FRAGMENT,
            ty: acacia_rhi::BindingType::Buffer {
                ty: acacia_rhi::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }];
        entries.extend((1..=10).map(|binding| acacia_rhi::BindGroupLayoutEntry {
            binding,
            visibility: acacia_rhi::ShaderStages::FRAGMENT,
            ty: acacia_rhi::BindingType::Texture {
                sample_type: acacia_rhi::TextureSampleType::Float { filterable: true },
                view_dimension: acacia_rhi::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }));
        entries.extend((11..=14).map(|binding| acacia_rhi::BindGroupLayoutEntry {
            binding,
            visibility: acacia_rhi::ShaderStages::FRAGMENT,
            ty: acacia_rhi::BindingType::Sampler(acacia_rhi::SamplerBindingType::Filtering),
            count: None,
        }));
        bind_groups.create_layout(
            gpu,
            &acacia_rhi::BindGroupLayoutDescriptor::new(entries.to_vec()).with_label("pbr_material"),
        )
    }

    /// Create a bind group for this material's uniforms, texture, and sampler.
    ///
    /// `texture_handle` is the albedo texture or a white fallback.
    /// `sampler_handle` is the sampler to use for the texture.
    #[allow(clippy::too_many_arguments)]
    pub fn create_bind_group(
        &self,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: GpuBindGroupLayoutId,
        texture_handle: GpuTextureId,
        sampler_handle: GpuSamplerId,
    ) -> (GpuBufferId, GpuBindGroupId) {
        let texture_flags = if self.albedo_texture.is_some() || self.albedo_runtime_texture.is_some() {
            PBR_TEXTURE_BASE_COLOR
        } else {
            0
        };
        let uniforms = self.to_uniforms_with_texture_flags(texture_flags);
        Self::create_bind_group_raw(
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
            layout,
            &uniforms,
            texture_handle,
            sampler_handle,
        )
    }

    /// Create a bind group from raw uniforms (no full PbrMaterial needed).
    /// Optional packed texture handles use the albedo
    /// texture as a fallback placeholder when not provided.
    #[allow(clippy::too_many_arguments)]
    pub fn create_bind_group_raw(
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: GpuBindGroupLayoutId,
        uniforms: &PbrMaterialUniforms,
        texture_handle: GpuTextureId,
        sampler_handle: GpuSamplerId,
    ) -> (GpuBufferId, GpuBindGroupId) {
        Self::create_bind_group_raw_full(
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
            layout,
            uniforms,
            texture_handle,
            [sampler_handle; PBR_TEXTURE_SLOT_COUNT],
            None, // normal
            None, // emissive
            None, // metallic-roughness
            None, // clearcoat
            None, // clearcoat normal
            None, // sheen color
            None, // specular
            None, // transmission
            None, // anisotropy
        )
    }

    /// Create a bind group with all optional texture slots.
    /// When an optional texture is `None`, the albedo texture is used as a
    /// placeholder to satisfy the bind group layout.
    #[allow(clippy::too_many_arguments)]
    pub fn create_bind_group_raw_full(
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: GpuBindGroupLayoutId,
        uniforms: &PbrMaterialUniforms,
        albedo_texture: GpuTextureId,
        samplers_per_slot: [GpuSamplerId; PBR_TEXTURE_SLOT_COUNT],
        normal_texture: Option<GpuTextureId>,
        emissive_texture: Option<GpuTextureId>,
        mr_texture: Option<GpuTextureId>,
        clearcoat_texture: Option<GpuTextureId>,
        clearcoat_normal_texture: Option<GpuTextureId>,
        sheen_color_texture: Option<GpuTextureId>,
        specular_texture: Option<GpuTextureId>,
        transmission_texture: Option<GpuTextureId>,
        anisotropy_texture: Option<GpuTextureId>,
    ) -> (GpuBufferId, GpuBindGroupId) {
        let data = bytemuck::bytes_of(uniforms);
        let buffer = buffers.create_init(gpu, "pbr_material", data, acacia_rhi::BufferUsages::UNIFORM);

        let texture_handles = [
            albedo_texture,
            normal_texture.unwrap_or(albedo_texture),
            mr_texture.unwrap_or(albedo_texture),
            emissive_texture.unwrap_or(albedo_texture),
            clearcoat_texture.unwrap_or(albedo_texture),
            clearcoat_normal_texture.unwrap_or(albedo_texture),
            sheen_color_texture.unwrap_or(albedo_texture),
            specular_texture.unwrap_or(albedo_texture),
            transmission_texture.unwrap_or(albedo_texture),
            anisotropy_texture.unwrap_or(albedo_texture),
        ];
        let mut entries = vec![CachedBindGroupEntry::Buffer {
            binding: 0,
            handle: buffer,
        }];
        entries.extend(texture_handles.into_iter().enumerate().map(|(slot, handle)| {
            CachedBindGroupEntry::TextureView {
                binding: slot as u32 + 1,
                handle,
            }
        }));
        entries.extend((0..4).map(|slot| CachedBindGroupEntry::Sampler {
            binding: slot as u32 + 11,
            handle: samplers_per_slot[slot],
        }));
        let bind_group = bind_groups
            .create_group(gpu, layout, &entries, buffers, textures, samplers)
            .expect("failed to create pbr material bind group");
        (buffer, bind_group)
    }
}
