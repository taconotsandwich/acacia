//! ufbx scene -> [`ModelDocument`] translation.
//!
//! [`build_document`] walks a ufbx [`Scene`] (already normalized by the importer's
//! [`ufbx::LoadOpts`]: right-handed Y-up target axes, unit scale baked into node
//! transforms, geometry transforms resolved to helper nodes, missing normals
//! generated) and produces the format-neutral [`ModelDocument`] the shared
//! emitter consumes. All FBX-specific decisions live here; the emitter owns the
//! mapping from the document to Acacia assets.
//!
//! Geometry is emitted in its original object space because the importer selects
//! `SpaceConversion::AdjustTransforms` -- the axis/unit conversion is folded into
//! each node's local transform, so vertex positions, normals, and blend-shape
//! deltas are copied through unchanged.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use acacia_model_import::{
    CameraProjection, ColorSpace, MaterialCore, MaterialExt, MaterialPipeline, MaterialSamplers,
    MaterialTextures, ModelAnimation, ModelBoneTrack, ModelBoneTransform, ModelCamera,
    ModelDocument, ModelInfluence, ModelInterpolation, ModelKeyframe, ModelLight, ModelMaterial,
    ModelMesh, ModelMorph, ModelMorphTrack, ModelNode, ModelSkeleton, ModelSkin, ModelTexture,
    ModelTransform, NodeAttachment, SamplerWrap, TextureBinding, TextureColorSpacePolicy,
    TextureSampler, TextureSource,
};
use glam::{Mat4, Quat, Vec3, Vec4};
use ufbx::{
    BakeOpts, BlendChannel, BlendShape, Camera, Light, Material, MaterialMap, Mesh, Node, Scene,
    Texture, WrapMode,
};

use crate::settings::ResolvedSettings;

/// Raw bytes for textures ufbx referenced but did not embed, keyed by the ufbx
/// texture `element_id`. OBJ/MTL maps (`map_Kd`, ...) name external image files
/// that ufbx does not read during an in-memory load, so the frontend never sees
/// their content; the OBJ importer resolves and reads them and hands them here so
/// the shared texture path can embed them exactly like a glTF external image.
/// The FBX importer passes an empty map.
pub type ExternalTextures = HashMap<u32, ExternalTexture>;

/// One externally-resolved texture: the encoded image bytes plus the original
/// file name used to choose the emitted sub-asset's extension.
pub struct ExternalTexture {
    pub bytes: Vec<u8>,
    pub suggested_name: Option<String>,
}

/// Translate a normalized ufbx scene into a [`ModelDocument`].
///
/// `diagnostics_name` labels the emitted diagnostics sub-asset (`fbx-import` or
/// `obj-import`). `external_textures` supplies bytes for texture references ufbx
/// could not read itself (see [`ExternalTextures`]).
pub fn build_document(
    scene: &Scene,
    settings: &ResolvedSettings,
    diagnostics_name: &str,
    external_textures: &ExternalTextures,
) -> ModelDocument {
    let mut builder = Builder::new(scene, settings, diagnostics_name, external_textures);
    builder.build_materials();
    builder.build_skeleton();
    builder.build_nodes();
    builder.bind_skeleton_nodes();
    builder.build_animations();
    builder.build_diagnostics();
    builder.doc
}

/// The list of external texture files a scene references, normalized, sorted,
/// and de-duplicated. Backs `crate::fbx_importer::referenced_external_files`.
pub fn referenced_texture_files(scene: &Scene) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    for texture in &scene.textures {
        let reference = texture_reference(texture);
        if !reference.trim().is_empty() {
            files.push(reference);
        }
    }
    files.sort();
    files.dedup();
    files
}

/// The subset of [`referenced_texture_files`] whose bytes are not embedded in
/// the source. Only these name a real file on disk the import depends on, so
/// they are the ones the dirty-tracking fingerprint must hash. Textures ufbx
/// embeds (non-empty `content`, e.g. binary FBX with baked media) carry no
/// external file and are skipped.
pub fn referenced_external_texture_files(scene: &Scene) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    for texture in &scene.textures {
        if !texture.content.is_empty() {
            continue;
        }
        let reference = texture_reference(texture);
        if !reference.trim().is_empty() {
            files.push(reference);
        }
    }
    files.sort();
    files.dedup();
    files
}

/// Join a (possibly backslash-separated) reference against `base`, passing
/// absolute references through unchanged. Empty references yield `None`. Shared
/// by the OBJ and FBX frontends so texture references resolve to filesystem
/// paths the same way in `import` and in dirty-tracking discovery.
pub fn resolve_relative(base: Option<&Path>, reference: &str) -> Option<PathBuf> {
    let reference = reference.trim().replace('\\', "/");
    if reference.is_empty() {
        return None;
    }
    let path = Path::new(&reference);
    if path.is_absolute() {
        Some(path.to_path_buf())
    } else {
        base.map(|base| base.join(path))
    }
}

struct Builder<'a> {
    scene: &'a Scene,
    settings: &'a ResolvedSettings,
    /// Diagnostics sub-asset label (`fbx-import` / `obj-import`).
    diagnostics_name: &'a str,
    /// Bytes for texture references ufbx did not embed (OBJ external images).
    external_textures: &'a ExternalTextures,
    doc: ModelDocument,
    /// ufbx material `element_id` -> `doc.materials` index.
    material_index: HashMap<u32, usize>,
    /// Resolved project asset -> `doc.textures` index.
    texture_by_asset: HashMap<AssetId, usize>,
    /// Embedded ufbx texture `element_id` -> `doc.textures` index.
    texture_by_embedded: HashMap<u32, usize>,
    /// Bone node `element_id` -> skeleton bone index.
    bone_index: HashMap<u32, u16>,
    /// ufbx node `element_id` -> primary `doc.nodes` index.
    node_index: HashMap<u32, usize>,
    /// ufbx mesh `element_id` -> its per-material split `doc.meshes` indices.
    mesh_cache: HashMap<u32, Vec<usize>>,
    /// ufbx mesh `element_id` -> per-control-point skin influences.
    cp_influences_cache: HashMap<u32, Vec<Vec<(u16, f32)>>>,
}

impl<'a> Builder<'a> {
    fn new(
        scene: &'a Scene,
        settings: &'a ResolvedSettings,
        diagnostics_name: &'a str,
        external_textures: &'a ExternalTextures,
    ) -> Self {
        Self {
            scene,
            settings,
            diagnostics_name,
            external_textures,
            doc: ModelDocument::default(),
            material_index: HashMap::new(),
            texture_by_asset: HashMap::new(),
            texture_by_embedded: HashMap::new(),
            bone_index: HashMap::new(),
            node_index: HashMap::new(),
            mesh_cache: HashMap::new(),
            cp_influences_cache: HashMap::new(),
        }
    }

    // -- Materials -------------------------------------------------------

    fn build_materials(&mut self) {
        if !self.settings.import_materials {
            return;
        }
        let scene = self.scene;
        let mut materials: Vec<&Material> = (&scene.materials).into_iter().collect();
        materials.sort_by_key(|m| m.element.element_id);
        for material in materials {
            let model = self.material_to_model(material);
            let index = self.doc.materials.len();
            self.material_index
                .insert(material.element.element_id, index);
            self.doc.materials.push(model);
        }
    }

