use std::sync::Arc;

use super::*;
use crate::material::{
    AssetTextureSource, BaseTextureSource, LitTextureBindings, MaterialTextureBindings,
    MaterialTextureSources, PbrTextureBindings, ResolvedTextureBinding, StylizedTextureBindings,
    UnlitTextureBindings,
};

const BASE_TEXTURE_COLOR_SPACES: [UploadColorSpace; 1] = [UploadColorSpace::Srgb];
const PBR_TEXTURE_COLOR_SPACES: [UploadColorSpace; 15] = [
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
const STYLIZED_TEXTURE_COLOR_SPACES: [UploadColorSpace; 8] = [
    UploadColorSpace::Srgb,
    UploadColorSpace::Linear,
    UploadColorSpace::Srgb,
    UploadColorSpace::Linear,
    UploadColorSpace::Srgb,
    UploadColorSpace::Linear,
    UploadColorSpace::Linear,
    UploadColorSpace::Linear,
];

/// One base texture and the color space its bytes are uploaded in.
struct BaseTextureRequest<'a> {
    source: BaseTextureSource<'a>,
    color_space: UploadColorSpace,
}

pub(super) fn pipeline_texture_color_spaces(
    pipeline: MaterialPipelineKind,
) -> &'static [UploadColorSpace] {
    match pipeline {
        MaterialPipelineKind::Unlit | MaterialPipelineKind::Lit => &BASE_TEXTURE_COLOR_SPACES,
        MaterialPipelineKind::Pbr => &PBR_TEXTURE_COLOR_SPACES,
        MaterialPipelineKind::Stylized => &STYLIZED_TEXTURE_COLOR_SPACES,
    }
}

impl MaterialBindGroupStore {
    pub(crate) fn resolve_authored_texture(
        &mut self,
        source: AssetTextureSource<'_>,
        color_space: UploadColorSpace,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
        samplers: &mut SamplerCache,
        white_texture: TextureHandle,
    ) -> ResolvedTextureBinding {
        self.resolve_asset(source, color_space, gpu, textures, samplers, white_texture)
    }

    pub(super) fn resolve_pipeline_textures(
        &mut self,
        material: &dyn Material,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
        runtime_textures: &mut Tex2DRegistry,
        samplers: &mut SamplerCache,
        white_texture: TextureHandle,
    ) -> MaterialTextureBindings {
        match material.texture_sources() {
            MaterialTextureSources::Unlit(sources) => {
                let color_spaces = pipeline_texture_color_spaces(MaterialPipelineKind::Unlit);
                MaterialTextureBindings::Unlit(UnlitTextureBindings {
                    base: self.resolve_base(
                        BaseTextureRequest {
                            source: sources.base,
                            color_space: color_spaces[0],
                        },
                        gpu,
                        textures,
                        runtime_textures,
                        samplers,
                        white_texture,
                    ),
                })
            }
            MaterialTextureSources::Lit(sources) => {
                let color_spaces = pipeline_texture_color_spaces(MaterialPipelineKind::Lit);
                MaterialTextureBindings::Lit(LitTextureBindings {
                    base: self.resolve_base(
                        BaseTextureRequest {
                            source: sources.base,
                            color_space: color_spaces[0],
                        },
                        gpu,
                        textures,
                        runtime_textures,
                        samplers,
                        white_texture,
                    ),
                })
            }
            MaterialTextureSources::Pbr(sources) => {
                let color_spaces = pipeline_texture_color_spaces(MaterialPipelineKind::Pbr);
                let base = self.resolve_base(
                    BaseTextureRequest {
                        source: sources.base,
                        color_space: color_spaces[0],
                    },
                    gpu,
                    textures,
                    runtime_textures,
                    samplers,
                    white_texture,
                );
                let mut resolve = |source, color_space| {
                    self.resolve_asset(source, color_space, gpu, textures, samplers, white_texture)
                };
                MaterialTextureBindings::Pbr(PbrTextureBindings {
                    base,
                    normal: resolve(sources.normal, color_spaces[1]),
                    metallic_roughness: resolve(sources.metallic_roughness, color_spaces[2]),
                    occlusion: resolve(sources.occlusion, color_spaces[3]),
                    emissive: resolve(sources.emissive, color_spaces[4]),
                    alpha: resolve(sources.alpha, color_spaces[5]),
                    clearcoat: resolve(sources.clearcoat, color_spaces[6]),
                    clearcoat_roughness: resolve(sources.clearcoat_roughness, color_spaces[7]),
                    clearcoat_normal: resolve(sources.clearcoat_normal, color_spaces[8]),
                    sheen_color: resolve(sources.sheen_color, color_spaces[9]),
                    sheen_roughness: resolve(sources.sheen_roughness, color_spaces[10]),
                    specular: resolve(sources.specular, color_spaces[11]),
                    transmission: resolve(sources.transmission, color_spaces[12]),
                    thickness: resolve(sources.thickness, color_spaces[13]),
                    anisotropy: resolve(sources.anisotropy, color_spaces[14]),
                })
            }
            MaterialTextureSources::Stylized(sources) => {
                let color_spaces = pipeline_texture_color_spaces(MaterialPipelineKind::Stylized);
                let base = self.resolve_base(
                    BaseTextureRequest {
                        source: sources.base,
                        color_space: color_spaces[0],
                    },
                    gpu,
                    textures,
                    runtime_textures,
                    samplers,
                    white_texture,
                );
                let mut resolve = |source, color_space| {
                    self.resolve_asset(source, color_space, gpu, textures, samplers, white_texture)
                };
                MaterialTextureBindings::Stylized(StylizedTextureBindings {
                    base,
                    normal: resolve(sources.normal, color_spaces[1]),
                    shade: resolve(sources.shade, color_spaces[2]),
                    shade_mask: resolve(sources.shade_mask, color_spaces[3]),
                    matcap: resolve(sources.matcap, color_spaces[4]),
                    matcap_mask: resolve(sources.matcap_mask, color_spaces[5]),
                    rim_mask: resolve(sources.rim_mask, color_spaces[6]),
                    outline_mask: resolve(sources.outline_mask, color_spaces[7]),
                })
            }
        }
    }

