use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use acacia_core::{AssetId, Entity};
use acacia_ecs::Resource;
use acacia_gpu::{
    BindGroupEntry, BindGroupHandle, BindGroupLayoutHandle, BindGroupStore, BufferHandle,
    BufferStore, GpuDevice, Handle as GpuHandle, RuntimeTexture, SamplerCache, SamplerHandle,
    Tex2DRegistry, TextureHandle, TextureStore,
};
use acacia_image::{Image, ImageFormat};
use acacia_loader::Handle;
use acacia_render::gpu_mesh::GpuMesh;
use acacia_render::{
    DrawIndexedIndirectArgs, IndirectDrawBuffer, InstanceBuffer, InstanceData, MaterialId,
};
use glam::{Mat4, Vec3};

use crate::material::{
    AlphaMode, Material, MaterialGpuSignature, MaterialPassMask, MaterialPipelineKind,
    MaterialStore, MaterialTextureBindings, PBR_TEXTURE_ANISOTROPY, PBR_TEXTURE_BASE_COLOR,
    PBR_TEXTURE_CLEARCOAT, PBR_TEXTURE_CLEARCOAT_NORMAL, PBR_TEXTURE_CLEARCOAT_ROUGHNESS,
    PBR_TEXTURE_EMISSIVE, PBR_TEXTURE_METALLIC_ROUGHNESS, PBR_TEXTURE_NORMAL,
    PBR_TEXTURE_OCCLUSION, PBR_TEXTURE_SHEEN_COLOR, PBR_TEXTURE_SHEEN_ROUGHNESS,
    PBR_TEXTURE_SLOT_COUNT, PBR_TEXTURE_SPECULAR, PBR_TEXTURE_THICKNESS, PBR_TEXTURE_TRANSMISSION,
};
use crate::sort_key::SortKey;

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
}

impl DrawCommand {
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
    pub fn cached_base_texture(&self, albedo: &Handle<Image>) -> Option<TextureHandle> {
        let Some(image) = albedo.get() else {
            return None;
        };
        let signature = texture_signature(&image)?;
        let entry = self.textures.get(&albedo.id())?;
        (entry.signature == signature).then_some(entry.texture)
    }