    fn material_to_model(&mut self, material: &Material) -> ModelMaterial {
        let settings = self.settings;
        let name = clean_str(material.element.name.as_ref());
        let over = settings.material_settings(&name).cloned();
        let pbr = &material.pbr;

        let mut base_color = if pbr.base_color.has_value {
            let c = pbr.base_color.value_vec4;
            [c.x as f32, c.y as f32, c.z as f32, 1.0]
        } else {
            [0.8, 0.8, 0.8, 1.0]
        };
        base_color[3] = if pbr.opacity.has_value {
            (pbr.opacity.value_vec4.x as f32).clamp(0.0, 1.0)
        } else {
            1.0
        };
        if let Some(color) = over.as_ref().and_then(|o| o.base_color) {
            base_color = color;
        }

        let default_alpha_mode = if base_color[3] < 0.999 {
            "blend"
        } else {
            "opaque"
        };
        let alpha_mode = over
            .as_ref()
            .and_then(|o| o.alpha_mode.clone())
            .unwrap_or_else(|| default_alpha_mode.to_string());
        let uv_slots = [
            ("base_color", &pbr.base_color),
            ("normal", &pbr.normal_map),
            ("metallic_roughness", &pbr.metalness),
            ("occlusion", &pbr.ambient_occlusion),
            ("emissive", &pbr.emission_color),
            ("alpha", &pbr.opacity),
            ("specular_factor", &pbr.specular_factor),
            ("specular_color", &pbr.specular_color),
            ("transmission", &pbr.transmission_factor),
            ("clearcoat", &pbr.coat_factor),
            ("clearcoat_roughness", &pbr.coat_roughness),
            ("clearcoat_normal", &pbr.coat_normal),
            ("sheen_color", &pbr.sheen_color),
            ("sheen_roughness", &pbr.sheen_roughness),
            ("anisotropy", &pbr.specular_anisotropy),
        ];
        let uv_transforms: Vec<_> = uv_slots
            .iter()
            .map(|(slot, map)| (*slot, self.read_material_uv_transform(&name, slot, map)))
            .collect();
        let (shared_uv_slot, base_uv) = uv_transforms
            .iter()
            .find_map(|(slot, transform)| (*transform).map(|transform| (*slot, transform)))
            .unwrap_or(("base_color", MaterialUvTransform::default()));
        let tiling = over
            .as_ref()
            .and_then(|o| o.tiling)
            .unwrap_or(base_uv.tiling);
        let offset = over
            .as_ref()
            .and_then(|o| o.offset)
            .unwrap_or(base_uv.offset);
        self.diagnose_uv_transform_divergence(&name, shared_uv_slot, base_uv, &uv_transforms);

        let core = match settings.pipeline {
            MaterialPipeline::Pbr => {
                let metallic = over.as_ref().and_then(|o| o.metallic).unwrap_or_else(|| {
                    if pbr.metalness.has_value {
                        (pbr.metalness.value_vec4.x as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    }
                });
                let roughness = over.as_ref().and_then(|o| o.roughness).unwrap_or_else(|| {
                    if pbr.roughness.has_value {
                        (pbr.roughness.value_vec4.x as f32).clamp(0.04, 1.0)
                    } else {
                        0.5
                    }
                });
                let emissive_color =
                    over.as_ref()
                        .and_then(|o| o.emissive_color)
                        .unwrap_or_else(|| {
                            if pbr.emission_color.has_value {
                                let c = pbr.emission_color.value_vec4;
                                [c.x as f32, c.y as f32, c.z as f32]
                            } else {
                                [0.0, 0.0, 0.0]
                            }
                        });
                MaterialCore::Pbr {
                    metallic,
                    roughness,
                    emissive_color,
                }
            }
            MaterialPipeline::Unlit => MaterialCore::Unlit,
            MaterialPipeline::Stylized => {
                let o = over.as_ref();
                MaterialCore::Stylized {
                    shade_color: o
                        .and_then(|o| o.shade_color)
                        .unwrap_or([0.72, 0.68, 0.82, 1.0]),
                    rim_color: o
                        .and_then(|o| o.rim_color)
                        .unwrap_or([0.85, 0.78, 1.0, 1.0]),
                    outline_color: o
                        .and_then(|o| o.outline_color)
                        .unwrap_or([0.025, 0.023, 0.032, 1.0]),
                    shadow_strength: o.and_then(|o| o.shadow_strength).unwrap_or(0.45),
                    shadow_threshold: o.and_then(|o| o.shadow_threshold).unwrap_or(0.55),
                    shadow_softness: o.and_then(|o| o.shadow_softness).unwrap_or(0.08),
                    matcap_strength: o.and_then(|o| o.matcap_strength).unwrap_or(0.0),
                    rim_strength: o.and_then(|o| o.rim_strength).unwrap_or(0.08),
                    rim_width: o.and_then(|o| o.rim_width).unwrap_or(1.8),
                    outline_width: o.and_then(|o| o.outline_width).unwrap_or(0.0),
                }
            }
        };

        let mut textures = MaterialTextures::default();
        let mut samplers = MaterialSamplers::default();
        let (albedo, albedo_sampler) = self.resolve_slot(
            over.as_ref().and_then(|o| o.albedo_texture),
            &pbr.base_color,
            ColorSpace::Srgb,
        );
        textures.albedo = albedo;
        samplers.base_color = albedo_sampler;
        match settings.pipeline {
            MaterialPipeline::Pbr => {
                let (normal, normal_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.normal_texture),
                    &pbr.normal_map,
                    ColorSpace::Linear,
                );
                textures.normal = normal;
                samplers.normal = normal_sampler;
                let (metallic_roughness, metallic_roughness_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.metallic_roughness_texture),
                    &pbr.metalness,
                    ColorSpace::Linear,
                );
                textures.metallic_roughness = metallic_roughness;
                samplers.metallic_roughness = metallic_roughness_sampler;
                let (occlusion, occlusion_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.occlusion_texture),
                    &pbr.ambient_occlusion,
                    ColorSpace::Linear,
                );
                textures.occlusion = occlusion;
                samplers.occlusion = occlusion_sampler;
                let (emissive, emissive_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.emissive_texture),
                    &pbr.emission_color,
                    ColorSpace::Srgb,
                );
                textures.emissive = emissive;
                samplers.emissive = emissive_sampler;
                let (alpha, alpha_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.alpha_texture),
                    &pbr.opacity,
                    ColorSpace::Linear,
                );
                textures.alpha = alpha;
                samplers.alpha = alpha_sampler;
            }
            MaterialPipeline::Unlit => {}
            MaterialPipeline::Stylized => {
                let (normal, normal_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.normal_texture),
                    &pbr.normal_map,
                    ColorSpace::Linear,
                );
                textures.normal = normal;
                samplers.normal = normal_sampler;
                textures.shade = over
                    .as_ref()
                    .and_then(|o| o.shade_texture)
                    .map(|id| self.bind_resolved(id));
                textures.shade_mask = over
                    .as_ref()
                    .and_then(|o| o.shade_mask_texture)
                    .map(|id| self.bind_resolved(id));
                textures.matcap = over
                    .as_ref()
                    .and_then(|o| o.matcap_texture)
                    .map(|id| self.bind_resolved(id));
                textures.matcap_mask = over
                    .as_ref()
                    .and_then(|o| o.matcap_mask_texture)
                    .map(|id| self.bind_resolved(id));
            }
        }

        let mut ext = MaterialExt {
            samplers,
            ..MaterialExt::default()
        };
        if base_uv.rotation != 0.0 {
            ext.uv_rotation = Some(base_uv.rotation);
        }
        ext.double_sided = match settings.pipeline {
            MaterialPipeline::Stylized => over.as_ref().and_then(|o| o.double_sided).or(Some(true)),
            _ => over.as_ref().and_then(|o| o.double_sided).or(material
                .features
                .double_sided
                .enabled
                .then_some(true)),
        };

        if let MaterialPipeline::Pbr = settings.pipeline {
            // PBR always carries an emissive strength, matching the previous
            // importer which wrote the key unconditionally.
            ext.emissive_strength = Some(
                over.as_ref()
                    .and_then(|o| o.emissive_strength)
                    .unwrap_or_else(|| {
                        if pbr.emission_factor.has_value {
                            (pbr.emission_factor.value_vec4.x as f32).max(0.0)
                        } else {
                            1.0
                        }
                    }),
            );

            let features = &material.features;
            if features.ior.enabled && pbr.specular_ior.has_value {
                ext.ior = Some(pbr.specular_ior.value_vec4.x as f32);
            }
            if features.specular.enabled {
                if pbr.specular_factor.has_value {
                    ext.specular = Some(pbr.specular_factor.value_vec4.x as f32);
                }
                if pbr.specular_color.has_value {
                    let color = pbr.specular_color.value_vec4;
                    ext.specular_color = Some([color.x as f32, color.y as f32, color.z as f32]);
                }
                let factor_source = material_map_texture_id(&pbr.specular_factor);
                let color_source = material_map_texture_id(&pbr.specular_color);
                let same_source = factor_source.is_some() && factor_source == color_source;
                let (factor_texture, factor_sampler, color_texture, color_sampler) = if same_source
                {
                    let factor_sampler = pbr
                        .specular_factor
                        .texture
                        .as_ref()
                        .map(|texture| texture_sampler(texture.as_ref()));
                    let (combined, color_sampler) =
                        self.resolve_index(&pbr.specular_color, ColorSpace::Srgb);
                    let factor_sampler = combined.and(factor_sampler);
                    (combined, factor_sampler, combined, color_sampler)
                } else {
                    let (factor_texture, factor_sampler) =
                        self.resolve_index(&pbr.specular_factor, ColorSpace::Linear);
                    let (color_texture, color_sampler) =
                        self.resolve_index(&pbr.specular_color, ColorSpace::Srgb);
                    (factor_texture, factor_sampler, color_texture, color_sampler)
                };
                ext.specular_texture = factor_texture;
                ext.specular_color_texture = color_texture;
                ext.samplers.specular = if color_texture.is_some() {
                    color_sampler
                } else {
                    factor_sampler
                };
                if factor_texture.is_some()
                    && color_texture.is_some()
                    && factor_sampler != color_sampler
                {
                    self.doc.diagnostics.push(format!(
                        "material '{name}': FBX specular factor and color textures use different \
                         samplers; Acacia's combined specular slot uses the color texture sampler"
                    ));
                }
                if factor_source
                    .zip(color_source)
                    .is_some_and(|(factor, color)| factor != color)
                {
                    self.doc.diagnostics.push(format!(
                        "material '{name}': FBX specular factor and color maps reference distinct \
                         source textures; Acacia's combined specular slot uses the color map's \
                         RGB and ignores the factor map's alpha"
                    ));
                }
            }
            if features.transmission.enabled && pbr.transmission_factor.has_value {
                ext.transmission = Some(pbr.transmission_factor.value_vec4.x as f32);
                let (texture, sampler) =
                    self.resolve_index(&pbr.transmission_factor, ColorSpace::Linear);
                ext.transmission_texture = texture;
                ext.samplers.transmission = sampler;
                if pbr.transmission_color.has_value {
                    let c = pbr.transmission_color.value_vec4;
                    ext.attenuation_color = Some([c.x as f32, c.y as f32, c.z as f32]);
                }
                if pbr.transmission_depth.has_value {
                    ext.attenuation_distance = Some(pbr.transmission_depth.value_vec4.x as f32);
                }
            }
            if features.coat.enabled && pbr.coat_factor.has_value {
                ext.clearcoat = Some(pbr.coat_factor.value_vec4.x as f32);
                let (texture, sampler) = self.resolve_index(&pbr.coat_factor, ColorSpace::Linear);
                ext.clearcoat_texture = texture;
                ext.samplers.clearcoat = sampler;
                if pbr.coat_roughness.has_value {
                    ext.clearcoat_roughness = Some(pbr.coat_roughness.value_vec4.x as f32);
                }
                let (texture, sampler) =
                    self.resolve_index(&pbr.coat_roughness, ColorSpace::Linear);
                ext.clearcoat_roughness_texture = texture;
                ext.samplers.clearcoat_roughness = sampler;
                let (texture, sampler) = self.resolve_index(&pbr.coat_normal, ColorSpace::Linear);
                ext.clearcoat_normal_texture = texture;
                ext.samplers.clearcoat_normal = sampler;
            }
            if features.sheen.enabled && pbr.sheen_color.has_value {
                let c = pbr.sheen_color.value_vec4;
                ext.sheen_color = Some([c.x as f32, c.y as f32, c.z as f32]);
                let (texture, sampler) = self.resolve_index(&pbr.sheen_color, ColorSpace::Srgb);
                ext.sheen_color_texture = texture;
                ext.samplers.sheen_color = sampler;
                if pbr.sheen_roughness.has_value {
                    ext.sheen_roughness = Some(pbr.sheen_roughness.value_vec4.x as f32);
                }
                let (texture, sampler) =
                    self.resolve_index(&pbr.sheen_roughness, ColorSpace::Linear);
                ext.sheen_roughness_texture = texture;
                ext.samplers.sheen_roughness = sampler;
            }
            let (anisotropy_texture, anisotropy_sampler) =
                self.resolve_index(&pbr.specular_anisotropy, ColorSpace::Linear);
            if should_import_anisotropy(
                pbr.specular_anisotropy.has_value,
                anisotropy_texture.is_some(),
            ) {
                ext.anisotropy_strength = Some(if pbr.specular_anisotropy.has_value {
                    pbr.specular_anisotropy.value_vec4.x as f32
                } else {
                    0.0
                });
                if pbr.specular_rotation.has_value {
                    ext.anisotropy_rotation = Some(pbr.specular_rotation.value_vec4.x as f32);
                }
                ext.anisotropy_texture = anisotropy_texture;
                ext.samplers.anisotropy = anisotropy_sampler;
            }

            self.diagnose_shared_extension_samplers(&name, &ext.samplers);
        }

        ModelMaterial {
            base_color,
            alpha_mode,
            tiling,
            offset,
            core,
            textures,
            ext,
        }
    }

    // -- Textures --------------------------------------------------------

    fn read_material_uv_transform(
        &mut self,
        material_name: &str,
        slot: &str,
        map: &MaterialMap,
    ) -> Option<MaterialUvTransform> {
        let texture = map.texture.as_ref()?;
        match decompose_texture_uv_transform(texture.as_ref()) {
            Ok(transform) => Some(transform),
            Err(reason) => {
                self.doc.diagnostics.push(format!(
                    "material '{material_name}': FBX UV transform on the {slot} texture cannot \
                     be represented by Acacia's shared tiling/rotation/offset: {reason}"
                ));
                None
            }
        }
    }

    fn diagnose_uv_transform_divergence(
        &mut self,
        material_name: &str,
        shared_slot: &str,
        base: MaterialUvTransform,
        slots: &[(&str, Option<MaterialUvTransform>)],
    ) {
        for (slot, transform) in slots {
            let Some(transform) = transform else {
                continue;
            };
            if *slot != shared_slot && !transform.approx_eq(base) {
                self.doc.diagnostics.push(format!(
                    "material '{material_name}': FBX UV transform on the {slot} texture differs \
                     from the selected {shared_slot} texture; Acacia applies the {shared_slot} \
                     transform to all material slots"
                ));
            }
        }
    }

    fn resolve_slot(
        &mut self,
        override_id: Option<AssetId>,
        map: &MaterialMap,
        color_space: ColorSpace,
    ) -> (Option<TextureBinding>, Option<TextureSampler>) {
        if let Some(id) = override_id {
            return (Some(self.bind_resolved(id)), None);
        }
        self.bind_map_texture(map, color_space)
    }

    fn resolve_index(
        &mut self,
        map: &MaterialMap,
        color_space: ColorSpace,
    ) -> (Option<usize>, Option<TextureSampler>) {
        let (binding, sampler) = self.bind_map_texture(map, color_space);
        match binding {
            Some(TextureBinding::Texture(index)) => (Some(index), sampler),
            _ => (None, None),
        }
    }

    fn bind_map_texture(
        &mut self,
        map: &MaterialMap,
        color_space: ColorSpace,
    ) -> (Option<TextureBinding>, Option<TextureSampler>) {
        let settings = self.settings;
        let Some(tex_ref) = map.texture.as_ref() else {
            return (None, None);
        };
        let texture: &Texture = tex_ref.as_ref();
        let sampler = texture_sampler(texture);
        let reference = texture_reference(texture);
        if let Some(id) = settings.texture_asset_id(&reference) {
            let index = self.intern_resolved(id);
            self.doc.textures[index].sampler = Some(sampler);
            return (Some(TextureBinding::Texture(index)), Some(sampler));
        }
        let effective = effective_color_space(settings, color_space);
        let element_id = texture.element.element_id;
        // ufbx embeds texture bytes for FBX; for OBJ the importer resolves and
        // reads the external image itself and supplies the bytes here.
        if !texture.content.is_empty() {
            let index = self.intern_embedded(
                element_id,
                texture.content.to_vec(),
                file_name(&reference),
                effective,
            );
            self.doc.textures[index].sampler = Some(sampler);
            return (Some(TextureBinding::Texture(index)), Some(sampler));
        }
        if let Some(external) = self.external_textures.get(&element_id) {
            let bytes = external.bytes.clone();
            let suggested_name = external.suggested_name.clone();
            let index = self.intern_embedded(element_id, bytes, suggested_name, effective);
            self.doc.textures[index].sampler = Some(sampler);
            return (Some(TextureBinding::Texture(index)), Some(sampler));
        }
        if !reference.is_empty() {
            return (Some(TextureBinding::Source(reference)), Some(sampler));
        }
        (None, None)
    }

    fn diagnose_shared_extension_samplers(
        &mut self,
        material_name: &str,
        samplers: &MaterialSamplers,
    ) {
        let shared = [
            ("specular", samplers.specular),
            ("transmission", samplers.transmission),
            ("thickness", samplers.thickness),
            ("anisotropy", samplers.anisotropy),
        ];
        let Some((selected_slot, selected)) = shared
            .iter()
            .find_map(|(slot, sampler)| sampler.map(|sampler| (*slot, sampler)))
        else {
            return;
        };
        let divergent = shared
            .iter()
            .filter_map(|(slot, sampler)| {
                sampler
                    .filter(|sampler| *sampler != selected)
                    .map(|_| *slot)
            })
            .collect::<Vec<_>>();
        if !divergent.is_empty() {
            self.doc.diagnostics.push(format!(
                "material '{material_name}': extension texture samplers differ across the shared \
                 specular/transmission/thickness/anisotropy GPU sampler binding; using the \
                 {selected_slot} sampler for {}",
                divergent.join(", ")
            ));
        }
    }

    fn bind_resolved(&mut self, id: AssetId) -> TextureBinding {
        TextureBinding::Texture(self.intern_resolved(id))
    }

    fn intern_resolved(&mut self, id: AssetId) -> usize {
        if let Some(&index) = self.texture_by_asset.get(&id) {
            return index;
        }
        let index = self.doc.textures.len();
        self.doc.textures.push(ModelTexture {
            source: TextureSource::External {
                path: String::new(),
                asset_id: Some(id),
            },
            sampler: None,
            color_space: ColorSpace::Srgb,
        });
        self.texture_by_asset.insert(id, index);
        index
    }

    fn intern_embedded(
        &mut self,
        element_id: u32,
        bytes: Vec<u8>,
        suggested_name: Option<String>,
        color_space: ColorSpace,
    ) -> usize {
        if let Some(&index) = self.texture_by_embedded.get(&element_id) {
            return index;
        }
        let index = self.doc.textures.len();
        self.doc.textures.push(ModelTexture {
            source: TextureSource::Embedded {
                bytes,
                suggested_name,
            },
            sampler: None,
            color_space,
        });
        self.texture_by_embedded.insert(element_id, index);
        index
    }

    // -- Skeleton --------------------------------------------------------

    fn build_skeleton(&mut self) {
        let settings = self.settings;
        if !(settings.import_skinning || settings.import_animations) {
            return;
        }
        let scene = self.scene;

        let mut is_bone: HashSet<u32> = HashSet::new();
        for node in &scene.nodes {
            if node.bone.is_some() {
                is_bone.insert(node.element.element_id);
            }
        }
        for cluster in &scene.skin_clusters {
            if let Some(bone) = &cluster.bone_node {
                is_bone.insert(bone.element.element_id);
            }
        }
        let (animated_nodes, has_morph_animation) = self.animation_target_nodes();
        is_bone.extend(animated_nodes);
        let seeds: Vec<u32> = is_bone.iter().copied().collect();
        for seed in seeds {
            let Some(node) = scene
                .nodes
                .iter()
                .find(|node| node.element.element_id == seed)
            else {
                continue;
            };
            let mut current = node.parent.as_ref();
            while let Some(parent) = current {
                if parent.is_root {
                    break;
                }
                is_bone.insert(parent.element.element_id);
                current = parent.parent.as_ref();
            }
        }
        if is_bone.is_empty() && !has_morph_animation {
            return;
        }

        // `geometry_to_bone` is the inverse bind matrix; take the first cluster
        // seen per bone.
        let mut inverse_bind: HashMap<u32, Mat4> = HashMap::new();
        for cluster in &scene.skin_clusters {
            if let Some(bone) = &cluster.bone_node {
                inverse_bind
                    .entry(bone.element.element_id)
                    .or_insert_with(|| matrix_to_mat4(cluster.geometry_to_bone));
            }
        }

        // `scene.nodes` is depth-first, root first, so parents are always
        // assigned before their children.
        let mut skeleton = ModelSkeleton::default();
        for node in &scene.nodes {
            let id = node.element.element_id;
            if !is_bone.contains(&id) {
                continue;
            }
            let bone_idx = skeleton.bone_names.len() as u16;
            self.bone_index.insert(id, bone_idx);
            skeleton.bone_names.push(bone_name(node));
            skeleton
                .parent_indices
                .push(nearest_bone_parent(node, &is_bone, &self.bone_index));
            skeleton
                .rest_pose
                .push(transform_to_bone(node.local_transform));
            skeleton
                .inverse_bind_matrices
                .push(inverse_bind.get(&id).copied().unwrap_or(Mat4::IDENTITY));
            skeleton.model_node_indices.push(None);
            skeleton.model_node_import_scales.push(1.0);
        }
        if skeleton.bone_names.is_empty() && has_morph_animation {
            skeleton.bone_names.push("ModelRoot".to_string());
            skeleton.parent_indices.push(-1);
            skeleton.rest_pose.push(ModelBoneTransform::default());
            skeleton.inverse_bind_matrices.push(Mat4::IDENTITY);
            skeleton.model_node_indices.push(None);
            skeleton.model_node_import_scales.push(1.0);
        }
        self.doc.skeleton = Some(skeleton);
    }

    fn animation_target_nodes(&self) -> (HashSet<u32>, bool) {
        let settings = self.settings;
        if !settings.import_animations {
            return (HashSet::new(), false);
        }

        let morph_channels: HashSet<u32> = if settings.import_morphs {
            self.scene
                .blend_channels
                .iter()
                .map(|channel| channel.element.element_id)
                .collect()
        } else {
            HashSet::new()
        };
        let mut animated_nodes = HashSet::new();
        let mut animated_morph_channels = HashSet::new();
        for stack in &self.scene.anim_stacks {
            let opts = BakeOpts {
                resample_rate: settings.animation_sample_rate as f64,
                ..Default::default()
            };
            let Ok(baked) = ufbx::bake_anim(self.scene, stack.anim.as_ref(), opts) else {
                continue;
            };
            for node in &baked.nodes {
                if !node.translation_keys.is_empty()
                    || !node.rotation_keys.is_empty()
                    || !node.scale_keys.is_empty()
                {
                    animated_nodes.insert(node.element_id);
                }
            }
            for element in &baked.elements {
                if morph_channels.contains(&element.element_id)
                    && element.props.iter().any(|prop| !prop.keys.is_empty())
                {
                    animated_morph_channels.insert(element.element_id);
                }
            }
        }
        for mesh in &self.scene.meshes {
            for deformer in &mesh.blend_deformers {
                if !deformer
                    .channels
                    .iter()
                    .any(|channel| animated_morph_channels.contains(&channel.element.element_id))
                {
                    continue;
                }
                animated_nodes.extend(
                    mesh.element
                        .instances
                        .iter()
                        .map(|node| node.element.element_id),
                );
            }
        }
        (animated_nodes, !animated_morph_channels.is_empty())
    }

    fn bind_skeleton_nodes(&mut self) {
        let Some(skeleton) = self.doc.skeleton.as_mut() else {
            return;
        };
        skeleton
            .model_node_indices
            .resize(skeleton.bone_names.len(), None);
        skeleton
            .model_node_import_scales
            .resize(skeleton.bone_names.len(), 1.0);
        for (&source_node, &bone) in &self.bone_index {
            let Some(&model_node) = self.node_index.get(&source_node) else {
                continue;
            };
            if let Some(slot) = skeleton.model_node_indices.get_mut(bone as usize) {
                *slot = Some(model_node);
            }
        }
    }

    // -- Nodes -----------------------------------------------------------

    fn build_nodes(&mut self) {
        let scene = self.scene;
        let nodes: Vec<&Node> = (&scene.nodes).into_iter().filter(|n| !n.is_root).collect();
        for &node in &nodes {
            let id = node.element.element_id;
            let parent = node.parent.as_ref().and_then(|p| {
                if p.is_root {
                    None
                } else {
                    self.node_index.get(&p.element.element_id).copied()
                }
            });
            let name = node_name(node);
            let transform = transform_to_model(node.local_transform);

            let attachment = if let Some(mesh_ref) = &node.mesh {
                let mesh: &Mesh = mesh_ref.as_ref();
                let splits = self.get_or_build_mesh(mesh);
                if splits.len() > 1 {
                    // Multi-material meshes become a plain parent node with one
                    // child per material split; `node_build` renders one mesh
                    // per node.
                    let primary = self.push_node(
                        name.clone(),
                        format!("model/{id}"),
                        transform,
                        parent,
                        NodeAttachment::None,
                    );
                    self.node_index.insert(id, primary);
                    for (slot, &mesh_index) in splits.iter().enumerate() {
                        self.push_node(
                            format!("{name} Material {slot}"),
                            format!("model/{id}/material/{slot}"),
                            ModelTransform::default(),
                            Some(primary),
                            NodeAttachment::Mesh { mesh: mesh_index },
                        );
                    }
                    continue;
                }
                match splits.first() {
                    Some(&mesh_index) => NodeAttachment::Mesh { mesh: mesh_index },
                    None => NodeAttachment::None,
                }
            } else if let Some(light_ref) = &node.light {
                NodeAttachment::Light(light_to_model(light_ref.as_ref()))
            } else if let Some(camera_ref) = &node.camera {
                NodeAttachment::Camera(camera_to_model(camera_ref.as_ref()))
            } else {
                NodeAttachment::None
            };

            let primary =
                self.push_node(name, format!("model/{id}"), transform, parent, attachment);
            self.node_index.insert(id, primary);
        }
    }

    fn push_node(
        &mut self,
        name: String,
        stable_key: String,
        transform: ModelTransform,
        parent: Option<usize>,
        attachment: NodeAttachment,
    ) -> usize {
        let index = self.doc.nodes.len();
        self.doc.nodes.push(ModelNode {
            name,
            stable_key,
            transform,
            parent,
            attachment,
        });
        index
    }

    // -- Meshes ----------------------------------------------------------

    fn get_or_build_mesh(&mut self, mesh: &Mesh) -> Vec<usize> {
        let key = mesh.element.element_id;
        if let Some(existing) = self.mesh_cache.get(&key) {
            return existing.clone();
        }
        let splits = self.build_mesh_splits(mesh);
        self.mesh_cache.insert(key, splits.clone());
        splits
    }

    fn build_mesh_splits(&mut self, mesh: &Mesh) -> Vec<usize> {
        let slot_count = mesh.materials.len().max(1);
        let has_face_material = !mesh.face_material.is_empty();
        let mut result = Vec::new();
        for slot in 0..slot_count {
            if let Some(index) = self.build_single_mesh(mesh, slot, slot_count, has_face_material) {
                result.push(index);
            }
        }
        result
    }

    fn build_single_mesh(
        &mut self,
        mesh: &Mesh,
        slot: usize,
        slot_count: usize,
        has_face_material: bool,
    ) -> Option<usize> {
        let settings = self.settings;
        if mesh.max_face_triangles == 0 {
            return None;
        }
        let uv_set_count = mesh.uv_sets.len();
        let has_color = !mesh.color_sets.is_empty();
        let mut tri_buf = vec![0u32; mesh.max_face_triangles * 3];

        let mut positions: Vec<[f32; 3]> = Vec::new();
        let mut normals: Vec<[f32; 3]> = Vec::new();
        let mut uv_sets: Vec<Vec<[f32; 2]>> = vec![Vec::new(); uv_set_count];
        let mut colors: Vec<[f32; 4]> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        let mut control_points: Vec<u32> = Vec::new();
        let mut dedup: HashMap<VertexKey, u32> = HashMap::new();

        for (face_index, face) in mesh.faces.iter().enumerate() {
            let effective_slot = if slot_count <= 1 {
                0
            } else if has_face_material {
                mesh.face_material[face_index] as usize
            } else {
                0
            };
            if effective_slot != slot {
                continue;
            }
            let tri_count = mesh.triangulate_face(&mut tri_buf, *face) as usize;
            for &corner in &tri_buf[..tri_count * 3] {
                let corner = corner as usize;
                let cp = mesh.vertex_indices[corner];
                let p = mesh.vertex_position[corner];
                let position = [p.x as f32, p.y as f32, p.z as f32];
                let normal = if mesh.vertex_normal.exists {
                    let n = mesh.vertex_normal[corner];
                    [n.x as f32, n.y as f32, n.z as f32]
                } else {
                    [0.0, 0.0, 0.0]
                };
                let mut uvs: Vec<[f32; 2]> = Vec::with_capacity(uv_set_count);
                for uv_set in &mesh.uv_sets {
                    if uv_set.vertex_uv.exists {
                        let uv = uv_set.vertex_uv[corner];
                        let v = if settings.flip_uv_v {
                            1.0 - uv.y as f32
                        } else {
                            uv.y as f32
                        };
                        uvs.push([uv.x as f32, v]);
                    } else {
                        uvs.push([0.0, 0.0]);
                    }
                }
                let color = if has_color && mesh.color_sets[0].vertex_color.exists {
                    let c = mesh.color_sets[0].vertex_color[corner];
                    [c.x as f32, c.y as f32, c.z as f32, c.w as f32]
                } else {
                    [1.0, 1.0, 1.0, 1.0]
                };

                let key = VertexKey::new(cp, position, normal, &uvs, has_color, color);
                let index = *dedup.entry(key).or_insert_with(|| {
                    let index = positions.len() as u32;
                    positions.push(position);
                    normals.push(normal);
                    for (set, uv) in uvs.iter().enumerate() {
                        uv_sets[set].push(*uv);
                    }
                    if has_color {
                        colors.push(color);
                    }
                    control_points.push(cp);
                    index
                });
                indices.push(index);
            }
        }

        if indices.is_empty() {
            return None;
        }

        let material_slot = mesh
            .materials
            .get(slot)
            .map(|m| m.element.element_id)
            .and_then(|eid| self.material_index.get(&eid).copied());

        let skin = self.build_skin(mesh, &control_points);
        let morph_targets = self.build_morphs(mesh, &control_points);

        let index = self.doc.meshes.len();
        self.doc.meshes.push(ModelMesh {
            positions,
            normals,
            uv_sets,
            colors,
            tangents: Vec::new(),
            indices,
            material_slot,
            skin,
            morph_targets,
        });
        Some(index)
    }

    fn build_skin(&mut self, mesh: &Mesh, control_points: &[u32]) -> Option<usize> {
        if !self.settings.import_skinning
            || self.doc.skeleton.is_none()
            || mesh.skin_deformers.is_empty()
        {
            return None;
        }
        let cp_influences = self.control_point_influences(mesh);
        let mut skin = ModelSkin::default();
        for &cp in control_points {
            let mut joints = Vec::new();
            let mut weights = Vec::new();
            if let Some(list) = cp_influences.get(cp as usize) {
                for &(bone, weight) in list {
                    joints.push(bone);
                    weights.push(weight);
                }
            }
            skin.influences.push(ModelInfluence { joints, weights });
        }
        let index = self.doc.skins.len();
        self.doc.skins.push(skin);
        Some(index)
    }

    fn control_point_influences(&mut self, mesh: &Mesh) -> Vec<Vec<(u16, f32)>> {
        let key = mesh.element.element_id;
        if let Some(existing) = self.cp_influences_cache.get(&key) {
            return existing.clone();
        }
        let mut influences: Vec<Vec<(u16, f32)>> = vec![Vec::new(); mesh.vertices.len()];
        for deformer in &mesh.skin_deformers {
            for cluster in &deformer.clusters {
                let Some(bone) = &cluster.bone_node else {
                    continue;
                };
                let Some(&bone_idx) = self.bone_index.get(&bone.element.element_id) else {
                    continue;
                };
                let count = cluster.vertices.len().min(cluster.weights.len());
                for i in 0..count {
                    let cp = cluster.vertices[i] as usize;
                    let weight = cluster.weights[i] as f32;
                    if weight == 0.0 {
                        continue;
                    }
                    if let Some(slot) = influences.get_mut(cp) {
                        slot.push((bone_idx, weight));
                    }
                }
            }
        }
        self.cp_influences_cache.insert(key, influences.clone());
        influences
    }

    fn build_morphs(&mut self, mesh: &Mesh, control_points: &[u32]) -> Vec<usize> {
        let mut targets = Vec::new();
        if !self.settings.import_morphs || mesh.blend_deformers.is_empty() {
            return targets;
        }
        for deformer in &mesh.blend_deformers {
            for channel in &deformer.channels {
                let Some(shape) = &channel.target_shape else {
                    continue;
                };
                let shape: &BlendShape = shape.as_ref();
                if let Some(morph) = build_morph(channel, shape, control_points) {
                    let index = self.doc.morphs.len();
                    self.doc.morphs.push(morph);
                    targets.push(index);
                }
            }
        }
        targets
    }

    // -- Animation -------------------------------------------------------

    fn build_animations(&mut self) {
        let settings = self.settings;
        if !settings.import_animations || self.doc.skeleton.is_none() {
            return;
        }
        let scene = self.scene;

        let mut channel_names: HashMap<u32, String> = HashMap::new();
        if settings.import_morphs {
            for channel in &scene.blend_channels {
                channel_names.insert(channel.element.element_id, blend_channel_name(channel));
            }
        }
        let mut channel_target_bones: HashMap<u32, Vec<u16>> = HashMap::new();
        for mesh in &scene.meshes {
            let mut target_bones: Vec<u16> = mesh
                .element
                .instances
                .iter()
                .filter_map(|node| self.bone_index.get(&node.element.element_id).copied())
                .collect();
            target_bones.sort_unstable();
            target_bones.dedup();
            if target_bones.is_empty() {
                continue;
            }
            for deformer in &mesh.blend_deformers {
                for channel in &deformer.channels {
                    channel_target_bones
                        .entry(channel.element.element_id)
                        .or_default()
                        .extend(target_bones.iter().copied());
                }
            }
        }
        for target_bones in channel_target_bones.values_mut() {
            target_bones.sort_unstable();
            target_bones.dedup();
        }

        let stacks: Vec<&ufbx::AnimStack> = (&scene.anim_stacks).into_iter().collect();
        for stack in stacks {
            let opts = BakeOpts {
                resample_rate: settings.animation_sample_rate as f64,
                ..Default::default()
            };
            let baked = match ufbx::bake_anim(scene, stack.anim.as_ref(), opts) {
                Ok(baked) => baked,
                Err(_) => continue,
            };
            let baked: &ufbx::BakedAnim = &baked;

            let mut bone_tracks = Vec::new();
            for node in &baked.nodes {
                let Some(&bone_index) = self.bone_index.get(&node.element_id) else {
                    continue;
                };
                bone_tracks.push(ModelBoneTrack {
                    bone_index,
                    translations: node
                        .translation_keys
                        .iter()
                        .map(|k| ModelKeyframe {
                            time: k.time as f32,
                            value: vec3f(k.value),
                        })
                        .collect(),
                    rotations: node
                        .rotation_keys
                        .iter()
                        .map(|k| ModelKeyframe {
                            time: k.time as f32,
                            value: quatf(k.value),
                        })
                        .collect(),
                    scales: node
                        .scale_keys
                        .iter()
                        .map(|k| ModelKeyframe {
                            time: k.time as f32,
                            value: vec3f(k.value),
                        })
                        .collect(),
                    interpolation: ModelInterpolation::Linear,
                });
            }
            bone_tracks.sort_by_key(|track| track.bone_index);

            let mut morph_tracks = Vec::new();
            if settings.import_morphs {
                for element in &baked.elements {
                    let Some(name) = channel_names.get(&element.element_id) else {
                        continue;
                    };
                    let prop = element
                        .props
                        .iter()
                        .find(|p| is_weight_prop(p.name.as_ref()))
                        .or_else(|| element.props.first());
                    let Some(prop) = prop else {
                        continue;
                    };
                    let weights: Vec<ModelKeyframe<f32>> = prop
                        .keys
                        .iter()
                        .map(|k| ModelKeyframe {
                            time: k.time as f32,
                            value: k.value.x as f32,
                        })
                        .collect();
                    let target_bones = channel_target_bones.get(&element.element_id);
                    if let Some(target_bones) = target_bones.filter(|bones| !bones.is_empty()) {
                        for &target_bone_index in target_bones {
                            morph_tracks.push(ModelMorphTrack {
                                target_name: name.clone(),
                                target_bone_index: Some(target_bone_index),
                                weights: weights.clone(),
                                interpolation: ModelInterpolation::Linear,
                            });
                        }
                    } else {
                        morph_tracks.push(ModelMorphTrack {
                            target_name: name.clone(),
                            target_bone_index: None,
                            weights,
                            interpolation: ModelInterpolation::Linear,
                        });
                    }
                }
                morph_tracks.sort_by(|a, b| {
                    a.target_name
                        .cmp(&b.target_name)
                        .then(a.target_bone_index.cmp(&b.target_bone_index))
                });
            }

            if bone_tracks.is_empty() && morph_tracks.is_empty() {
                continue;
            }

            self.doc.animations.push(ModelAnimation {
                name: stack_name(stack),
                duration: baked.playback_duration as f32,
                sample_rate: settings.animation_sample_rate,
                looping: settings.animation_loop,
                bone_tracks,
                morph_tracks,
            });
        }
    }

    // -- Diagnostics -----------------------------------------------------

    fn build_diagnostics(&mut self) {
        let settings = self.settings;
        let scene = self.scene;
        let mut diagnostics = std::mem::take(&mut self.doc.diagnostics);
        for mesh in &scene.meshes {
            let name = mesh_diagnostic_name(mesh);
            let uv_layers = mesh.uv_sets.len();
            if uv_layers > 1 {
                diagnostics.push(format!(
                    "mesh '{name}' has {uv_layers} UV sets; Acacia preserves all sets in the mesh asset and the default material pipeline samples UV0"
                ));
            }
            if !mesh.color_sets.is_empty() {
                diagnostics.push(format!(
                    "mesh '{name}' has vertex colors; Acacia preserves them in the mesh asset and default material shaders multiply them into the surface color"
                ));
            }
            if !settings.import_morphs && !mesh.blend_deformers.is_empty() {
                diagnostics.push(format!(
                    "mesh '{name}' has blend shapes but import_morphs is disabled"
                ));
            }
        }
        for reference in referenced_texture_files(scene) {
            if !is_supported_texture_reference(&reference) {
                diagnostics.push(format!(
                    "texture reference '{reference}' uses an extension outside the built-in image importer set"
                ));
            }
        }
        diagnostics.sort();
        diagnostics.dedup();
        self.doc.diagnostics = diagnostics;
        self.doc.diagnostics_name = self.diagnostics_name.to_string();
    }
}

