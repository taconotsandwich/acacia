use acacia_core::TextureColorSpace;

use super::*;
use crate::material::{
    AssetTextureSource, BaseTextureSource, LitTextureBindings, MaterialTextureBindings, MaterialTextureSources,
    PbrTextureBindings, ResolvedTextureBinding, StylizedTextureBindings, UnlitTextureBindings,
};

const BASE_TEXTURE_COLOR_SPACES: [TextureColorSpace; 1] = [TextureColorSpace::Srgb];
const PBR_TEXTURE_COLOR_SPACES: [TextureColorSpace; 10] = [
    TextureColorSpace::Srgb,
    TextureColorSpace::Linear,
    TextureColorSpace::Linear,
    TextureColorSpace::Srgb,
    TextureColorSpace::Linear,
    TextureColorSpace::Linear,
    TextureColorSpace::Srgb,
    TextureColorSpace::Srgb,
    TextureColorSpace::Linear,
    TextureColorSpace::Linear,
];
const STYLIZED_TEXTURE_COLOR_SPACES: [TextureColorSpace; 8] = [
    TextureColorSpace::Srgb,
    TextureColorSpace::Linear,
    TextureColorSpace::Srgb,
    TextureColorSpace::Linear,
    TextureColorSpace::Srgb,
    TextureColorSpace::Linear,
    TextureColorSpace::Linear,
    TextureColorSpace::Linear,
];

/// One base texture and the color space its bytes are uploaded in.
struct BaseTextureRequest<'a> {
    source: BaseTextureSource<'a>,
    color_space: TextureColorSpace,
}

pub(super) fn pipeline_texture_color_spaces(pipeline: MaterialPipelineKind) -> &'static [TextureColorSpace] {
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
        color_space: TextureColorSpace,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
        samplers: &mut SamplerCache,
        white_texture: GpuTextureId,
    ) -> ResolvedTextureBinding {
        self.resolve_asset(source, color_space, gpu, textures, samplers, white_texture)
    }

    pub(super) fn resolve_pipeline_textures(
        &mut self,
        material: &dyn Material,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
        runtime_textures: &mut RuntimeTextureRegistry,
        samplers: &mut SamplerCache,
        white_texture: GpuTextureId,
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
                    emissive: resolve(sources.emissive, color_spaces[3]),
                    clearcoat: resolve(sources.clearcoat, color_spaces[4]),
                    clearcoat_normal: resolve(sources.clearcoat_normal, color_spaces[5]),
                    sheen_color: resolve(sources.sheen_color, color_spaces[6]),
                    specular: resolve(sources.specular, color_spaces[7]),
                    transmission: resolve(sources.transmission, color_spaces[8]),
                    anisotropy: resolve(sources.anisotropy, color_spaces[9]),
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
        runtime_textures: &mut RuntimeTextureRegistry,
        samplers: &mut SamplerCache,
        white_texture: GpuTextureId,
    ) -> ResolvedTextureBinding {
        let BaseTextureRequest { source, color_space } = request;
        let (texture, ready) = if let Some(runtime) = source.runtime {
            self.texture_for_runtime_source(runtime, gpu, textures, runtime_textures, white_texture)
        } else {
            self.texture_for_asset_source(source.asset, color_space, gpu, textures, white_texture)
        };
        ResolvedTextureBinding {
            texture,
            sampler: samplers.get_or_create(gpu, &acacia_render::engine::texture_sampler_descriptor(&source.sampler)),
            ready,
        }
    }

    fn resolve_asset(
        &mut self,
        source: AssetTextureSource<'_>,
        color_space: TextureColorSpace,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
        samplers: &mut SamplerCache,
        white_texture: GpuTextureId,
    ) -> ResolvedTextureBinding {
        let (texture, ready) = self.texture_for_asset_source(source.asset, color_space, gpu, textures, white_texture);
        ResolvedTextureBinding {
            texture,
            sampler: samplers.get_or_create(gpu, &acacia_render::engine::texture_sampler_descriptor(&source.sampler)),
            ready,
        }
    }

    fn texture_for_asset_source(
        &mut self,
        texture_source: Option<&Handle<Texture>>,
        color_space: TextureColorSpace,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
        white_texture: GpuTextureId,
    ) -> (GpuTextureId, bool) {
        let Some(texture_source) = texture_source else {
            return (white_texture, false);
        };
        let Some(image) = texture_source.get() else {
            return (white_texture, false);
        };
        if !acacia_image::engine::texture_is_data_complete(&image) {
            return (white_texture, false);
        }

        let key = MaterialTextureKey::new(texture_source.id(), color_space, &image);
        if let Some(entry) = self.textures.get(&key) {
            return (entry.texture, true);
        }

        let Some(texture) =
            super::super::material_texture_upload::upload_image_texture(gpu, textures, &image, color_space)
        else {
            return (white_texture, false);
        };
        self.textures.insert(
            key,
            MaterialTextureEntry {
                texture,
                _source: image,
            },
        );
        (texture, true)
    }

    fn texture_for_runtime_source(
        &mut self,
        texture_source: GpuHandle<RuntimeTexture>,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
        runtime_textures: &mut RuntimeTextureRegistry,
        white_texture: GpuTextureId,
    ) -> (GpuTextureId, bool) {
        let Some(texture) = runtime_textures.ensure_gpu_texture(texture_source, gpu, textures) else {
            return (white_texture, false);
        };
        (texture, true)
    }

    pub(super) fn collect_live_pipeline_textures(
        material_store: Option<&MaterialStore>,
        authored_store: Option<&crate::project_material::AuthoredMaterialStore>,
    ) -> HashSet<MaterialTextureKey> {
        let mut live_textures = HashSet::new();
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
                    insert_live_texture(&mut live_textures, handle.as_ref(), texture.color_space);
                }
            }
        }
        live_textures
    }
}

