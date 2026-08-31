use std::sync::Arc;

use super::material_texture_upload::upload_image_texture;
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

#[derive(Clone, Debug)]
struct MaterialTextureEntry {
    texture: TextureHandle,
    source: Arc<Texture>,
    version: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct MaterialTextureKey {
    id: AssetId,
    color_space: UploadColorSpace,
}

impl MaterialTextureKey {
    fn new(id: AssetId, color_space: UploadColorSpace) -> Self {
        Self { id, color_space }
    }
}

const MATERIAL_TEXTURE_COLOR_SPACES: [UploadColorSpace; PBR_TEXTURE_SLOT_COUNT] = [
    UploadColorSpace::Srgb,
    UploadColorSpace::Linear,
    UploadColorSpace::Linear,
    UploadColorSpace::Linear,
    UploadColorSpace::Srgb,
    UploadColorSpace::Linear,
    UploadColorSpace::Linear,
    UploadColorSpace::Linear,
    UploadColorSpace::Linear,
    UploadColorSpace::Srgb,
    UploadColorSpace::Linear,
    UploadColorSpace::Srgb,
    UploadColorSpace::Linear,
    UploadColorSpace::Linear,
    UploadColorSpace::Linear,
];

const STYLIZED_TEXTURE_COLOR_SPACES: [UploadColorSpace; PBR_TEXTURE_SLOT_COUNT] = [
    UploadColorSpace::Srgb,
    UploadColorSpace::Linear,
    UploadColorSpace::Srgb,
    UploadColorSpace::Linear,
    UploadColorSpace::Srgb,
    UploadColorSpace::Linear,
    UploadColorSpace::Linear,
    UploadColorSpace::Linear,
    UploadColorSpace::Linear,
    UploadColorSpace::Srgb,
    UploadColorSpace::Linear,
    UploadColorSpace::Srgb,
    UploadColorSpace::Linear,
    UploadColorSpace::Linear,
    UploadColorSpace::Linear,
];

fn material_texture_color_spaces(
    pipeline: MaterialPipelineKind,
) -> &'static [UploadColorSpace; PBR_TEXTURE_SLOT_COUNT] {
    match pipeline {
        MaterialPipelineKind::Stylized => &STYLIZED_TEXTURE_COLOR_SPACES,
        MaterialPipelineKind::Unlit | MaterialPipelineKind::Lit | MaterialPipelineKind::Pbr => {
            &MATERIAL_TEXTURE_COLOR_SPACES
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct MaterialBindGroupEntry {
    buffer: BufferHandle,
    bind_group: BindGroupHandle,
    signature: MaterialGpuSignature,
}

pub struct MaterialBindGroupStore {
    entries: HashMap<MaterialId, MaterialBindGroupEntry>,
    textures: HashMap<MaterialTextureKey, MaterialTextureEntry>,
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
        let color_spaces = material_texture_color_spaces(material.pipeline_kind());

        let (base, base_ready, base_version) =
            if let Some(runtime_texture) = material.base_runtime_texture() {
                self.texture_for_runtime_material(
                    runtime_texture,
                    gpu,
                    textures,
                    runtime_textures,
                    white_texture,
                )
            } else {
                self.texture_for_asset_material(
                    material.base_texture(),
                    color_spaces[0],
                    gpu,
                    textures,
                    white_texture,
                )
            };
        if base_ready {
            ready_mask |= PBR_TEXTURE_BASE_COLOR;
            versions[0] = base_version;
        }

        let (normal, normal_ready, normal_version) = self.texture_for_asset_material(
            material.normal_texture(),
            color_spaces[1],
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
            color_spaces[2],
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
            color_spaces[3],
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
            color_spaces[4],
            gpu,
            textures,
            white_texture,
        );
        if emissive_ready {
            ready_mask |= PBR_TEXTURE_EMISSIVE;
            versions[4] = emissive_version;
        }

        let (alpha, alpha_ready, alpha_version) = self.texture_for_asset_material(
            material.alpha_texture(),
            color_spaces[5],
            gpu,
            textures,
            white_texture,
        );
        if alpha_ready {
            ready_mask |= crate::material::PBR_TEXTURE_ALPHA;
            versions[5] = alpha_version;
        }

        let (clearcoat, clearcoat_ready, clearcoat_version) = self.texture_for_asset_material(
            material.clearcoat_texture(),
            color_spaces[6],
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
                color_spaces[7],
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
                color_spaces[8],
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
                color_spaces[9],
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
                color_spaces[10],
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
            color_spaces[11],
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
                color_spaces[12],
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
            color_spaces[13],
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
            color_spaces[14],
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
                let color_spaces = material_texture_color_spaces(material.pipeline_kind());
                for (slot, handle) in material_texture_handles(material).into_iter().enumerate() {
                    let Some(handle) = handle else {
                        continue;
                    };
                    let Some(image) = handle.get() else {
                        continue;
                    };
                    if !image.is_data_complete() {
                        continue;
                    }
                    let key = MaterialTextureKey::new(handle.id(), color_spaces[slot]);
                    live_textures.insert(key, image);
                }
            }
            let stale_textures: Vec<MaterialTextureKey> = self
                .textures
                .iter()
                .filter_map(|(key, entry)| {
                    live_textures
                        .get(key)
                        .is_none_or(|source| !Arc::ptr_eq(source, &entry.source))
                        .then_some(*key)
                })
                .collect();
            for key in stale_textures {
                if let Some(entry) = self.textures.remove(&key) {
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
        if !image.is_data_complete() {
            return None;
        }
        let key = MaterialTextureKey::new(albedo.id(), UploadColorSpace::Srgb);
        let entry = self.textures.get(&key)?;
        Arc::ptr_eq(&entry.source, &image).then_some(entry.texture)
    }

    fn texture_for_asset_material(
        &mut self,
        base_texture: Option<&Handle<Texture>>,
        color_space: UploadColorSpace,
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
        if !image.is_data_complete() {
            return (white_texture, false, 0);
        }

        let key = MaterialTextureKey::new(base_texture.id(), color_space);
        if let Some(entry) = self.textures.get(&key) {
            if Arc::ptr_eq(&entry.source, &image) {
                return (entry.texture, true, entry.version);
            }
        }

        if let Some(entry) = self.textures.remove(&key) {
            let _ = textures.destroy(entry.texture);
        }

        let Some(texture) = upload_image_texture(gpu, textures, &image, color_space) else {
            return (white_texture, false, 0);
        };
        let version = self.next_texture_version;
        self.next_texture_version = self.next_texture_version.saturating_add(1).max(1);
        self.textures.insert(
            key,
            MaterialTextureEntry {
                texture,
                source: image,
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

#[cfg(test)]
#[path = "../tests/draw/material_bind_groups/mod.rs"]
mod tests;