/// A deduplication key for one output vertex. Positions/normals/UVs/colors are
/// compared by exact bit pattern, and control point keeps split vertices that
/// merge otherwise-identical corners from separate control points distinct so
/// skin and morph expansion stays correct.
#[derive(PartialEq, Eq, Hash)]
struct VertexKey {
    control_point: u32,
    position: [u32; 3],
    normal: [u32; 3],
    uvs: Vec<[u32; 2]>,
    color: Option<[u32; 4]>,
}

impl VertexKey {
    fn new(
        control_point: u32,
        position: [f32; 3],
        normal: [f32; 3],
        uvs: &[[f32; 2]],
        has_color: bool,
        color: [f32; 4],
    ) -> Self {
        Self {
            control_point,
            position: position.map(f32::to_bits),
            normal: normal.map(f32::to_bits),
            uvs: uvs.iter().map(|uv| uv.map(f32::to_bits)).collect(),
            color: if has_color {
                Some(color.map(f32::to_bits))
            } else {
                None
            },
        }
    }
}

fn build_morph(
    channel: &BlendChannel,
    shape: &BlendShape,
    control_points: &[u32],
) -> Option<ModelMorph> {
    let count = shape
        .offset_vertices
        .len()
        .min(shape.position_offsets.len());
    let mut position_by_cp: HashMap<u32, [f32; 3]> = HashMap::new();
    for i in 0..count {
        let cp = shape.offset_vertices[i];
        let d = shape.position_offsets[i];
        position_by_cp.insert(cp, [d.x as f32, d.y as f32, d.z as f32]);
    }
    let has_normals = shape.normal_offsets.len() == shape.offset_vertices.len()
        && !shape.normal_offsets.is_empty();
    let mut normal_by_cp: HashMap<u32, [f32; 3]> = HashMap::new();
    if has_normals {
        for i in 0..count {
            let cp = shape.offset_vertices[i];
            let d = shape.normal_offsets[i];
            normal_by_cp.insert(cp, [d.x as f32, d.y as f32, d.z as f32]);
        }
    }

    let mut position_deltas = Vec::with_capacity(control_points.len());
    let mut normal_deltas = Vec::with_capacity(control_points.len());
    let mut any = false;
    for &cp in control_points {
        let position = position_by_cp.get(&cp).copied().unwrap_or([0.0, 0.0, 0.0]);
        let normal = normal_by_cp.get(&cp).copied().unwrap_or([0.0, 0.0, 0.0]);
        if position != [0.0, 0.0, 0.0] || normal != [0.0, 0.0, 0.0] {
            any = true;
        }
        position_deltas.push(position);
        normal_deltas.push(normal);
    }
    if !any {
        return None;
    }
    Some(ModelMorph {
        name: blend_channel_name(channel),
        position_deltas,
        normal_deltas,
    })
}