fn insert_live_texture(
    live_textures: &mut HashSet<MaterialTextureKey>,
    handle: Option<&Handle<Texture>>,
    color_space: TextureColorSpace,
) {
    let Some(handle) = handle else {
        return;
    };
    let Some(image) = handle.get() else {
        return;
    };
    if acacia_image::engine::texture_is_data_complete(&image) {
        live_textures.insert(MaterialTextureKey::new(handle.id(), color_space, &image));
    }
}

fn visit_asset_sources(
    sources: MaterialTextureSources<'_>,
    mut visit: impl FnMut(Option<&Handle<Texture>>, TextureColorSpace),
) {
    match sources {
        MaterialTextureSources::Unlit(sources) => {
            visit(sources.base.asset, TextureColorSpace::Srgb);
        }
        MaterialTextureSources::Lit(sources) => {
            visit(sources.base.asset, TextureColorSpace::Srgb);
        }
        MaterialTextureSources::Pbr(sources) => {
            visit(sources.base.asset, TextureColorSpace::Srgb);
            visit(sources.normal.asset, TextureColorSpace::Linear);
            visit(sources.metallic_roughness.asset, TextureColorSpace::Linear);
            visit(sources.emissive.asset, TextureColorSpace::Srgb);
            visit(sources.clearcoat.asset, TextureColorSpace::Linear);
            visit(sources.clearcoat_normal.asset, TextureColorSpace::Linear);
            visit(sources.sheen_color.asset, TextureColorSpace::Srgb);
            visit(sources.specular.asset, TextureColorSpace::Srgb);
            visit(sources.transmission.asset, TextureColorSpace::Linear);
            visit(sources.anisotropy.asset, TextureColorSpace::Linear);
        }
        MaterialTextureSources::Stylized(sources) => {
            visit(sources.base.asset, TextureColorSpace::Srgb);
            visit(sources.normal.asset, TextureColorSpace::Linear);
            visit(sources.shade.asset, TextureColorSpace::Srgb);
            visit(sources.shade_mask.asset, TextureColorSpace::Linear);
            visit(sources.matcap.asset, TextureColorSpace::Srgb);
            visit(sources.matcap_mask.asset, TextureColorSpace::Linear);
            visit(sources.rim_mask.asset, TextureColorSpace::Linear);
            visit(sources.outline_mask.asset, TextureColorSpace::Linear);
        }
    }
}