    fn resolve_base(
        &mut self,
        request: BaseTextureRequest<'_>,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
        runtime_textures: &mut Tex2DRegistry,
        samplers: &mut SamplerCache,
        white_texture: TextureHandle,
    ) -> ResolvedTextureBinding {
        let BaseTextureRequest {
            source,
            color_space,
        } = request;
        let (texture, ready, version) = if let Some(runtime) = source.runtime {
            self.texture_for_runtime_source(runtime, gpu, textures, runtime_textures, white_texture)
        } else {
            self.texture_for_asset_source(source.asset, color_space, gpu, textures, white_texture)
        };
        ResolvedTextureBinding {
            texture,
            sampler: samplers.get_or_create(gpu, &source.sampler.descriptor()),
            asset_id: source.asset.map(Handle::id),
            runtime_id: source.runtime.map(GpuHandle::to_bits),
            ready,
            version,
        }
    }

    fn resolve_asset(
        &mut self,
        source: AssetTextureSource<'_>,
        color_space: UploadColorSpace,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
        samplers: &mut SamplerCache,
        white_texture: TextureHandle,
    ) -> ResolvedTextureBinding {
        let (texture, ready, version) =
            self.texture_for_asset_source(source.asset, color_space, gpu, textures, white_texture);
        ResolvedTextureBinding {
            texture,
            sampler: samplers.get_or_create(gpu, &source.sampler.descriptor()),
            asset_id: source.asset.map(Handle::id),
            runtime_id: None,
            ready,
            version,
        }
    }