fn light_to_model(light: &Light) -> ModelLight {
    let color = [
        light.color.x as f32,
        light.color.y as f32,
        light.color.z as f32,
    ];
    match light.type_ {
        ufbx::LightType::Directional => ModelLight::Directional {
            color,
            intensity: light.intensity as f32,
        },
        ufbx::LightType::Spot => {
            let outer_deg = (light.outer_angle as f32).clamp(0.1, 179.0);
            let inner_deg = (light.inner_angle as f32).clamp(0.0, outer_deg);
            ModelLight::Spot {
                color,
                intensity: light.intensity as f32 * 800.0,
                range: 20.0,
                inner_angle: inner_deg.to_radians(),
                outer_angle: outer_deg.to_radians(),
            }
        }
        _ => ModelLight::Point {
            color,
            intensity: light.intensity as f32 * 800.0,
            range: 20.0,
        },
    }
}

fn camera_to_model(camera: &Camera) -> ModelCamera {
    let projection = match camera.projection_mode {
        ufbx::ProjectionMode::Orthographic => CameraProjection::Orthographic,
        ufbx::ProjectionMode::Perspective => CameraProjection::Perspective,
    };
    let (aspect, orthographic_size) = resolve_camera_frame(
        projection,
        camera.aspect_ratio,
        camera.orthographic_size.x,
        camera.orthographic_size.y,
        camera.orthographic_extent,
    );
    let fov_deg = if camera.field_of_view_deg.y > 0.0 {
        camera.field_of_view_deg.y
    } else {
        camera.field_of_view_deg.x
    };
    let fov = if fov_deg.is_finite() && fov_deg > 0.0 {
        (fov_deg as f32).clamp(1.0, 179.0)
    } else {
        60.0
    };
    let near = if camera.near_plane.is_finite() && camera.near_plane > 0.0 {
        (camera.near_plane as f32).max(0.001)
    } else {
        0.1
    };
    let far = if camera.far_plane.is_finite() && (camera.far_plane as f32) > near {
        (camera.far_plane as f32).max(near + 0.001)
    } else {
        1000.0_f32.max(near + 0.001)
    };
    ModelCamera {
        projection,
        fov,
        aspect,
        orthographic_size,
        near,
        far,
    }
}