    fn texture_for_asset_material(
        &mut self,
        base_texture: Option<&Handle<Image>>,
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
) -> [Option<&Handle<Image>>; PBR_TEXTURE_SLOT_COUNT] {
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

fn texture_signature(image: &Image) -> Option<MaterialTextureSignature> {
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
    image: &Image,
) -> Option<TextureHandle> {
    if !image.is_data_complete() {
        return None;
    }

    let texture_format = image_wgpu_format(image.format);
    if !gpu.features().contains(texture_format.required_features()) {
        return None;
    }

    let label = format!("material_texture_{}x{}", image.width, image.height);
    let handle = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: &label,
            size: wgpu::Extent3d {
                width: image.width,
                height: image.height,
                depth_or_array_layers: 1,
            },
            format: texture_format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            mip_level_count: image.mip_count(),
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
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
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(image.format.bytes_per_row(mip.width)),
                    rows_per_image: Some(image.format.rows_per_image(mip.height)),
                },
                wgpu::Extent3d {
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

pub(crate) fn image_wgpu_format(format: ImageFormat) -> wgpu::TextureFormat {
    match format {
        ImageFormat::Rgba8 => wgpu::TextureFormat::Rgba8UnormSrgb,
        ImageFormat::Bc7 => wgpu::TextureFormat::Bc7RgbaUnormSrgb,
        ImageFormat::Astc4x4 => wgpu::TextureFormat::Astc {
            block: wgpu::AstcBlock::B4x4,
            channel: wgpu::AstcChannel::UnormSrgb,
        },
        ImageFormat::Etc2 => wgpu::TextureFormat::Etc2Rgba8UnormSrgb,
    }
}

#[derive(Clone, Copy, Debug)]
struct ModelBindGroupEntry {
    buffer: BufferHandle,
    bind_group: BindGroupHandle,
}

/// Reusable per-entity model matrix GPU bindings.
pub struct ModelBindGroupStore {
    entries: HashMap<Entity, ModelBindGroupEntry>,
}

impl Resource for ModelBindGroupStore {}

impl ModelBindGroupStore {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    pub fn get_or_update(
        &mut self,
        entity: Entity,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        layout: BindGroupLayoutHandle,
        model_matrix: &Mat4,
    ) -> BindGroupHandle {
        if let Some(entry) = self.entries.get(&entity) {
            let cols = model_matrix.to_cols_array_2d();
            let data = bytemuck::bytes_of(&cols);
            if buffers.write(gpu, entry.buffer, 0, data).is_ok() {
                return entry.bind_group;
            }
        }

        if let Some(entry) = self.entries.remove(&entity) {
            let _ = buffers.destroy(entry.buffer);
            let _ = bind_groups.destroy_group(entry.bind_group);
        }

        let (buffer, bind_group) =
            create_model_bind_group(gpu, buffers, bind_groups, layout, model_matrix);
        self.entries
            .insert(entity, ModelBindGroupEntry { buffer, bind_group });
        bind_group
    }

    pub fn cleanup_stale(
        &mut self,
        live_entities: &HashSet<Entity>,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
    ) -> usize {
        let stale = self
            .entries
            .keys()
            .copied()
            .filter(|entity| !live_entities.contains(entity))
            .collect::<Vec<_>>();
        let count = stale.len();
        for entity in stale {
            if let Some(entry) = self.entries.remove(&entity) {
                let _ = buffers.destroy(entry.buffer);
                let _ = bind_groups.destroy_group(entry.bind_group);
            }
        }
        count
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl Default for ModelBindGroupStore {
    fn default() -> Self {
        Self::new()
    }
}

/// Multi-batch GPU-driven draw parameters (spec task #5).
///
/// Describes K distinct meshes concatenated into a single unified vertex buffer
/// and a single unified index buffer, all sharing one unlit material. Paired
/// with the `array<DrawIndexedIndirectArgs>` the multi-batch `GpuCullFeature`
/// produces, the unlit forward pass binds these unified buffers once and issues
/// ONE `multi_draw_indexed_indirect(indirect_args, 0, batch_count)`. Each
/// sub-draw's per-batch `index_count` / `first_index` / `base_vertex` /
/// `first_instance` were pre-filled into the cull's `indirect_args` (via
/// `MultiBatchArgs`), so no `index_count` patch is needed here.
#[derive(Clone, Debug)]
pub struct MultiBatchDraw {
    /// Unified vertex buffer holding every batch's vertices, concatenated.
    pub vertex_buffer: BufferHandle,
    /// Unified index buffer holding every batch's indices, concatenated.
    pub index_buffer: BufferHandle,
    /// Number of batches (= number of `multi_draw_indexed_indirect` sub-draws).
    pub batch_count: u32,
}

/// Opt-in gate for the GPU-driven instanced draw path.
///
/// When this resource is present with `enabled == true` AND the render graph
/// exposes the `instance_data` / `visible_instances` / `indirect_args` buffers
/// produced by `GpuCullFeature`, the unlit forward pass draws on the GPU-driven
/// path. When the resource is absent (the default) or disabled, the legacy
/// per-command draw loop runs unchanged, so existing pipelines are byte-identical.
///
/// Two GPU-driven variants:
/// - `batches == None` (homogeneous, #4): N instances of ONE shared mesh +
///   material via a single `draw_indexed_indirect`.
/// - `batches == Some(..)` (multi-batch, #5): K distinct meshes sharing one
///   material via a single `multi_draw_indexed_indirect`, with per-batch counts
///   computed by the GPU cull.
pub struct GpuDrivenDraw {
    pub enabled: bool,
    /// Multi-batch parameters. `None` selects the homogeneous #4 path.
    pub batches: Option<MultiBatchDraw>,
}

impl Resource for GpuDrivenDraw {}

/// Opt-in gate for the bindless multi-material GPU-driven draw (spec task #15).
///
/// A sibling flag to `GpuDrivenDraw` (kept separate so `GpuDrivenDraw` stays
/// byte-identical and the #4/#5 paths are untouched). When this resource is
/// present with `enabled == true` AND a `BindlessTextures` registry resource is
/// present AND the GPU-driven path is already active, the unlit forward pass
/// selects the `bindless_pipeline` and binds the group-5 bindless texture array.
/// Each instance then samples its own albedo from that array via its
/// `InstanceData::material_id`, so N differently-textured instances draw in ONE
/// GPU-driven call with no per-draw texture rebind. Absent the resource (the
/// default) the existing GPU-driven and legacy paths run unchanged.
pub struct BindlessDraw {
    pub enabled: bool,
}

impl Resource for BindlessDraw {}

/// ECS resource holding sorted draw lists for the current frame.
pub struct DrawLists {
    pub unlit: Vec<DrawCommand>,
    pub lit: Vec<DrawCommand>,
    pub gbuffer: Vec<DrawCommand>,
    pub stylized: Vec<DrawCommand>,
    pub transparent: Vec<DrawCommand>,
    /// Opaque PBR draws that declare extension lobes, rendered by the
    /// forward-extended opaque pass after deferred lighting. Kept out of the
    /// `gbuffer` bucket (and therefore out of the GPU-driven bindless batches,
    /// which only consume `unlit`/`lit`) so lobe materials never enter the
    /// deferred path.
    pub forward_pbr: Vec<DrawCommand>,
    /// Transmissive PBR draws (transmission lobe), rendered by the forward
    /// transmissive pass after the scene-color snapshot so refraction can
    /// sample the opaque content behind them. Depth-wise these are opaque
    /// draws (depth prepass + shadow casting stay on), not transparent ones.
    pub transmissive: Vec<DrawCommand>,
}

impl Resource for DrawLists {}

fn material_instance_key(material_id: MaterialId) -> u32 {
    let uuid = material_id.0.uuid();
    let bytes = uuid.as_bytes();
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

fn instance_data_for_command(instance_index: usize, cmd: &DrawCommand) -> InstanceData {
    let instance_key = instance_index.min(u32::MAX as usize) as u32;
    InstanceData {
        model_matrix: cmd.model_matrix.to_cols_array_2d(),
        bounds_center: cmd.bounds_center.to_array(),
        bounds_radius: cmd.bounds_radius,
        mesh_id: instance_key,
        material_id: material_instance_key(cmd.material_id),
        entity_index: cmd.entity_index,
        lod_level: 0,
        crossfade_factor: 0.0,
        _padding: [0.0; 3],
    }
}

impl DrawLists {
    pub fn new() -> Self {
        Self {
            unlit: Vec::new(),
            lit: Vec::new(),
            gbuffer: Vec::new(),
            stylized: Vec::new(),
            transparent: Vec::new(),
            forward_pbr: Vec::new(),
            transmissive: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        self.unlit.clear();
        self.lit.clear();
        self.gbuffer.clear();
        self.stylized.clear();
        self.transparent.clear();
        self.forward_pbr.clear();
        self.transmissive.clear();
    }

    /// Sort each draw list bucket by sort key.
    pub fn sort(&mut self) {
        self.unlit.sort_by_key(|cmd| cmd.sort_key);
        self.lit.sort_by_key(|cmd| cmd.sort_key);
        self.gbuffer.sort_by_key(|cmd| cmd.sort_key);
        self.stylized.sort_by_key(|cmd| cmd.sort_key);
        self.transparent.sort_by_key(|cmd| cmd.sort_key);
        self.forward_pbr.sort_by_key(|cmd| cmd.sort_key);
        self.transmissive.sort_by_key(|cmd| cmd.sort_key);
    }

    pub fn rebuild_indirect_draws(&mut self, indirect: &mut IndirectDrawBuffer) {
        indirect.clear();
        // `forward_pbr` / `transmissive` are chained last so existing draws
        // keep their indirect slots and instance indices; adding a lobe or
        // transmissive material never perturbs the byte layout of a frame
        // that has none.
        for cmd in self
            .gbuffer
            .iter_mut()
            .chain(self.unlit.iter_mut())
            .chain(self.lit.iter_mut())
            .chain(self.stylized.iter_mut())
            .chain(self.transparent.iter_mut())
            .chain(self.forward_pbr.iter_mut())
            .chain(self.transmissive.iter_mut())
        {
            cmd.indirect_args_offset = indirect.push_draw(
                cmd.entity_index,
                DrawIndexedIndirectArgs {
                    index_count: cmd.gpu_mesh.index_count,
                    instance_count: 1,
                    first_index: 0,
                    base_vertex: 0,
                    first_instance: 0,
                },
            );
        }
    }

    pub fn rebuild_instance_buffer(&self, instances: &mut InstanceBuffer) {
        instances.clear();
        for (instance_index, cmd) in self
            .gbuffer
            .iter()
            .chain(self.unlit.iter())
            .chain(self.lit.iter())
            .chain(self.stylized.iter())
            .chain(self.transparent.iter())
            .chain(self.forward_pbr.iter())
            .chain(self.transmissive.iter())
            .enumerate()
        {
            if !instances.try_push(instance_data_for_command(instance_index, cmd)) {
                break;
            }
        }
    }
}

impl Default for DrawLists {
    fn default() -> Self {
        Self::new()
    }
}

/// Create a bind group layout for per-object model matrix (group 2).
pub fn create_model_bind_group_layout(
    gpu: &GpuDevice,
    bind_groups: &mut BindGroupStore,
) -> BindGroupLayoutHandle {
    bind_groups.create_layout(
        gpu,
        &wgpu::BindGroupLayoutDescriptor {
            label: Some("model_matrix"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        },
    )
}

/// Create a model matrix buffer and bind group for a single draw command.
pub fn create_model_bind_group(
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    bind_groups: &mut BindGroupStore,
    layout: BindGroupLayoutHandle,
    model_matrix: &Mat4,
) -> (BufferHandle, BindGroupHandle) {
    let cols = model_matrix.to_cols_array_2d();
    let data = bytemuck::bytes_of(&cols);
    let buffer = buffers.create_init(
        gpu,
        "model_matrix",
        data,
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );
    let textures = TextureStore::new();
    let samplers = SamplerCache::new();
    let bind_group = bind_groups
        .create_group(
            gpu,
            layout,
            &[BindGroupEntry::Buffer {
                binding: 0,
                handle: buffer,
            }],
            buffers,
            &textures,
            &samplers,
        )
        .expect("failed to create model bind group");
    (buffer, bind_group)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampler_or_extension_texture_only_change_invalidates_same_id_cached_bind_group() {
        let first_sampler = unsafe { SamplerHandle::from_bits(1_u64 << 32) };
        let second_sampler = unsafe { SamplerHandle::from_bits((1_u64 << 32) | 1) };
        let initial_samplers = [first_sampler; PBR_TEXTURE_SLOT_COUNT];
        let initial_signature = MaterialGpuSignature::new(
            MaterialPipelineKind::Pbr,
            AlphaMode::Opaque,
            None,
            None,
            false,
            0,
            &[],
        )
        .with_sampler_handles(initial_samplers);

        let material_id = MaterialId(AssetId::new());
        let bind_group = BindGroupHandle::PLACEHOLDER;
        let mut store = MaterialBindGroupStore::new();
        store.entries.insert(
            material_id,
            MaterialBindGroupEntry {
                buffer: BufferHandle::PLACEHOLDER,
                bind_group,
                signature: initial_signature,
            },
        );
        assert_eq!(
            store.cached_bind_group(material_id, &initial_signature),
            Some(bind_group)
        );

        let mut changed_samplers = initial_samplers;
        changed_samplers[6] = second_sampler;
        let changed_signature = MaterialGpuSignature::new(
            MaterialPipelineKind::Pbr,
            AlphaMode::Opaque,
            None,
            None,
            false,
            0,
            &[],
        )
        .with_sampler_handles(changed_samplers);
        assert_eq!(
            store.cached_bind_group(material_id, &changed_signature),
            None,
            "a sampler-only material reload must rebuild the bind group"
        );

        let mut unused_shared_slot_change = initial_samplers;
        unused_shared_slot_change[12] = second_sampler;
        let normalized_signature = MaterialGpuSignature::new(
            MaterialPipelineKind::Pbr,
            AlphaMode::Opaque,
            None,
            None,
            false,
            0,
            &[],
        )
        .with_sampler_handles(unused_shared_slot_change);
        assert_eq!(
            initial_signature, normalized_signature,
            "shared slots 11-14 must use slot 11's effective sampler identity"
        );

        let first_texture = unsafe { TextureHandle::from_bits(1_u64 << 32) };
        let second_texture = unsafe { TextureHandle::from_bits((1_u64 << 32) | 1) };
        let initial_texture_signature =
            initial_signature.with_texture_handles([first_texture; PBR_TEXTURE_SLOT_COUNT]);
        store
            .entries
            .get_mut(&material_id)
            .expect("cached material")
            .signature = initial_texture_signature;
        assert_eq!(
            store.cached_bind_group(material_id, &initial_texture_signature),
            Some(bind_group)
        );

        let mut changed_textures = [first_texture; PBR_TEXTURE_SLOT_COUNT];
        changed_textures[6] = second_texture;
        let changed_texture_signature = initial_signature.with_texture_handles(changed_textures);
        assert_eq!(
            store.cached_bind_group(material_id, &changed_texture_signature),
            None,
            "an extension-texture-only material reload must rebuild the bind group"
        );
    }

    #[test]
    fn cleanup_stale_uses_all_current_material_image_signatures() {
        let missing_texture_id = AssetId::new();
        let changed_texture_id = AssetId::new();
        let changed_image = Handle::new(changed_texture_id);
        changed_image.set_loading();
        assert!(changed_image.set_loaded(Image {
            width: 1,
            height: 1,
            format: ImageFormat::Rgba8,
            data: vec![255, 255, 255, 255],
            mips: Vec::new(),
        }));
        let current_signature = texture_signature(&changed_image.get().unwrap()).unwrap();
        let material_id = MaterialId(AssetId::new());
        let mut materials = MaterialStore::new();
        materials.insert(
            material_id,
            crate::pbr::PbrMaterial {
                albedo_texture: Some(Handle::new(missing_texture_id)),
                normal_texture: Some(changed_image),
                ..Default::default()
            },
        );

        let mut store = MaterialBindGroupStore::new();
        store.textures.insert(
            missing_texture_id,
            MaterialTextureEntry {
                texture: TextureHandle::PLACEHOLDER,
                signature: MaterialTextureSignature {
                    width: 1,
                    height: 1,
                    format: 0,
                    data_hash: 1,
                },
                version: 1,
            },
        );
        store.textures.insert(
            changed_texture_id,
            MaterialTextureEntry {
                texture: TextureHandle::PLACEHOLDER,
                signature: MaterialTextureSignature {
                    data_hash: current_signature.data_hash.wrapping_add(1),
                    ..current_signature
                },
                version: 2,
            },
        );

        store.cleanup_stale(
            &HashSet::new(),
            Some(&materials),
            &mut BufferStore::new(),
            &mut BindGroupStore::new(),
            &mut TextureStore::new(),
        );

        assert!(store.textures.is_empty());

        store.textures.insert(
            changed_texture_id,
            MaterialTextureEntry {
                texture: TextureHandle::PLACEHOLDER,
                signature: current_signature,
                version: 3,
            },
        );
        store.cleanup_stale(
            &HashSet::new(),
            Some(&materials),
            &mut BufferStore::new(),
            &mut BindGroupStore::new(),
            &mut TextureStore::new(),
        );
        assert!(store.textures.contains_key(&changed_texture_id));
    }

    #[test]
    fn draw_lists_clear() {
        let mut lists = DrawLists::new();
        assert!(lists.unlit.is_empty());
        assert!(lists.lit.is_empty());
        assert!(lists.gbuffer.is_empty());
        lists.clear();
        assert!(lists.unlit.is_empty());
    }

    #[test]
    fn draw_command_prefers_vertex_buffer_override() {
        let gpu_mesh = GpuMesh {
            vertex_buffer: BufferHandle::PLACEHOLDER,
            index_buffer: BufferHandle::PLACEHOLDER,
            vertex_count: 3,
            index_count: 3,
            vertex_format: acacia_mesh::VertexFormat::Position,
        };
        let override_buffer = unsafe { BufferHandle::from_bits(1 << 32) };
        let cmd = DrawCommand {
            entity_index: 0,
            material_id: MaterialId(AssetId::NIL),
            gpu_mesh,
            vertex_buffer_override: Some(override_buffer),
            model_matrix: Mat4::IDENTITY,
            bounds_center: Vec3::ZERO,
            bounds_radius: 1.0,
            material_bind_groups: MaterialPassBindGroups::for_passes(
                MaterialPassMask::FORWARD,
                BindGroupHandle::PLACEHOLDER,
            ),
            model_bind_group: BindGroupHandle::PLACEHOLDER,
            alpha_mode: AlphaMode::Opaque,
            pipeline_kind: MaterialPipelineKind::Unlit,
            material_passes: MaterialPassMask::FORWARD,
            casts_shadows: true,
            indirect_args_offset: None,
            sort_key: SortKey::default(),
            crossfade: false,
            double_sided: false,
        };

        assert_eq!(cmd.vertex_buffer(), override_buffer);
        assert_eq!(
            cmd.material_bind_group_for(MaterialPassMask::FORWARD),
            Some(BindGroupHandle::PLACEHOLDER)
        );
        assert_eq!(cmd.material_bind_group_for(MaterialPassMask::GBUFFER), None);
    }

    #[test]
    fn rebuild_instance_buffer_uses_sorted_draw_order() {
        let gpu_mesh = GpuMesh {
            vertex_buffer: BufferHandle::PLACEHOLDER,
            index_buffer: BufferHandle::PLACEHOLDER,
            vertex_count: 3,
            index_count: 3,
            vertex_format: acacia_mesh::VertexFormat::Position,
        };
        let material_id = MaterialId(AssetId::NIL);
        let mut lists = DrawLists::new();
        lists.unlit.push(DrawCommand {
            entity_index: 7,
            material_id,
            gpu_mesh: gpu_mesh.clone(),
            vertex_buffer_override: None,
            model_matrix: Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0)),
            bounds_center: Vec3::new(4.0, 5.0, 6.0),
            bounds_radius: 2.0,
            material_bind_groups: MaterialPassBindGroups::for_passes(
                MaterialPassMask::FORWARD,
                BindGroupHandle::PLACEHOLDER,
            ),
            model_bind_group: BindGroupHandle::PLACEHOLDER,
            alpha_mode: AlphaMode::Opaque,
            pipeline_kind: MaterialPipelineKind::Unlit,
            material_passes: MaterialPassMask::FORWARD,
            casts_shadows: true,
            indirect_args_offset: None,
            sort_key: SortKey::encode(0, 10, 0, 7),
            crossfade: false,
            double_sided: false,
        });
        lists.gbuffer.push(DrawCommand {
            entity_index: 3,
            material_id,
            gpu_mesh,
            vertex_buffer_override: None,
            model_matrix: Mat4::IDENTITY,
            bounds_center: Vec3::new(8.0, 9.0, 10.0),
            bounds_radius: 4.0,
            material_bind_groups: MaterialPassBindGroups::for_passes(
                MaterialPassMask::GBUFFER,
                BindGroupHandle::PLACEHOLDER,
            ),
            model_bind_group: BindGroupHandle::PLACEHOLDER,
            alpha_mode: AlphaMode::Opaque,
            pipeline_kind: MaterialPipelineKind::Pbr,
            material_passes: MaterialPassMask::GBUFFER,
            casts_shadows: true,
            indirect_args_offset: None,
            sort_key: SortKey::encode(0, 0, 0, 3),
            crossfade: false,
            double_sided: false,
        });

        let mut instances = InstanceBuffer::new();
        lists.rebuild_instance_buffer(&mut instances);

        assert_eq!(instances.len(), 2);
        assert_eq!(instances.data()[0].entity_index, 3);
        assert_eq!(instances.data()[0].bounds_center, [8.0, 9.0, 10.0]);
        assert_eq!(instances.data()[0].bounds_radius, 4.0);
        assert_eq!(instances.data()[1].entity_index, 7);
        assert_eq!(instances.data()[1].bounds_center, [4.0, 5.0, 6.0]);
        assert_eq!(instances.data()[1].bounds_radius, 2.0);
    }

    #[test]
    fn texture_signature_includes_mip_data() {
        let mut image = Image {
            width: 2,
            height: 2,
            format: ImageFormat::Rgba8,
            data: vec![255; 16],
            mips: vec![acacia_image::ImageMip {
                width: 1,
                height: 1,
                data: vec![128; 4],
            }],
        };

        let first = texture_signature(&image).expect("valid image");
        image.mips[0].data[0] = 64;
        let second = texture_signature(&image).expect("valid image");
        assert_ne!(first.data_hash, second.data_hash);
    }

    #[test]
    fn texture_signature_rejects_incomplete_mip_data() {
        let image = Image {
            width: 4,
            height: 4,
            format: ImageFormat::Bc7,
            data: vec![0; 16],
            mips: vec![acacia_image::ImageMip {
                width: 2,
                height: 2,
                data: vec![0; 15],
            }],
        };

        assert!(texture_signature(&image).is_none());
    }

    #[test]
    fn compressed_image_formats_map_to_gpu_formats() {
        assert_eq!(
            image_wgpu_format(ImageFormat::Bc7),
            wgpu::TextureFormat::Bc7RgbaUnormSrgb
        );
        assert_eq!(
            image_wgpu_format(ImageFormat::Etc2),
            wgpu::TextureFormat::Etc2Rgba8UnormSrgb
        );
        assert_eq!(
            image_wgpu_format(ImageFormat::Astc4x4),
            wgpu::TextureFormat::Astc {
                block: wgpu::AstcBlock::B4x4,
                channel: wgpu::AstcChannel::UnormSrgb,
            }
        );
    }
}