    fn texture_for_asset_source(
        &mut self,
        texture_source: Option<&Handle<Texture>>,
        color_space: UploadColorSpace,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
        white_texture: TextureHandle,
    ) -> (TextureHandle, bool, u64) {
        let Some(texture_source) = texture_source else {
            return (white_texture, false, 0);
        };
        let Some(image) = texture_source.get() else {
            return (white_texture, false, 0);
        };
        if !image.is_data_complete() {
            return (white_texture, false, 0);
        }

        let key = MaterialTextureKey::new(texture_source.id(), color_space);
        if let Some(entry) = self.textures.get(&key) {
            if Arc::ptr_eq(&entry.source, &image) {
                return (entry.texture, true, entry.version);
            }
        }

        if let Some(entry) = self.textures.remove(&key) {
            let _ = textures.destroy(entry.texture);
        }

        let Some(texture) = super::super::material_texture_upload::upload_image_texture(
            gpu,
            textures,
            &image,
            color_space,
        ) else {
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

    fn texture_for_runtime_source(
        &mut self,
        texture_source: GpuHandle<RuntimeTexture>,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
        runtime_textures: &mut Tex2DRegistry,
        white_texture: TextureHandle,
    ) -> (TextureHandle, bool, u64) {
        let Some(texture) = runtime_textures.ensure_gpu_texture(texture_source, gpu, textures)
        else {
            return (white_texture, false, 0);
        };
        (texture, true, texture_source.to_bits())
    }

    pub(super) fn collect_live_pipeline_textures(
        material_store: Option<&MaterialStore>,
        authored_store: Option<&crate::project_material::AuthoredMaterialStore>,
    ) -> HashMap<MaterialTextureKey, Arc<Texture>> {
        let mut live_textures = HashMap::new();
        if let Some(material_store) = material_store {
            for (_, material) in material_store.iter() {
                visit_asset_sources(material.texture_sources(), |source, color_space| {
                    insert_live_texture(&mut live_textures, source, color_space);
                });
            }
        }
        if let Some(authored_store) = authored_store {
            for (_, material) in authored_store.iter() {
                for (texture, handle) in material.instance.textures.iter().zip(&material.textures) {
                    insert_live_texture(
                        &mut live_textures,
                        handle.as_ref(),
                        match texture.color_space {
                            crate::MaterialTextureColorSpace::Srgb => UploadColorSpace::Srgb,
                            crate::MaterialTextureColorSpace::Linear => UploadColorSpace::Linear,
                        },
                    );
                }
            }
        }
        live_textures
    }
}

fn insert_live_texture(
    live_textures: &mut HashMap<MaterialTextureKey, Arc<Texture>>,
    handle: Option<&Handle<Texture>>,
    color_space: UploadColorSpace,
) {
    let Some(handle) = handle else {
        return;
    };
    let Some(image) = handle.get() else {
        return;
    };
    if image.is_data_complete() {
        live_textures.insert(MaterialTextureKey::new(handle.id(), color_space), image);
    }
}

fn visit_asset_sources(
    sources: MaterialTextureSources<'_>,
    mut visit: impl FnMut(Option<&Handle<Texture>>, UploadColorSpace),
) {
    match sources {
        MaterialTextureSources::Unlit(sources) => {
            visit(sources.base.asset, UploadColorSpace::Srgb);
        }
        MaterialTextureSources::Lit(sources) => {
            visit(sources.base.asset, UploadColorSpace::Srgb);
        }
        MaterialTextureSources::Pbr(sources) => {
            visit(sources.base.asset, UploadColorSpace::Srgb);
            visit(sources.normal.asset, UploadColorSpace::Linear);
            visit(sources.metallic_roughness.asset, UploadColorSpace::Linear);
            visit(sources.occlusion.asset, UploadColorSpace::Linear);
            visit(sources.emissive.asset, UploadColorSpace::Srgb);
            visit(sources.alpha.asset, UploadColorSpace::Linear);
            visit(sources.clearcoat.asset, UploadColorSpace::Linear);
            visit(sources.clearcoat_roughness.asset, UploadColorSpace::Linear);
            visit(sources.clearcoat_normal.asset, UploadColorSpace::Linear);
            visit(sources.sheen_color.asset, UploadColorSpace::Srgb);
            visit(sources.sheen_roughness.asset, UploadColorSpace::Linear);
            visit(sources.specular.asset, UploadColorSpace::Srgb);
            visit(sources.transmission.asset, UploadColorSpace::Linear);
            visit(sources.thickness.asset, UploadColorSpace::Linear);
            visit(sources.anisotropy.asset, UploadColorSpace::Linear);
        }
        MaterialTextureSources::Stylized(sources) => {
            visit(sources.base.asset, UploadColorSpace::Srgb);
            visit(sources.normal.asset, UploadColorSpace::Linear);
            visit(sources.shade.asset, UploadColorSpace::Srgb);
            visit(sources.shade_mask.asset, UploadColorSpace::Linear);
            visit(sources.matcap.asset, UploadColorSpace::Srgb);
            visit(sources.matcap_mask.asset, UploadColorSpace::Linear);
            visit(sources.rim_mask.asset, UploadColorSpace::Linear);
            visit(sources.outline_mask.asset, UploadColorSpace::Linear);
        }
    }
}