fn resolve_camera_frame(
    projection: CameraProjection,
    aspect_ratio: f64,
    orthographic_width: f64,
    orthographic_height: f64,
    orthographic_extent: f64,
) -> (f32, f32) {
    if projection == CameraProjection::Perspective {
        let aspect = if aspect_ratio.is_finite() && aspect_ratio > 0.0 {
            aspect_ratio as f32
        } else {
            16.0 / 9.0
        };
        return (aspect, 20.0);
    }

    let fallback_size = if orthographic_extent.is_finite() && orthographic_extent > 0.0 {
        orthographic_extent as f32
    } else {
        20.0
    };
    let width = if orthographic_width.is_finite() && orthographic_width > 0.0 {
        orthographic_width as f32
    } else {
        fallback_size
    };
    let height = if orthographic_height.is_finite() && orthographic_height > 0.0 {
        orthographic_height as f32
    } else {
        fallback_size
    };
    (width / height, height)
}

fn effective_color_space(settings: &ResolvedSettings, default: ColorSpace) -> ColorSpace {
    match settings.texture_color_space {
        TextureColorSpacePolicy::Auto => default,
        TextureColorSpacePolicy::Srgb => ColorSpace::Srgb,
        TextureColorSpacePolicy::Linear => ColorSpace::Linear,
    }
}

