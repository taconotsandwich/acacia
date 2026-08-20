use super::*;

/// Default material bind groups created during GPU pipeline initialization.
pub struct DefaultMaterialBindGroups {
    pub unlit: BindGroupHandle,
    pub lit: BindGroupHandle,
    pub pbr: BindGroupHandle,
    pub stylized: BindGroupHandle,
    pub unlit_layout: BindGroupLayoutHandle,
    pub lit_layout: BindGroupLayoutHandle,
    pub pbr_layout: BindGroupLayoutHandle,
    pub stylized_layout: BindGroupLayoutHandle,
    pub model_layout: BindGroupLayoutHandle,
    pub white_texture: TextureHandle,
    pub material_sampler: SamplerHandle,
}

impl Resource for DefaultMaterialBindGroups {}

impl DefaultMaterialBindGroups {
    pub fn for_pipeline(&self, pipeline: MaterialPipelineKind) -> BindGroupHandle {
        match pipeline {
            MaterialPipelineKind::Unlit => self.unlit,
            MaterialPipelineKind::Lit => self.lit,
            MaterialPipelineKind::Pbr => self.pbr,
            MaterialPipelineKind::Stylized => self.stylized,
        }
    }

    pub fn layout_for_pipeline(&self, pipeline: MaterialPipelineKind) -> BindGroupLayoutHandle {
        match pipeline {
            MaterialPipelineKind::Unlit => self.unlit_layout,
            MaterialPipelineKind::Lit => self.lit_layout,
            MaterialPipelineKind::Pbr => self.pbr_layout,
            MaterialPipelineKind::Stylized => self.stylized_layout,
        }
    }

