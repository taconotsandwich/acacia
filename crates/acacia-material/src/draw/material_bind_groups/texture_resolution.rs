use acacia_core::TextureColorSpace;

use super::*;
use crate::material::{
    AssetTextureSource, LitTextureBindings, MaterialTextureBindings, MaterialTextureSources, PbrTextureBindings,
    ResolvedTextureBinding, StylizedTextureBindings, UnlitTextureBindings,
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
        samplers: &mut SamplerCache,
        white_texture: GpuTextureId,
    ) -> MaterialTextureBindings {
        let sources = material.texture_sources();
        let color_spaces = pipeline_texture_color_spaces(sources.pipeline_kind());
        let mut resolve = |source, slot: usize| {
            self.resolve_asset(source, color_spaces[slot], gpu, textures, samplers, white_texture)
        };
        match sources {
            MaterialTextureSources::Unlit(sources) => MaterialTextureBindings::Unlit(UnlitTextureBindings {
                base: resolve(sources.base, 0),
            }),
            MaterialTextureSources::Lit(sources) => MaterialTextureBindings::Lit(LitTextureBindings {
                base: resolve(sources.base, 0),
            }),
            MaterialTextureSources::Pbr(sources) => MaterialTextureBindings::Pbr(PbrTextureBindings {
                base: resolve(sources.base, 0),
                normal: resolve(sources.normal, 1),
                metallic_roughness: resolve(sources.metallic_roughness, 2),
                emissive: resolve(sources.emissive, 3),
                clearcoat: resolve(sources.clearcoat, 4),
                clearcoat_normal: resolve(sources.clearcoat_normal, 5),
                sheen_color: resolve(sources.sheen_color, 6),
                specular: resolve(sources.specular, 7),
                transmission: resolve(sources.transmission, 8),
                anisotropy: resolve(sources.anisotropy, 9),
            }),
            MaterialTextureSources::Stylized(sources) => MaterialTextureBindings::Stylized(StylizedTextureBindings {
                base: resolve(sources.base, 0),
                normal: resolve(sources.normal, 1),
                shade: resolve(sources.shade, 2),
                shade_mask: resolve(sources.shade_mask, 3),
                matcap: resolve(sources.matcap, 4),
                matcap_mask: resolve(sources.matcap_mask, 5),
                rim_mask: resolve(sources.rim_mask, 6),
                outline_mask: resolve(sources.outline_mask, 7),
            }),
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

    pub(super) fn texture_for_asset_source(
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

    pub(super) fn collect_live_pipeline_textures(users: TextureUsers<'_>) -> HashSet<MaterialTextureKey> {
        let mut live_textures = HashSet::new();
        if let Some(materials) = users.materials {
            for (_, material) in materials.iter() {
                visit_asset_sources(material.texture_sources(), |source, color_space| {
                    insert_live_texture(&mut live_textures, source, color_space);
                });
                if let Some(material) = material
                    .as_any()
                    .downcast_ref::<crate::shader_graph::ShaderGraphMaterial>()
                    && let Some(reflection) = material.reflection()
                {
                    for texture in &reflection.textures {
                        insert_live_texture(
                            &mut live_textures,
                            material.texture_handle(&texture.name),
                            texture.color_space,
                        );
                    }
                }
            }
        }
        if let Some(authored) = users.authored {
            for (_, material) in authored.iter() {
                for (texture, handle) in acacia_render::engine::material_instance_textures(&material.instance)
                    .iter()
                    .zip(&material.textures)
                {
                    insert_live_texture(&mut live_textures, handle.as_ref(), texture.color_space);
                }
            }
        }
        if let Some(objects) = users.objects {
            for (handle, color_space) in objects.asset_textures() {
                insert_live_texture(&mut live_textures, Some(handle), color_space);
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