fn nearest_bone_parent(node: &Node, is_bone: &HashSet<u32>, bone_index: &HashMap<u32, u16>) -> i16 {
    let mut current = node.parent.as_ref();
    while let Some(parent) = current {
        let pid = parent.element.element_id;
        if is_bone.contains(&pid) {
            return bone_index
                .get(&pid)
                .copied()
                .map(|v| v as i16)
                .unwrap_or(-1);
        }
        current = parent.parent.as_ref();
    }
    -1
}

fn matrix_to_mat4(m: ufbx::Matrix) -> Mat4 {
    Mat4::from_cols(
        Vec4::new(m.m00 as f32, m.m10 as f32, m.m20 as f32, 0.0),
        Vec4::new(m.m01 as f32, m.m11 as f32, m.m21 as f32, 0.0),
        Vec4::new(m.m02 as f32, m.m12 as f32, m.m22 as f32, 0.0),
        Vec4::new(m.m03 as f32, m.m13 as f32, m.m23 as f32, 1.0),
    )
}

fn transform_to_model(t: ufbx::Transform) -> ModelTransform {
    ModelTransform {
        position: [
            t.translation.x as f32,
            t.translation.y as f32,
            t.translation.z as f32,
        ],
        rotation: [
            t.rotation.x as f32,
            t.rotation.y as f32,
            t.rotation.z as f32,
            t.rotation.w as f32,
        ],
        scale: [t.scale.x as f32, t.scale.y as f32, t.scale.z as f32],
    }
}