    pub fn for_passes(
        &self,
        pipeline: MaterialPipelineKind,
        passes: MaterialPassMask,
    ) -> MaterialPassBindGroups {
        MaterialPassBindGroups::for_passes(passes, self.for_pipeline(pipeline))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MaterialTextureSignature {
    width: u32,
    height: u32,
    format: u8,
    data_hash: u64,
}

#[derive(Clone, Copy, Debug)]
struct MaterialTextureEntry {
    texture: TextureHandle,
    signature: MaterialTextureSignature,
    version: u64,
}

#[derive(Clone, Copy, Debug)]
struct MaterialBindGroupEntry {
    buffer: BufferHandle,
    bind_group: BindGroupHandle,
    signature: MaterialGpuSignature,
}

pub struct MaterialBindGroupStore {
    entries: HashMap<MaterialId, MaterialBindGroupEntry>,
    textures: HashMap<AssetId, MaterialTextureEntry>,
    next_texture_version: u64,
}

impl Resource for MaterialBindGroupStore {}

impl MaterialBindGroupStore {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            textures: HashMap::new(),
            next_texture_version: 1,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn get_or_update(
        &mut self,
        material_id: MaterialId,
        material: &dyn Material,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &mut TextureStore,
        runtime_textures: &mut Tex2DRegistry,
        samplers: &mut SamplerCache,
        layout: BindGroupLayoutHandle,
        white_texture: TextureHandle,
    ) -> Option<BindGroupHandle> {
        let texture_bindings = self.resolve_material_textures(
            material,
            gpu,
            textures,
            runtime_textures,
            samplers,
            white_texture,
        );
        let signature = material.gpu_signature_for_textures(&texture_bindings);

        if let Some(bind_group) = self.cached_bind_group(material_id, &signature) {
            return Some(bind_group);
        }

        if let Some(entry) = self.entries.remove(&material_id) {
            let _ = buffers.destroy(entry.buffer);
            let _ = bind_groups.destroy_group(entry.bind_group);
        }

        let (buffer, bind_group) = material.create_gpu_bind_group_with_textures(
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
            layout,
            texture_bindings,
        )?;

        self.entries.insert(
            material_id,
            MaterialBindGroupEntry {
                buffer,
                bind_group,
                signature,
            },
        );
        Some(bind_group)
    }

    fn cached_bind_group(
        &self,
        material_id: MaterialId,
        signature: &MaterialGpuSignature,
    ) -> Option<BindGroupHandle> {
        self.entries
            .get(&material_id)
            .filter(|entry| entry.signature == *signature)
            .map(|entry| entry.bind_group)
    }

    fn resolve_material_textures(
        &mut self,
        material: &dyn Material,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
        runtime_textures: &mut Tex2DRegistry,
        samplers: &mut SamplerCache,
        white_texture: TextureHandle,
    ) -> MaterialTextureBindings {
        let mut ready_mask = 0;
        let mut versions = [0; PBR_TEXTURE_SLOT_COUNT];

        let (base, base_ready, base_version) = if let Some(runtime_texture) =
            material.base_runtime_texture()
        {
            self.texture_for_runtime_material(
                runtime_texture,
                gpu,
                textures,
                runtime_textures,
                white_texture,
            )
        } else {
            self.texture_for_asset_material(material.base_texture(), gpu, textures, white_texture)
        };
        if base_ready {
            ready_mask |= PBR_TEXTURE_BASE_COLOR;
            versions[0] = base_version;
        }

        let (normal, normal_ready, normal_version) = self.texture_for_asset_material(
            material.normal_texture(),
            gpu,
            textures,
            white_texture,
        );
        if normal_ready {
            ready_mask |= PBR_TEXTURE_NORMAL;
            versions[1] = normal_version;
        }

        let (metallic_roughness, mr_ready, mr_version) = self.texture_for_asset_material(
            material.metallic_roughness_texture(),
            gpu,
            textures,
            white_texture,
        );
        if mr_ready {
            ready_mask |= PBR_TEXTURE_METALLIC_ROUGHNESS;
            versions[2] = mr_version;
        }

        let (occlusion, occlusion_ready, occlusion_version) = self.texture_for_asset_material(
            material.occlusion_texture(),
            gpu,
            textures,
            white_texture,
        );
        if occlusion_ready {
            ready_mask |= PBR_TEXTURE_OCCLUSION;
            versions[3] = occlusion_version;
        }

        let (emissive, emissive_ready, emissive_version) = self.texture_for_asset_material(
            material.emissive_texture(),
            gpu,
            textures,
            white_texture,
        );
        if emissive_ready {
            ready_mask |= PBR_TEXTURE_EMISSIVE;
            versions[4] = emissive_version;
        }

        let (alpha, alpha_ready, alpha_version) =
            self.texture_for_asset_material(material.alpha_texture(), gpu, textures, white_texture);
        if alpha_ready {
            ready_mask |= crate::material::PBR_TEXTURE_ALPHA;
            versions[5] = alpha_version;
        }

        let (clearcoat, clearcoat_ready, clearcoat_version) = self.texture_for_asset_material(
            material.clearcoat_texture(),
            gpu,
            textures,
            white_texture,
        );
        if clearcoat_ready {
            ready_mask |= PBR_TEXTURE_CLEARCOAT;
            versions[6] = clearcoat_version;
        }

        let (clearcoat_roughness, clearcoat_roughness_ready, clearcoat_roughness_version) = self
            .texture_for_asset_material(
                material.clearcoat_roughness_texture(),
                gpu,
                textures,
                white_texture,
            );
        if clearcoat_roughness_ready {
            ready_mask |= PBR_TEXTURE_CLEARCOAT_ROUGHNESS;
            versions[7] = clearcoat_roughness_version;
        }

        let (clearcoat_normal, clearcoat_normal_ready, clearcoat_normal_version) = self
            .texture_for_asset_material(
                material.clearcoat_normal_texture(),
                gpu,
                textures,
                white_texture,
            );
        if clearcoat_normal_ready {
            ready_mask |= PBR_TEXTURE_CLEARCOAT_NORMAL;
            versions[8] = clearcoat_normal_version;
        }

        let (sheen_color, sheen_color_ready, sheen_color_version) = self
            .texture_for_asset_material(
                material.sheen_color_texture(),
                gpu,
                textures,
                white_texture,
            );
        if sheen_color_ready {
            ready_mask |= PBR_TEXTURE_SHEEN_COLOR;
            versions[9] = sheen_color_version;
        }

        let (sheen_roughness, sheen_roughness_ready, sheen_roughness_version) = self
            .texture_for_asset_material(
                material.sheen_roughness_texture(),
                gpu,
                textures,
                white_texture,
            );
        if sheen_roughness_ready {
            ready_mask |= PBR_TEXTURE_SHEEN_ROUGHNESS;
            versions[10] = sheen_roughness_version;
        }

        let (specular, specular_ready, specular_version) = self.texture_for_asset_material(
            material.specular_texture(),
            gpu,
            textures,
            white_texture,
        );
        if specular_ready {
            ready_mask |= PBR_TEXTURE_SPECULAR;
            versions[11] = specular_version;
        }

        let (transmission, transmission_ready, transmission_version) = self
            .texture_for_asset_material(
                material.transmission_texture(),
                gpu,
                textures,
                white_texture,
            );
        if transmission_ready {
            ready_mask |= PBR_TEXTURE_TRANSMISSION;
            versions[12] = transmission_version;
        }

        let (thickness, thickness_ready, thickness_version) = self.texture_for_asset_material(
            material.thickness_texture(),
            gpu,
            textures,
            white_texture,
        );
        if thickness_ready {
            ready_mask |= PBR_TEXTURE_THICKNESS;
            versions[13] = thickness_version;
        }

        let (anisotropy, anisotropy_ready, anisotropy_version) = self.texture_for_asset_material(
            material.anisotropy_texture(),
            gpu,
            textures,
            white_texture,
        );
        if anisotropy_ready {
            ready_mask |= PBR_TEXTURE_ANISOTROPY;
            versions[14] = anisotropy_version;
        }

        let sampler_defs = material.texture_samplers();
        let resolved_samplers = std::array::from_fn(|slot| {
            samplers.get_or_create(gpu, &sampler_defs[slot].descriptor())
        });

        MaterialTextureBindings {
            base,
            normal,
            metallic_roughness,
            occlusion,
            emissive,
            alpha,
            clearcoat,
            clearcoat_roughness,
            clearcoat_normal,
            sheen_color,
            sheen_roughness,
            specular,
            transmission,
            thickness,
            anisotropy,
            samplers: resolved_samplers,
            ready_mask,
            versions,
        }
    }

    pub fn cleanup_stale(
        &mut self,
        live_materials: &HashSet<MaterialId>,
        material_store: Option<&MaterialStore>,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        texture_store: &mut TextureStore,
    ) -> usize {
        let stale = self
            .entries
            .keys()
            .copied()
            .filter(|material| !live_materials.contains(material))
            .collect::<Vec<_>>();
        let count = stale.len();
        for material in stale {
            if let Some(entry) = self.entries.remove(&material) {
                let _ = buffers.destroy(entry.buffer);
                let _ = bind_groups.destroy_group(entry.bind_group);
            }
        }

        if let Some(material_store) = material_store {
            let mut live_textures = HashMap::new();
            for (_, material) in material_store.iter() {
                for handle in material_texture_handles(material).into_iter().flatten() {
                    let Some(image) = handle.get() else {
                        continue;
                    };
                    let Some(signature) = texture_signature(&image) else {
                        continue;
                    };
                    live_textures.insert(handle.id(), signature);
                }
            }
            let stale_textures: Vec<AssetId> = self
                .textures
                .iter()
                .filter_map(|(id, entry)| {
                    (live_textures.get(id) != Some(&entry.signature)).then_some(*id)
                })
                .collect();
            for id in stale_textures {
                if let Some(entry) = self.textures.remove(&id) {
                    let _ = texture_store.destroy(entry.texture);
                }
            }
        }
        count
    }

    /// The cached, fully-resolved GPU texture for an albedo image asset, if it
    /// was uploaded by a prior [`Self::get_or_update`] this frame. Returns
    /// `None` when the image is not yet uploaded/ready. Used by the GPU-driven
    /// unlit batch builder to register each material's albedo into the bindless
    /// array with the exact same texture the legacy group-3 bind group samples.
    pub fn cached_base_texture(&self, albedo: &Handle<Texture>) -> Option<TextureHandle> {
        let image = albedo.get()?;
        let signature = texture_signature(&image)?;
        let entry = self.textures.get(&albedo.id())?;
        (entry.signature == signature).then_some(entry.texture)
    }

    fn texture_for_asset_material(
        &mut self,
        base_texture: Option<&Handle<Texture>>,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
        white_texture: TextureHandle,
    ) -> (TextureHandle, bool, u64) {
        let Some(base_texture) = base_texture else {
            return (white_texture, false, 0);
        };
        let Some(image) = base_texture.get() else {
            return (white_texture, false, 0);
        };
        let Some(signature) = texture_signature(&image) else {
            return (white_texture, false, 0);
        };

        let id = base_texture.id();
        if let Some(entry) = self.textures.get(&id) {
            if entry.signature == signature {
                return (entry.texture, true, entry.version);
            }
        }

        if let Some(entry) = self.textures.remove(&id) {
            let _ = textures.destroy(entry.texture);
        }

        let Some(texture) = upload_image_texture(gpu, textures, &image) else {
            return (white_texture, false, 0);
        };
        let version = self.next_texture_version;
        self.next_texture_version = self.next_texture_version.saturating_add(1).max(1);
        self.textures.insert(
            id,
            MaterialTextureEntry {
                texture,
                signature,
                version,
            },
        );
        (texture, true, version)
    }

    fn texture_for_runtime_material(
        &mut self,
        base_texture: GpuHandle<RuntimeTexture>,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
        runtime_textures: &mut Tex2DRegistry,
        white_texture: TextureHandle,
    ) -> (TextureHandle, bool, u64) {
        let Some(texture) = runtime_textures.ensure_gpu_texture(base_texture, gpu, textures) else {
            return (white_texture, false, 0);
        };
        (texture, true, base_texture.to_bits())
    }
}

fn material_texture_handles(
    material: &dyn Material,
) -> [Option<&Handle<Texture>>; PBR_TEXTURE_SLOT_COUNT] {
    [
        material.base_texture(),
        material.normal_texture(),
        material.metallic_roughness_texture(),
        material.occlusion_texture(),
        material.emissive_texture(),
        material.alpha_texture(),
        material.clearcoat_texture(),
        material.clearcoat_roughness_texture(),
        material.clearcoat_normal_texture(),
        material.sheen_color_texture(),
        material.sheen_roughness_texture(),
        material.specular_texture(),
        material.transmission_texture(),
        material.thickness_texture(),
        material.anisotropy_texture(),
    ]
}

impl Default for MaterialBindGroupStore {
    fn default() -> Self {
        Self::new()
    }
}

fn texture_signature(image: &Texture) -> Option<MaterialTextureSignature> {
    if !image.is_data_complete() {
        return None;
    }

    let mut hasher = DefaultHasher::new();
    image.width.hash(&mut hasher);
    image.height.hash(&mut hasher);
    image_format_key(image.format).hash(&mut hasher);
    image.mip_count().hash(&mut hasher);
    image.data.hash(&mut hasher);
    for level in 1..image.mip_count() {
        let mip = image.mip_level(level)?;
        mip.width.hash(&mut hasher);
        mip.height.hash(&mut hasher);
        mip.data.hash(&mut hasher);
    }

    Some(MaterialTextureSignature {
        width: image.width,
        height: image.height,
        format: image_format_key(image.format),
        data_hash: hasher.finish(),
    })
}

fn image_format_key(format: ImageFormat) -> u8 {
    match format {
        ImageFormat::Rgba8 => 0,
        ImageFormat::Bc7 => 1,
        ImageFormat::Astc4x4 => 2,
        ImageFormat::Etc2 => 3,
    }
}

fn upload_image_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    image: &Texture,
) -> Option<TextureHandle> {
    if !image.is_data_complete() {
        return None;
    }

    let texture_format = image_wgpu_format(image.format);
    let required_usages =
        acacia_gpu::api::TextureUsages::TEXTURE_BINDING | acacia_gpu::api::TextureUsages::COPY_DST;
    if !gpu
        .texture_format_capabilities(texture_format)
        .is_some_and(|capabilities| capabilities.allowed_usages.contains(required_usages))
    {
        return None;
    }

    let label = format!("material_texture_{}x{}", image.width, image.height);
    let handle = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: &label,
            size: acacia_gpu::api::Extent3d {
                width: image.width,
                height: image.height,
                depth_or_array_layers: 1,
            },
            format: texture_format,
            usage: required_usages,
            mip_level_count: image.mip_count(),
            sample_count: 1,
            dimension: acacia_gpu::api::TextureDimension::D2,
        },
    );

    for level in 0..image.mip_count() {
        let mip = image.mip_level(level)?;
        // Block-compressed mips smaller than a block (e.g. the 2x2 and 1x1
        // levels of a 32x32 BC7 chain) are stored as one full block; the copy
        // extent must be block-aligned or wgpu rejects it ("copy width is not a
        // multiple of block width"). For uncompressed formats this is a no-op.
        let (copy_width, copy_height) = image.format.physical_extent(mip.width, mip.height);
        if textures
            .write_mip(
                gpu,
                handle,
                level,
                mip.data,
                acacia_gpu::api::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(image.format.bytes_per_row(mip.width)),
                    rows_per_image: Some(image.format.rows_per_image(mip.height)),
                },
                acacia_gpu::api::Extent3d {
                    width: copy_width,
                    height: copy_height,
                    depth_or_array_layers: 1,
                },
            )
            .is_err()
        {
            let _ = textures.destroy(handle);
            return None;
        }
    }

    Some(handle)
}

pub(crate) fn image_wgpu_format(format: ImageFormat) -> acacia_gpu::api::TextureFormat {
    match format {
        ImageFormat::Rgba8 => acacia_gpu::api::TextureFormat::Rgba8UnormSrgb,
        ImageFormat::Bc7 => acacia_gpu::api::TextureFormat::Bc7RgbaUnormSrgb,
        ImageFormat::Astc4x4 => acacia_gpu::api::TextureFormat::Astc {
            block: acacia_gpu::api::AstcBlock::B4x4,
            channel: acacia_gpu::api::AstcChannel::UnormSrgb,
        },
        ImageFormat::Etc2 => acacia_gpu::api::TextureFormat::Etc2Rgba8UnormSrgb,
    }
}

#[cfg(test)]
#[path = "../tests/draw/material_bind_groups/mod.rs"]
mod tests;
