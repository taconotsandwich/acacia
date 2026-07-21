use super::*;

impl PbrMaterial {
    pub fn bind_group_layout(
        gpu: &GpuDevice,
        bind_groups: &mut BindGroupStore,
    ) -> BindGroupLayoutHandle {
        bind_groups.create_layout(
            gpu,
            &acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("pbr_material"),
                entries: &[
                    // binding 0: uniform buffer
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Buffer {
                            ty: acacia_gpu::api::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    // binding 1: albedo texture
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 2: albedo sampler
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                    // binding 3: normal texture
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 4: normal sampler
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                    // binding 5: emissive texture
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 5,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 6: emissive sampler
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 6,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                    // binding 7: metallic-roughness texture
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 7,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 8: metallic-roughness sampler
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 8,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                    // binding 9: occlusion texture
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 9,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 10: occlusion sampler
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 10,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                    // binding 11: alpha texture
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 11,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 12: alpha sampler
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 12,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                    // binding 13: clearcoat strength texture
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 13,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 14: clearcoat strength sampler
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 14,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                    // binding 15: clearcoat roughness texture
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 15,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 16: clearcoat roughness sampler
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 16,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                    // binding 17: clearcoat normal texture
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 17,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 18: clearcoat normal sampler
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 18,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                    // binding 19: sheen color texture
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 19,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 20: sheen color sampler
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 20,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                    // binding 21: sheen roughness texture
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 21,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 22: sheen roughness sampler
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 22,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                    // binding 23: specular texture (F0 color RGB, strength A)
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 23,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 24: transmission texture
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 24,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 25: thickness texture
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 25,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 26: shared specular/transmission/thickness/anisotropy sampler
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 26,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                    // binding 27: anisotropy direction/strength texture
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 27,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            },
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
        layout: BindGroupLayoutHandle,
        texture_handle: TextureHandle,
        sampler_handle: SamplerHandle,
    ) -> (BufferHandle, BindGroupHandle) {
        let texture_flags =
            if self.albedo_texture.is_some() || self.albedo_runtime_texture.is_some() {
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
    /// Optional texture handles (normal, emissive, MR, occlusion) use the albedo
    /// texture as a fallback placeholder when not provided.
    #[allow(clippy::too_many_arguments)]
    pub fn create_bind_group_raw(
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: BindGroupLayoutHandle,
        uniforms: &PbrMaterialUniforms,
        texture_handle: TextureHandle,
        sampler_handle: SamplerHandle,
    ) -> (BufferHandle, BindGroupHandle) {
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
            None, // occlusion
            None, // alpha
            None, // clearcoat
            None, // clearcoat roughness
            None, // clearcoat normal
            None, // sheen color
            None, // sheen roughness
            None, // specular
            None, // transmission
            None, // thickness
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
        layout: BindGroupLayoutHandle,
        uniforms: &PbrMaterialUniforms,
        albedo_texture: TextureHandle,
        samplers_per_slot: [SamplerHandle; PBR_TEXTURE_SLOT_COUNT],
        normal_texture: Option<TextureHandle>,
        emissive_texture: Option<TextureHandle>,
        mr_texture: Option<TextureHandle>,
        occlusion_texture: Option<TextureHandle>,
        alpha_texture: Option<TextureHandle>,
        clearcoat_texture: Option<TextureHandle>,
        clearcoat_roughness_texture: Option<TextureHandle>,
        clearcoat_normal_texture: Option<TextureHandle>,
        sheen_color_texture: Option<TextureHandle>,
        sheen_roughness_texture: Option<TextureHandle>,
        specular_texture: Option<TextureHandle>,
        transmission_texture: Option<TextureHandle>,
        thickness_texture: Option<TextureHandle>,
        anisotropy_texture: Option<TextureHandle>,
    ) -> (BufferHandle, BindGroupHandle) {
        let data = bytemuck::bytes_of(uniforms);
        let buffer = buffers.create_init(
            gpu,
            "pbr_material",
            data,
            acacia_gpu::api::BufferUsages::UNIFORM,
        );

        let normal_tex = normal_texture.unwrap_or(albedo_texture);
        let emissive_tex = emissive_texture.unwrap_or(albedo_texture);
        let mr_tex = mr_texture.unwrap_or(albedo_texture);
        let occlusion_tex = occlusion_texture.unwrap_or(albedo_texture);
        let alpha_tex = alpha_texture.unwrap_or(albedo_texture);
        let clearcoat_tex = clearcoat_texture.unwrap_or(albedo_texture);
        let clearcoat_roughness_tex = clearcoat_roughness_texture.unwrap_or(albedo_texture);
        let clearcoat_normal_tex = clearcoat_normal_texture.unwrap_or(albedo_texture);
        let sheen_color_tex = sheen_color_texture.unwrap_or(albedo_texture);
        let sheen_roughness_tex = sheen_roughness_texture.unwrap_or(albedo_texture);
        let specular_tex = specular_texture.unwrap_or(albedo_texture);
        let transmission_tex = transmission_texture.unwrap_or(albedo_texture);
        let thickness_tex = thickness_texture.unwrap_or(albedo_texture);
        let anisotropy_tex = anisotropy_texture.unwrap_or(albedo_texture);

        let bind_group = bind_groups
            .create_group(
                gpu,
                layout,
                &[
                    BindGroupEntry::Buffer {
                        binding: 0,
                        handle: buffer,
                    },
                    BindGroupEntry::TextureView {
                        binding: 1,
                        handle: albedo_texture,
                    },
                    BindGroupEntry::Sampler {
                        binding: 2,
                        handle: samplers_per_slot[0],
                    },
                    BindGroupEntry::TextureView {
                        binding: 3,
                        handle: normal_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 4,
                        handle: samplers_per_slot[1],
                    },
                    BindGroupEntry::TextureView {
                        binding: 5,
                        handle: emissive_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 6,
                        handle: samplers_per_slot[4],
                    },
                    BindGroupEntry::TextureView {
                        binding: 7,
                        handle: mr_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 8,
                        handle: samplers_per_slot[2],
                    },
                    BindGroupEntry::TextureView {
                        binding: 9,
                        handle: occlusion_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 10,
                        handle: samplers_per_slot[3],
                    },
                    BindGroupEntry::TextureView {
                        binding: 11,
                        handle: alpha_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 12,
                        handle: samplers_per_slot[5],
                    },
                    BindGroupEntry::TextureView {
                        binding: 13,
                        handle: clearcoat_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 14,
                        handle: samplers_per_slot[6],
                    },
                    BindGroupEntry::TextureView {
                        binding: 15,
                        handle: clearcoat_roughness_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 16,
                        handle: samplers_per_slot[7],
                    },
                    BindGroupEntry::TextureView {
                        binding: 17,
                        handle: clearcoat_normal_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 18,
                        handle: samplers_per_slot[8],
                    },
                    BindGroupEntry::TextureView {
                        binding: 19,
                        handle: sheen_color_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 20,
                        handle: samplers_per_slot[9],
                    },
                    BindGroupEntry::TextureView {
                        binding: 21,
                        handle: sheen_roughness_tex,
                    },
                    BindGroupEntry::Sampler {
                        binding: 22,
                        handle: samplers_per_slot[10],
                    },
                    BindGroupEntry::TextureView {
                        binding: 23,
                        handle: specular_tex,
                    },
                    BindGroupEntry::TextureView {
                        binding: 24,
                        handle: transmission_tex,
                    },
                    BindGroupEntry::TextureView {
                        binding: 25,
                        handle: thickness_tex,
                    },
                    // Shared sampler for slots 11-14. The loader normalizes
                    // their authored definitions to one deterministic value,
                    // so binding slot 11's resolved handle is representative.
                    BindGroupEntry::Sampler {
                        binding: 26,
                        handle: samplers_per_slot[11],
                    },
                    BindGroupEntry::TextureView {
                        binding: 27,
                        handle: anisotropy_tex,
                    },
                ],
                buffers,
                textures,
                samplers,
            )
            .expect("failed to create pbr material bind group");
        (buffer, bind_group)
    }
}