fn transform_to_bone(t: ufbx::Transform) -> ModelBoneTransform {
    ModelBoneTransform {
        translation: vec3f(t.translation),
        rotation: quatf(t.rotation),
        scale: vec3f(t.scale),
    }
}

fn vec3f(v: ufbx::Vec3) -> Vec3 {
    Vec3::new(v.x as f32, v.y as f32, v.z as f32)
}

fn quatf(q: ufbx::Quat) -> Quat {
    Quat::from_xyzw(q.x as f32, q.y as f32, q.z as f32, q.w as f32)
}

#[derive(Debug, Clone, Copy)]
struct MaterialUvTransform {
    tiling: [f32; 2],
    offset: [f32; 2],
    rotation: f32,
}

impl Default for MaterialUvTransform {
    fn default() -> Self {
        Self {
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            rotation: 0.0,
        }
    }
}

impl MaterialUvTransform {
    fn approx_eq(self, other: Self) -> bool {
        const EPSILON: f32 = 1.0e-5;
        self.tiling
            .iter()
            .zip(other.tiling)
            .all(|(left, right)| (*left - right).abs() <= EPSILON)
            && self
                .offset
                .iter()
                .zip(other.offset)
                .all(|(left, right)| (*left - right).abs() <= EPSILON)
            && (self.rotation - other.rotation).abs() <= EPSILON
    }
}

/// Decompose ufbx's documented UV-coordinate-to-normalized-texture matrix into
/// the shader's `rotate(uv * tiling) + offset` representation. A general 3D UV
/// rotation or shear cannot be represented by that shared 2D material transform
/// and is rejected with a diagnostic instead of being approximated silently.
fn decompose_texture_uv_transform(texture: &Texture) -> Result<MaterialUvTransform, &'static str> {
    if !texture.has_uv_transform {
        return Ok(MaterialUvTransform::default());
    }
    decompose_uv_to_texture_matrix(texture.uv_to_texture)
}

fn decompose_uv_to_texture_matrix(
    matrix: ufbx::Matrix,
) -> Result<MaterialUvTransform, &'static str> {
    let values = [
        matrix.m00, matrix.m10, matrix.m20, matrix.m01, matrix.m11, matrix.m21, matrix.m03,
        matrix.m13,
    ];
    if values.iter().any(|value| !value.is_finite()) {
        return Err("the UV-to-texture matrix contains non-finite values");
    }
    const EPSILON: f64 = 1.0e-8;
    if matrix.m20.abs() > EPSILON || matrix.m21.abs() > EPSILON {
        return Err("the transform rotates the UV plane into the third axis");
    }

    let a00 = matrix.m00;
    let a10 = matrix.m10;
    let a01 = matrix.m01;
    let a11 = matrix.m11;
    let scale_u = a00.hypot(a10);
    let determinant = a00 * a11 - a01 * a10;
    if scale_u <= EPSILON || determinant.abs() <= EPSILON {
        return Err("the UV-to-texture matrix has a zero scale and is not invertible");
    }
    let scale_v = determinant / scale_u;
    let cosine = a00 / scale_u;
    let sine = a10 / scale_u;
    let expected_a01 = -sine * scale_v;
    let expected_a11 = cosine * scale_v;
    let tolerance = 1.0e-6 * (1.0_f64 + a00.abs().max(a10.abs()).max(a01.abs()).max(a11.abs()));
    if (a01 - expected_a01).abs() > tolerance || (a11 - expected_a11).abs() > tolerance {
        return Err("the 2D transform contains shear outside rotation-times-axis-scale form");
    }

    Ok(MaterialUvTransform {
        tiling: [scale_u as f32, scale_v as f32],
        offset: [matrix.m03 as f32, matrix.m13 as f32],
        rotation: sine.atan2(cosine) as f32,
    })
}

fn texture_sampler(texture: &Texture) -> TextureSampler {
    texture_sampler_from_wrap(texture.wrap_u, texture.wrap_v)
}

fn material_map_texture_id(map: &MaterialMap) -> Option<u32> {
    map.texture
        .as_ref()
        .map(|texture| texture.element.element_id)
}

fn texture_sampler_from_wrap(wrap_u: WrapMode, wrap_v: WrapMode) -> TextureSampler {
    TextureSampler {
        wrap_u: sampler_wrap(wrap_u),
        wrap_v: sampler_wrap(wrap_v),
        ..TextureSampler::default()
    }
}

fn sampler_wrap(wrap: WrapMode) -> SamplerWrap {
    match wrap {
        WrapMode::Repeat => SamplerWrap::Repeat,
        WrapMode::Clamp => SamplerWrap::Clamp,
    }
}

fn should_import_anisotropy(has_value: bool, has_texture: bool) -> bool {
    has_value || has_texture
}

fn texture_reference(texture: &Texture) -> String {
    let relative = normalize_reference(texture.relative_filename.as_ref());
    if !relative.is_empty() {
        relative
    } else {
        normalize_reference(texture.filename.as_ref())
    }
}

fn normalize_reference(reference: &str) -> String {
    reference.trim().replace('\\', "/")
}

fn file_name(reference: &str) -> Option<String> {
    if reference.is_empty() {
        return None;
    }
    std::path::Path::new(reference)
        .file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.to_string())
}

fn node_name(node: &Node) -> String {
    let name = clean_str(node.element.name.as_ref());
    if name.is_empty() {
        format!("Node{}", node.element.element_id)
    } else {
        name
    }
}

fn bone_name(node: &Node) -> String {
    let name = clean_str(node.element.name.as_ref());
    if name.is_empty() {
        format!("Bone{}", node.element.element_id)
    } else {
        name
    }
}

fn mesh_diagnostic_name(mesh: &Mesh) -> String {
    let name = clean_str(mesh.element.name.as_ref());
    if name.is_empty() {
        format!("Geometry{}", mesh.element.element_id)
    } else {
        name
    }
}

fn stack_name(stack: &ufbx::AnimStack) -> String {
    let name = clean_str(stack.element.name.as_ref());
    if name.is_empty() {
        format!("Take{}", stack.element.element_id)
    } else {
        name
    }
}

fn blend_channel_name(channel: &BlendChannel) -> String {
    let name = clean_str(channel.element.name.as_ref());
    if !name.is_empty() {
        return name;
    }
    if let Some(shape) = &channel.target_shape {
        let shape_name = clean_str(shape.element.name.as_ref());
        if !shape_name.is_empty() {
            return shape_name;
        }
    }
    "Morph".to_string()
}

fn is_weight_prop(name: &str) -> bool {
    name.eq_ignore_ascii_case("weight") || name.eq_ignore_ascii_case("deformpercent")
}

fn clean_str(value: &str) -> String {
    value
        .split('\u{0}')
        .next()
        .unwrap_or(value)
        .trim()
        .to_string()
}

fn is_supported_texture_reference(reference: &str) -> bool {
    matches!(
        std::path::Path::new(reference)
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .as_deref(),
        Some(
            "png"
                | "jpg"
                | "jpeg"
                | "tga"
                | "bmp"
                | "hdr"
                | "exr"
                | "webp"
                | "gif"
                | "tif"
                | "tiff"
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_asset::ImportContext;
    use acacia_model_import::{ModelImportSettings, SamplerFilter};

    #[test]
    fn ufbx_wrap_modes_map_to_model_sampler_with_linear_filtering() {
        let sampler = texture_sampler_from_wrap(WrapMode::Clamp, WrapMode::Repeat);

        assert_eq!(sampler.wrap_u, SamplerWrap::Clamp);
        assert_eq!(sampler.wrap_v, SamplerWrap::Repeat);
        assert_eq!(sampler.mag, SamplerFilter::Linear);
        assert_eq!(sampler.min, SamplerFilter::Linear);
        assert_eq!(sampler.mip, SamplerFilter::Linear);
    }

    #[test]
    fn orthographic_camera_uses_ufbx_projection_plane_size() {
        let (aspect, orthographic_size) =
            resolve_camera_frame(CameraProjection::Orthographic, 16.0 / 9.0, 12.0, 8.0, 20.0);

        assert_eq!(aspect, 1.5);
        assert_eq!(orthographic_size, 8.0);
    }

    #[test]
    fn texture_only_anisotropy_is_preserved_without_authored_scalar() {
        assert!(should_import_anisotropy(false, true));
        assert!(should_import_anisotropy(true, false));
        assert!(!should_import_anisotropy(false, false));
    }

    #[test]
    fn uv_to_texture_matrix_decomposes_to_shared_material_transform() {
        let rotation = 0.3_f64;
        let (sine, cosine) = rotation.sin_cos();
        let matrix = ufbx::Matrix {
            m00: cosine * 2.0,
            m10: sine * 2.0,
            m01: -sine * -3.0,
            m11: cosine * -3.0,
            m22: 1.0,
            m03: 0.25,
            m13: -0.5,
            ..Default::default()
        };

        let transform = decompose_uv_to_texture_matrix(matrix).expect("decompose UV transform");
        assert!(transform.approx_eq(MaterialUvTransform {
            tiling: [2.0, -3.0],
            offset: [0.25, -0.5],
            rotation: 0.3,
        }));
    }

    #[test]
    fn sheared_uv_to_texture_matrix_is_rejected() {
        let matrix = ufbx::Matrix {
            m00: 1.0,
            m01: 0.5,
            m11: 1.0,
            m22: 1.0,
            ..Default::default()
        };

        assert_eq!(
            decompose_uv_to_texture_matrix(matrix).expect_err("reject shear"),
            "the 2D transform contains shear outside rotation-times-axis-scale form"
        );
    }

    #[test]
    fn third_axis_uv_to_texture_matrix_is_rejected() {
        let matrix = ufbx::Matrix {
            m00: 1.0,
            m11: 1.0,
            m20: 0.25,
            m22: 1.0,
            ..Default::default()
        };

        assert_eq!(
            decompose_uv_to_texture_matrix(matrix).expect_err("reject third-axis rotation"),
            "the transform rotates the UV plane into the third axis"
        );
    }

    #[test]
    fn fbx_wrap_sampler_is_stored_on_texture_and_material_slot() {
        let scene = ufbx::load_memory(
            include_bytes!("../tests/fixtures/textured.fbx"),
            ufbx::LoadOpts {
                generate_missing_normals: true,
                ..Default::default()
            },
        )
        .expect("load textured fixture");
        let ctx = ImportContext::new(
            AssetId::new(),
            "textured.fbx".to_string(),
            std::env::temp_dir().to_string_lossy().into_owned(),
        );
        let settings = ResolvedSettings::resolve(&ModelImportSettings::default(), &ctx, "FBX")
            .expect("resolve settings");
        let mut external = ExternalTextures::new();
        let texture_id = scene
            .textures
            .iter()
            .next()
            .expect("fixture texture")
            .element
            .element_id;
        external.insert(
            texture_id,
            ExternalTexture {
                bytes: vec![1],
                suggested_name: Some("wood.png".to_string()),
            },
        );

        let document = build_document(&scene, &settings, "fbx-test", &external);
        let texture_sampler = document.textures[0].sampler.expect("texture sampler");
        let material = &document.materials[0];
        let material_sampler = material
            .ext
            .samplers
            .base_color
            .expect("material slot sampler");

        assert_eq!(texture_sampler, material_sampler);
        assert_eq!(material_sampler.wrap_u, SamplerWrap::Clamp);
        assert_eq!(material_sampler.wrap_v, SamplerWrap::Repeat);
        assert_eq!(material_sampler.mag, SamplerFilter::Linear);
        assert_eq!(material_sampler.min, SamplerFilter::Linear);
        assert_eq!(material_sampler.mip, SamplerFilter::Linear);
        assert_eq!(material.ext.specular, Some(0.6));
        assert_eq!(material.ext.specular_color, Some([0.9, 0.8, 0.7]));
        assert!(material.ext.specular_texture.is_some());
        assert!(material.ext.specular_color_texture.is_some());
        assert_eq!(material.ext.samplers.specular, Some(material_sampler));
        assert!(!document
            .diagnostics
            .iter()
            .any(|line| line.contains("distinct source textures")));
        assert!((material.tiling[0] - 0.5).abs() < 1.0e-5);
        assert!((material.tiling[1] - 0.5).abs() < 1.0e-5);
        assert!((material.offset[0] - -0.23325318).abs() < 1.0e-5);
        assert!((material.offset[1] - -0.15400635).abs() < 1.0e-5);
        assert!(
            (material.ext.uv_rotation.expect("UV rotation") - -std::f32::consts::FRAC_PI_6).abs()
                < 1.0e-5
        );
    }

    #[test]
    fn first_non_base_texture_supplies_shared_uv_transform() {
        let source = include_str!("../tests/fixtures/textured.fbx").replace(
            "C: \"OP\",600,400, \"DiffuseColor\"",
            "C: \"OP\",600,400, \"NormalMap\"",
        );
        let scene = ufbx::load_memory(
            source.as_bytes(),
            ufbx::LoadOpts {
                generate_missing_normals: true,
                ..Default::default()
            },
        )
        .expect("load normal-only textured fixture");
        let ctx = ImportContext::new(
            AssetId::new(),
            "normal-textured.fbx".to_string(),
            std::env::temp_dir().to_string_lossy().into_owned(),
        );
        let settings = ResolvedSettings::resolve(&ModelImportSettings::default(), &ctx, "FBX")
            .expect("resolve settings");
        let mut external = ExternalTextures::new();
        let texture_id = scene
            .textures
            .iter()
            .next()
            .expect("fixture texture")
            .element
            .element_id;
        external.insert(
            texture_id,
            ExternalTexture {
                bytes: vec![1],
                suggested_name: Some("normal.png".to_string()),
            },
        );

        let document = build_document(&scene, &settings, "fbx-test", &external);
        let material = &document.materials[0];

        assert!(material.textures.albedo.is_none());
        assert!(material.textures.normal.is_some());
        assert!((material.tiling[0] - 0.5).abs() < 1.0e-5);
        assert!((material.tiling[1] - 0.5).abs() < 1.0e-5);
        assert!((material.offset[0] - -0.23325318).abs() < 1.0e-5);
        assert!((material.offset[1] - -0.15400635).abs() < 1.0e-5);
        assert!(
            (material.ext.uv_rotation.expect("UV rotation") - -std::f32::consts::FRAC_PI_6).abs()
                < 1.0e-5
        );
    }

    #[test]
    fn distinct_fbx_specular_sources_report_combined_slot_data_loss() {
        let source = include_str!("../tests/fixtures/textured.fbx").replace(
            "\n}\n\nConnections:  {",
            r#"
	Texture: 601, "Texture::SpecularColor", "" {
		Type: "TextureVideoClip"
		Version: 202
		TextureName: "Texture::SpecularColor"
		FileName: "textures/specular-color.png"
		RelativeFilename: "textures/specular-color.png"
		Texture_Alpha_Source: "None"
		Cropping: 0,0,0,0
	}
}

Connections:  {"#,
        );
        let source = source.replace(
            "C: \"OP\",600,400, \"SpecularColor\"",
            "C: \"OP\",601,400, \"SpecularColor\"",
        );
        let scene = ufbx::load_memory(
            source.as_bytes(),
            ufbx::LoadOpts {
                generate_missing_normals: true,
                ..Default::default()
            },
        )
        .expect("load distinct-specular fixture");
        let ctx = ImportContext::new(
            AssetId::new(),
            "distinct-specular.fbx".to_string(),
            std::env::temp_dir().to_string_lossy().into_owned(),
        );
        let settings = ResolvedSettings::resolve(&ModelImportSettings::default(), &ctx, "FBX")
            .expect("resolve settings");
        let mut external = ExternalTextures::new();
        for texture in &scene.textures {
            external.insert(
                texture.element.element_id,
                ExternalTexture {
                    bytes: vec![1],
                    suggested_name: file_name(&texture_reference(texture)),
                },
            );
        }

        let document = build_document(&scene, &settings, "fbx-test", &external);

        assert!(document.diagnostics.iter().any(|line| {
            line.contains("CubeTextured")
                && line.contains("distinct source textures")
                && line.contains("ignores the factor map's alpha")
        }));
    }
}
