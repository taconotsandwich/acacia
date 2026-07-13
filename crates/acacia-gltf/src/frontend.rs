//! glTF `Document` -> [`ModelDocument`] translation.
//!
//! [`build_document`] walks a parsed glTF [`Document`] (with buffer data already
//! resolved by the importer, plus raw-encoded image bytes) and produces the
//! format-neutral [`ModelDocument`] the shared emitter consumes. All
//! glTF-specific decisions live here; the emitter owns the mapping from the
//! document to Acacia assets, so glTF and FBX imports yield identical structures.
//!
//! Geometry is copied through in its authored object space. glTF is natively
//! right-handed Y-up with +Z forward, which matches Acacia, so no axis
//! conversion is applied. A non-unit import `scale` is folded into the transform
//! of every scene-root node (translation and scale multiplied), mirroring how
//! the FBX importer bakes unit conversion into node transforms.

use std::collections::{HashMap, HashSet};

use acacia_core::AssetId;
use acacia_model_import::{
    CameraProjection, ColorSpace, CubicSplineMode, MaterialCore, MaterialExt, MaterialPipeline,
    MaterialSamplers, MaterialTextures, ModelAnimation, ModelBoneTrack, ModelBoneTransform,
    ModelCamera, ModelDocument, ModelInfluence, ModelInterpolation, ModelKeyframe, ModelLight,
    ModelMaterial, ModelMesh, ModelMorph, ModelMorphTrack, ModelNode, ModelSkeleton, ModelSkin,
    ModelTexture, ModelTransform, NodeAttachment, SamplerFilter, SamplerWrap, TextureBinding,
    TextureColorSpacePolicy, TextureSampler, TextureSource,
};
use glam::{Mat4, Quat, Vec3, Vec4};
use gltf::animation::util::ReadOutputs;
use gltf::animation::{Interpolation, Property};
use gltf::khr_lights_punctual::Kind;
use gltf::mesh::Mode;
use gltf::texture::{MagFilter, MinFilter, WrappingMode};
use gltf::Document;
use serde_json::Value;

use crate::settings::ResolvedSettings;

type MaterialUvTransform = ([f32; 2], f32, [f32; 2]);

const IDENTITY_MATERIAL_UV_TRANSFORM: MaterialUvTransform = ([0.0, 0.0], 0.0, [1.0, 1.0]);

/// One image resolved by the importer. The bytes are the *raw* encoded image
/// (PNG/JPEG/...) exactly as authored -- never decoded -- so the emitter's
/// texture encoder can transcode from the original source.
pub(crate) struct ResolvedImage {
    /// The original texture reference (URI) used to match sidecar `[textures]`
    /// overrides. Empty for buffer-view (embedded) and data-URI images.
    pub(crate) reference: String,
    /// Raw encoded image bytes. Empty when the image could not be resolved.
    pub(crate) bytes: Vec<u8>,
    /// A file-name hint used to pick the output extension.
    pub(crate) suggested_name: Option<String>,
    /// Whether the image was successfully resolved to bytes.
    pub(crate) resolved: bool,
}

/// Translate a parsed glTF document into a [`ModelDocument`].
pub(crate) fn build_document(
    document: &Document,
    buffers: &[gltf::buffer::Data],
    images: &[ResolvedImage],
    settings: &ResolvedSettings,
) -> ModelDocument {
    let mut builder = Builder::new(document, buffers, images, settings);
    builder.build_materials();
    builder.build_skeleton();
    builder.build_nodes();
    builder.bind_skeleton_nodes();
    builder.build_animations();
    builder.build_diagnostics();
    builder.doc
}

struct Builder<'a> {
    document: &'a Document,
    buffers: &'a [gltf::buffer::Data],
    images: &'a [ResolvedImage],
    settings: &'a ResolvedSettings,
    doc: ModelDocument,
    /// glTF node indices in scene DFS pre-order (default scene first). Parents
    /// always precede their children.
    scene_order: Vec<usize>,
    /// child glTF node index -> parent glTF node index.
    node_parent: HashMap<usize, usize>,
    /// glTF material index -> `doc.materials` index.
    material_index: HashMap<usize, usize>,
    /// `doc.materials` index of the lazily created default material.
    default_material: Option<usize>,
    /// Resolved project asset -> `doc.textures` index.
    texture_by_asset: HashMap<AssetId, usize>,
    /// glTF texture index -> (`doc.textures` index, recorded color space).
    texture_by_gltf: HashMap<usize, (usize, ColorSpace)>,
    /// glTF node index -> skeleton bone index.
    bone_index: HashMap<usize, u16>,
    /// glTF node index -> primary `doc.nodes` index.
    node_index: HashMap<usize, usize>,
    /// (glTF mesh index, skin index) -> its per-primitive `doc.meshes` indices.
    mesh_cache: HashMap<(usize, Option<usize>), Vec<usize>>,
    diagnostics: Vec<String>,
}

impl<'a> Builder<'a> {
    fn new(
        document: &'a Document,
        buffers: &'a [gltf::buffer::Data],
        images: &'a [ResolvedImage],
        settings: &'a ResolvedSettings,
    ) -> Self {
        let scene_order = compute_scene_order(document);
        let mut node_parent = HashMap::new();
        for node in document.nodes() {
            for child in node.children() {
                node_parent.insert(child.index(), node.index());
            }
        }
        Self {
            document,
            buffers,
            images,
            settings,
            doc: ModelDocument::default(),
            scene_order,
            node_parent,
            material_index: HashMap::new(),
            default_material: None,
            texture_by_asset: HashMap::new(),
            texture_by_gltf: HashMap::new(),
            bone_index: HashMap::new(),
            node_index: HashMap::new(),
            mesh_cache: HashMap::new(),
            diagnostics: Vec::new(),
        }
    }

    // -- Materials -------------------------------------------------------

    fn build_materials(&mut self) {
        if !self.settings.import_materials {
            return;
        }
        let document = self.document;
        let materials: Vec<gltf::Material<'a>> = document.materials().collect();
        for material in &materials {
            if let Some(index) = material.index() {
                let model = self.material_to_model(material);
                let doc_index = self.doc.materials.len();
                self.material_index.insert(index, doc_index);
                self.doc.materials.push(model);
            }
        }
    }

    fn material_slot_for(&mut self, material: &gltf::Material<'a>) -> Option<usize> {
        if !self.settings.import_materials {
            return None;
        }
        match material.index() {
            Some(index) => self.material_index.get(&index).copied(),
            None => {
                if let Some(existing) = self.default_material {
                    return Some(existing);
                }
                let model = self.material_to_model(material);
                let doc_index = self.doc.materials.len();
                self.doc.materials.push(model);
                self.default_material = Some(doc_index);
                Some(doc_index)
            }
        }
    }

    fn material_to_model(&mut self, material: &gltf::Material<'a>) -> ModelMaterial {
        let name = material_name(material);
        let over = self.settings.material_settings(&name).cloned();
        let pbr = material.pbr_metallic_roughness();

        let base_color = over
            .as_ref()
            .and_then(|o| o.base_color)
            .unwrap_or_else(|| pbr.base_color_factor());
        let alpha_mode = over
            .as_ref()
            .and_then(|o| o.alpha_mode.clone())
            .unwrap_or_else(|| gltf_alpha_mode(material));

        let base_texture = pbr.base_color_texture();
        let base_transform = base_texture
            .as_ref()
            .and_then(|info| info.texture_transform())
            .map(|tt| (tt.offset(), tt.rotation(), tt.scale()));
        let normal_texture = material.normal_texture();
        let metallic_roughness_texture = pbr.metallic_roughness_texture();
        let occlusion_texture = material.occlusion_texture();
        let emissive_texture = material.emissive_texture();
        let core_transforms = [
            (
                "normal",
                normal_texture.is_some()
                    || over
                        .as_ref()
                        .and_then(|settings| settings.normal_texture)
                        .is_some(),
                normal_texture.as_ref().and_then(|info| {
                    info.extension_value("KHR_texture_transform")
                        .map(parse_raw_texture_transform)
                }),
            ),
            (
                "metallic_roughness",
                metallic_roughness_texture.is_some()
                    || over
                        .as_ref()
                        .and_then(|settings| settings.metallic_roughness_texture)
                        .is_some(),
                metallic_roughness_texture
                    .as_ref()
                    .and_then(|info| info.texture_transform())
                    .map(|tt| (tt.offset(), tt.rotation(), tt.scale())),
            ),
            (
                "occlusion",
                occlusion_texture.is_some()
                    || over
                        .as_ref()
                        .and_then(|settings| settings.occlusion_texture)
                        .is_some(),
                occlusion_texture.as_ref().and_then(|info| {
                    info.extension_value("KHR_texture_transform")
                        .map(parse_raw_texture_transform)
                }),
            ),
            (
                "emissive",
                emissive_texture.is_some()
                    || over
                        .as_ref()
                        .and_then(|settings| settings.emissive_texture)
                        .is_some(),
                emissive_texture
                    .as_ref()
                    .and_then(|info| info.texture_transform())
                    .map(|tt| (tt.offset(), tt.rotation(), tt.scale())),
            ),
        ];
        let has_base_texture = base_texture.is_some()
            || over
                .as_ref()
                .and_then(|settings| settings.albedo_texture)
                .is_some();
        let (transform_source, selected_transform) = if has_base_texture {
            ("base-color", base_transform)
        } else {
            core_transforms
                .iter()
                .find(|(_, present, _)| *present)
                .map(|(slot, _, transform)| (*slot, *transform))
                .unwrap_or(("base-color", None))
        };
        let shared_uv_transform = selected_transform.unwrap_or(IDENTITY_MATERIAL_UV_TRANSFORM);
        let (tt_offset, tt_rotation, tt_scale) = shared_uv_transform;
        self.diagnose_texture_transform(
            &name,
            transform_source,
            selected_transform,
            &core_transforms,
        );
        let tiling = over.as_ref().and_then(|o| o.tiling).unwrap_or(tt_scale);
        let offset = over.as_ref().and_then(|o| o.offset).unwrap_or(tt_offset);

        let pipeline = self.effective_pipeline(material);

        let core = match pipeline {
            MaterialPipeline::Pbr => {
                let metallic = over
                    .as_ref()
                    .and_then(|o| o.metallic)
                    .unwrap_or_else(|| pbr.metallic_factor())
                    .clamp(0.0, 1.0);
                let roughness = over
                    .as_ref()
                    .and_then(|o| o.roughness)
                    .unwrap_or_else(|| pbr.roughness_factor())
                    .clamp(0.04, 1.0);
                let emissive_color = over
                    .as_ref()
                    .and_then(|o| o.emissive_color)
                    .unwrap_or_else(|| material.emissive_factor());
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
            pbr.base_color_texture().map(|info| info.texture()),
            ColorSpace::Srgb,
        );
        textures.albedo = albedo;
        samplers.base_color = albedo_sampler;

        match pipeline {
            MaterialPipeline::Pbr => {
                let (normal, normal_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.normal_texture),
                    material.normal_texture().map(|n| n.texture()),
                    ColorSpace::Linear,
                );
                textures.normal = normal;
                samplers.normal = normal_sampler;

                let (mr, mr_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.metallic_roughness_texture),
                    pbr.metallic_roughness_texture().map(|info| info.texture()),
                    ColorSpace::Linear,
                );
                textures.metallic_roughness = mr;
                samplers.metallic_roughness = mr_sampler;

                let (occlusion, occlusion_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.occlusion_texture),
                    material.occlusion_texture().map(|o| o.texture()),
                    ColorSpace::Linear,
                );
                textures.occlusion = occlusion;
                samplers.occlusion = occlusion_sampler;

                let (emissive, emissive_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.emissive_texture),
                    material.emissive_texture().map(|info| info.texture()),
                    ColorSpace::Srgb,
                );
                textures.emissive = emissive;
                samplers.emissive = emissive_sampler;

                let (alpha, alpha_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.alpha_texture),
                    None,
                    ColorSpace::Linear,
                );
                textures.alpha = alpha;
                samplers.alpha = alpha_sampler;
            }
            MaterialPipeline::Unlit => {}
            MaterialPipeline::Stylized => {
                let (normal, normal_sampler) = self.resolve_slot(
                    over.as_ref().and_then(|o| o.normal_texture),
                    material.normal_texture().map(|n| n.texture()),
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

        let mut ext = MaterialExt::default();
        ext.samplers = samplers;
        ext.double_sided = match pipeline {
            MaterialPipeline::Stylized => over.as_ref().and_then(|o| o.double_sided).or(Some(true)),
            _ => over.as_ref().and_then(|o| o.double_sided).or_else(|| {
                if material.double_sided() {
                    Some(true)
                } else {
                    None
                }
            }),
        };
        if tt_rotation != 0.0 {
            ext.uv_rotation = Some(tt_rotation);
        }

        if let MaterialPipeline::Pbr = pipeline {
            ext.emissive_strength = Some(
                over.as_ref()
                    .and_then(|o| o.emissive_strength)
                    .unwrap_or_else(|| material.emissive_strength().unwrap_or(1.0)),
            );
            self.apply_pbr_extensions(&name, material, shared_uv_transform, &mut ext);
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

    fn effective_pipeline(&self, material: &gltf::Material<'a>) -> MaterialPipeline {
        match self.settings.pipeline {
            MaterialPipeline::Stylized => MaterialPipeline::Stylized,
            MaterialPipeline::Unlit => MaterialPipeline::Unlit,
            MaterialPipeline::Pbr => {
                if material.unlit() {
                    MaterialPipeline::Unlit
                } else {
                    MaterialPipeline::Pbr
                }
            }
        }
    }

    /// Read the typed KHR PBR extensions (ior/specular/transmission/volume) and
    /// the raw-JSON clearcoat/sheen/anisotropy extensions into [`MaterialExt`].
    fn apply_pbr_extensions(
        &mut self,
        material_name: &str,
        material: &gltf::Material<'a>,
        shared_uv_transform: MaterialUvTransform,
        ext: &mut MaterialExt,
    ) {
        if let Some(ior) = material.ior() {
            ext.ior = Some(ior);
        }
        if let Some(specular) = material.specular() {
            ext.specular = Some(specular.specular_factor());
            ext.specular_color = Some(specular.specular_color_factor());
            let factor_info = specular.specular_texture();
            let color_info = specular.specular_color_texture();
            let factor_source = factor_info.as_ref().map(|info| info.texture().index());
            let color_source = color_info.as_ref().map(|info| info.texture().index());
            let same_source = factor_source.is_some() && factor_source == color_source;
            let (specular_texture, specular_sampler, color_texture, color_sampler) = if same_source
            {
                let factor_sampler = factor_info
                    .as_ref()
                    .map(|info| gltf_sampler_to_model(&info.texture().sampler()));
                let (combined, color_sampler) =
                    self.intern_info_with_sampler(color_info, ColorSpace::Srgb);
                let factor_sampler = combined.and(factor_sampler);
                (combined, factor_sampler, combined, color_sampler)
            } else {
                let (factor_texture, factor_sampler) =
                    self.intern_info_with_sampler(factor_info, ColorSpace::Linear);
                let (color_texture, color_sampler) =
                    self.intern_info_with_sampler(color_info, ColorSpace::Srgb);
                (factor_texture, factor_sampler, color_texture, color_sampler)
            };
            ext.specular_texture = specular_texture;
            ext.specular_color_texture = color_texture;
            // The renderer has one combined specular map. The material loader
            // prefers the color texture when both source maps are present, so
            // carry the sampler for that same chosen texture.
            ext.samplers.specular = if color_texture.is_some() {
                color_sampler
            } else {
                specular_sampler
            };
            if specular_texture.is_some()
                && color_texture.is_some()
                && specular_sampler != color_sampler
            {
                self.diagnostics.push(format!(
                    "material '{material_name}': KHR_materials_specular factor and color textures \
                     use different samplers; Acacia's combined specular slot uses the color \
                     texture sampler"
                ));
            }
            if factor_source
                .zip(color_source)
                .is_some_and(|(factor, color)| factor != color)
            {
                self.diagnostics.push(format!(
                    "material '{material_name}': KHR_materials_specular factor and color maps \
                     reference distinct source textures; Acacia's combined specular slot uses \
                     the color map's RGB and ignores the factor map's alpha"
                ));
            }
        }
        if let Some(transmission) = material.transmission() {
            ext.transmission = Some(transmission.transmission_factor());
            let (texture, sampler) = self
                .intern_info_with_sampler(transmission.transmission_texture(), ColorSpace::Linear);
            ext.transmission_texture = texture;
            ext.samplers.transmission = sampler;
        }
        if let Some(volume) = material.volume() {
            ext.thickness = Some(volume.thickness_factor());
            let (texture, sampler) =
                self.intern_info_with_sampler(volume.thickness_texture(), ColorSpace::Linear);
            ext.thickness_texture = texture;
            ext.samplers.thickness = sampler;
            ext.attenuation_color = Some(volume.attenuation_color());
            ext.attenuation_distance = Some(volume.attenuation_distance());
        }

        // Clearcoat / sheen / anisotropy are not enabled as typed features in
        // the gltf crate, so they are read from the raw extension JSON.
        if let Some(cc) = material
            .extension_value("KHR_materials_clearcoat")
            .map(parse_clearcoat)
        {
            ext.clearcoat = Some(cc.factor);
            ext.clearcoat_roughness = Some(cc.roughness);
            let (texture, sampler) =
                self.intern_texture_at_with_sampler(cc.texture, ColorSpace::Linear);
            ext.clearcoat_texture = texture;
            ext.samplers.clearcoat = sampler;
            let (texture, sampler) =
                self.intern_texture_at_with_sampler(cc.roughness_texture, ColorSpace::Linear);
            ext.clearcoat_roughness_texture = texture;
            ext.samplers.clearcoat_roughness = sampler;
            let (texture, sampler) =
                self.intern_texture_at_with_sampler(cc.normal_texture, ColorSpace::Linear);
            ext.clearcoat_normal_texture = texture;
            ext.samplers.clearcoat_normal = sampler;
        }
        if let Some(sheen) = material
            .extension_value("KHR_materials_sheen")
            .map(parse_sheen)
        {
            ext.sheen_color = Some(sheen.color);
            ext.sheen_roughness = Some(sheen.roughness);
            let (texture, sampler) =
                self.intern_texture_at_with_sampler(sheen.color_texture, ColorSpace::Srgb);
            ext.sheen_color_texture = texture;
            ext.samplers.sheen_color = sampler;
            let (texture, sampler) =
                self.intern_texture_at_with_sampler(sheen.roughness_texture, ColorSpace::Linear);
            ext.sheen_roughness_texture = texture;
            ext.samplers.sheen_roughness = sampler;
        }
        if let Some(aniso) = material
            .extension_value("KHR_materials_anisotropy")
            .map(parse_anisotropy)
        {
            let (texture, sampler) =
                self.intern_texture_at_with_sampler(aniso.texture, ColorSpace::Linear);
            if aniso.strength != 0.0 || texture.is_some() {
                ext.anisotropy_strength = Some(aniso.strength);
                ext.anisotropy_rotation = Some(aniso.rotation);
                ext.anisotropy_texture = texture;
                ext.samplers.anisotropy = sampler;
            }
        }

        self.diagnose_shared_extension_samplers(material_name, &ext.samplers);
        self.diagnose_extension_texture_transforms(material_name, material, shared_uv_transform);
    }

    fn diagnose_texture_transform(
        &mut self,
        material_name: &str,
        selected_slot: &str,
        selected: Option<MaterialUvTransform>,
        slots: &[(&str, bool, Option<MaterialUvTransform>)],
    ) {
        let selected = selected.unwrap_or(IDENTITY_MATERIAL_UV_TRANSFORM);
        for (slot, present, transform) in slots {
            if !*present || *slot == selected_slot {
                continue;
            }
            let transform = (*transform).unwrap_or(IDENTITY_MATERIAL_UV_TRANSFORM);
            if transform == selected {
                continue;
            }
            let source = if selected_slot == "base-color" {
                "the base-color slot".to_string()
            } else {
                format!(
                    "the {selected_slot} slot selected because no base-color texture is authored"
                )
            };
            self.diagnostics.push(format!(
                "material '{material_name}': KHR_texture_transform on the {slot} slot differs \
                 from {source}; Acacia applies a single transform per material"
            ));
        }
    }

    fn diagnose_extension_texture_transforms(
        &mut self,
        material_name: &str,
        material: &gltf::Material<'a>,
        shared_uv_transform: MaterialUvTransform,
    ) {
        let typed_slots = [
            (
                "KHR_materials_specular.specularTexture",
                material
                    .specular()
                    .and_then(|specular| specular.specular_texture()),
            ),
            (
                "KHR_materials_specular.specularColorTexture",
                material
                    .specular()
                    .and_then(|specular| specular.specular_color_texture()),
            ),
            (
                "KHR_materials_transmission.transmissionTexture",
                material
                    .transmission()
                    .and_then(|transmission| transmission.transmission_texture()),
            ),
            (
                "KHR_materials_volume.thicknessTexture",
                material
                    .volume()
                    .and_then(|volume| volume.thickness_texture()),
            ),
        ];
        for (slot, info) in typed_slots {
            let Some(info) = info else {
                continue;
            };
            let transform = info
                .texture_transform()
                .map(|transform| (transform.offset(), transform.rotation(), transform.scale()))
                .unwrap_or(IDENTITY_MATERIAL_UV_TRANSFORM);
            if transform == shared_uv_transform {
                continue;
            }
            self.diagnostics.push(format!(
                "material '{material_name}': {slot} uses a UV transform that differs from \
                 Acacia's selected shared material transform; extension texture slots cannot be \
                 transformed independently"
            ));
        }

        for (extension, slots) in [
            (
                "KHR_materials_clearcoat",
                &[
                    "clearcoatTexture",
                    "clearcoatRoughnessTexture",
                    "clearcoatNormalTexture",
                ][..],
            ),
            (
                "KHR_materials_sheen",
                &["sheenColorTexture", "sheenRoughnessTexture"][..],
            ),
            ("KHR_materials_anisotropy", &["anisotropyTexture"][..]),
        ] {
            let Some(value) = material.extension_value(extension) else {
                continue;
            };
            for slot in slots {
                let Some(texture_info) = value.get(slot) else {
                    continue;
                };
                let transform = raw_texture_info_transform(texture_info)
                    .unwrap_or(IDENTITY_MATERIAL_UV_TRANSFORM);
                if transform == shared_uv_transform {
                    continue;
                }
                self.diagnostics.push(format!(
                    "material '{material_name}': {extension}.{slot} uses a UV transform that \
                     differs from Acacia's selected shared material transform; extension texture \
                     slots cannot be transformed independently"
                ));
            }
        }
    }

    // -- Textures --------------------------------------------------------

    fn resolve_slot(
        &mut self,
        override_id: Option<AssetId>,
        texture: Option<gltf::Texture<'a>>,
        color_space: ColorSpace,
    ) -> (Option<TextureBinding>, Option<TextureSampler>) {
        if let Some(id) = override_id {
            return (Some(self.bind_resolved(id)), None);
        }
        if let Some(texture) = texture {
            let sampler = gltf_sampler_to_model(&texture.sampler());
            if let Some(binding) = self.intern_texture(&texture, color_space) {
                return (Some(binding), Some(sampler));
            }
        }
        (None, None)
    }

    fn intern_info_with_sampler(
        &mut self,
        info: Option<gltf::texture::Info<'a>>,
        color_space: ColorSpace,
    ) -> (Option<usize>, Option<TextureSampler>) {
        let Some(texture) = info.map(|info| info.texture()) else {
            return (None, None);
        };
        let sampler = gltf_sampler_to_model(&texture.sampler());
        let index = match self.intern_texture(&texture, color_space) {
            Some(TextureBinding::Texture(index)) => Some(index),
            _ => None,
        };
        (index, index.map(|_| sampler))
    }

    fn intern_texture_at_with_sampler(
        &mut self,
        index: Option<usize>,
        color_space: ColorSpace,
    ) -> (Option<usize>, Option<TextureSampler>) {
        let Some(index) = index else {
            return (None, None);
        };
        let document = self.document;
        let Some(texture) = document.textures().nth(index) else {
            return (None, None);
        };
        let sampler = gltf_sampler_to_model(&texture.sampler());
        let index = match self.intern_texture(&texture, color_space) {
            Some(TextureBinding::Texture(index)) => Some(index),
            _ => None,
        };
        (index, index.map(|_| sampler))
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
            self.diagnostics.push(format!(
                "material '{material_name}': extension texture samplers differ across the shared \
                 specular/transmission/thickness/anisotropy GPU sampler binding; using the \
                 {selected_slot} sampler for {}",
                divergent.join(", ")
            ));
        }
    }

    fn intern_texture(
        &mut self,
        texture: &gltf::Texture<'a>,
        color_space: ColorSpace,
    ) -> Option<TextureBinding> {
        let image_index = texture.source().index();
        let resolved = self.images.get(image_index);

        // A sidecar `[textures]` override wins: bind the project asset instead
        // of embedding the source bytes.
        if let Some(image) = resolved {
            if !image.reference.is_empty() {
                if let Some(id) = self.settings.texture_asset_id(&image.reference) {
                    return Some(TextureBinding::Texture(self.intern_resolved(id)));
                }
            }
        }

        let effective = effective_color_space(self.settings, color_space);
        let texture_index = texture.index();
        if let Some(&(doc_index, existing)) = self.texture_by_gltf.get(&texture_index) {
            if existing != effective {
                self.diagnostics.push(format!(
                    "texture {texture_index} is sampled in both {} and {} color spaces; \
                     keeping {}",
                    color_space_name(existing),
                    color_space_name(effective),
                    color_space_name(existing),
                ));
            }
            return Some(TextureBinding::Texture(doc_index));
        }

        let Some(image) = resolved else {
            self.diagnostics.push(format!(
                "texture {texture_index} references image {image_index} which is out of range; \
                 the slot is left unbound"
            ));
            return None;
        };
        if !image.resolved || image.bytes.is_empty() {
            self.diagnostics.push(format!(
                "texture {texture_index} references image {image_index} which could not be \
                 resolved; the slot is left unbound"
            ));
            return None;
        }

        let sampler = gltf_sampler_to_model(&texture.sampler());
        let doc_index = self.doc.textures.len();
        self.doc.textures.push(ModelTexture {
            source: TextureSource::Embedded {
                bytes: image.bytes.clone(),
                suggested_name: image.suggested_name.clone(),
            },
            sampler: Some(sampler),
            color_space: effective,
        });
        self.texture_by_gltf
            .insert(texture_index, (doc_index, effective));
        Some(TextureBinding::Texture(doc_index))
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

    // -- Skeleton --------------------------------------------------------

    fn build_skeleton(&mut self) {
        if !(self.settings.import_skinning || self.settings.import_animations) {
            return;
        }
        let document = self.document;
        let buffers = self.buffers;
        let skins: Vec<gltf::Skin<'a>> = document.skins().collect();
        let animated_nodes = self.animation_target_nodes();

        // Collect every joint node across all skins with its inverse-bind
        // matrix (first skin that references a joint wins).
        let mut joint_set: HashSet<usize> = HashSet::new();
        let mut ibm_by_node: HashMap<usize, Mat4> = HashMap::new();
        for skin in &skins {
            let joints: Vec<usize> = skin.joints().map(|node| node.index()).collect();
            let reader = skin.reader(|b| buffers.get(b.index()).map(|d| d.0.as_slice()));
            let ibms: Vec<Mat4> = reader
                .read_inverse_bind_matrices()
                .map(|iter| iter.map(|m| Mat4::from_cols_array_2d(&m)).collect())
                .unwrap_or_default();
            for (i, &joint) in joints.iter().enumerate() {
                joint_set.insert(joint);
                let ibm = ibms.get(i).copied().unwrap_or(Mat4::IDENTITY);
                ibm_by_node.entry(joint).or_insert(ibm);
            }
        }
        let mut skeleton_nodes: HashSet<usize> = joint_set
            .iter()
            .copied()
            .chain(animated_nodes.iter().copied())
            .collect();
        let seeds: Vec<usize> = skeleton_nodes.iter().copied().collect();
        for seed in seeds {
            let mut current = self.node_parent.get(&seed).copied();
            while let Some(parent) = current {
                skeleton_nodes.insert(parent);
                current = self.node_parent.get(&parent).copied();
            }
        }
        if skeleton_nodes.is_empty() {
            return;
        }

        // Assign bone indices in scene DFS order so parents precede children,
        // then append any skeleton nodes that are not reachable from a scene.
        let mut skeleton = ModelSkeleton::default();
        let order = self.scene_order.clone();
        for node_idx in order {
            if skeleton_nodes.contains(&node_idx) {
                self.push_bone(node_idx, &mut skeleton, &ibm_by_node);
            }
        }
        let mut remaining: Vec<usize> = skeleton_nodes.into_iter().collect();
        remaining.sort_by_key(|node_idx| (self.node_depth(*node_idx), *node_idx));
        for node_idx in remaining {
            self.push_bone(node_idx, &mut skeleton, &ibm_by_node);
        }
        self.doc.skeleton = Some(skeleton);
    }

    fn push_bone(
        &mut self,
        node_idx: usize,
        skeleton: &mut ModelSkeleton,
        ibm_by_node: &HashMap<usize, Mat4>,
    ) {
        if self.bone_index.contains_key(&node_idx) {
            return;
        }
        let document = self.document;
        let Some(node) = document.nodes().nth(node_idx) else {
            return;
        };
        let bone_idx = skeleton.bone_names.len() as u16;
        self.bone_index.insert(node_idx, bone_idx);
        skeleton.bone_names.push(bone_name(&node));
        skeleton
            .parent_indices
            .push(self.nearest_bone_parent(node_idx));
        skeleton.rest_pose.push(bone_transform_of(&node));
        skeleton.inverse_bind_matrices.push(
            ibm_by_node
                .get(&node_idx)
                .copied()
                .unwrap_or(Mat4::IDENTITY),
        );
        skeleton.model_node_indices.push(None);
        skeleton
            .model_node_import_scales
            .push(if self.node_parent.contains_key(&node_idx) {
                1.0
            } else {
                self.settings.scale
            });
    }

    fn nearest_bone_parent(&self, node_idx: usize) -> i16 {
        let mut current = self.node_parent.get(&node_idx).copied();
        while let Some(parent) = current {
            if let Some(&bone) = self.bone_index.get(&parent) {
                return bone as i16;
            }
            current = self.node_parent.get(&parent).copied();
        }
        -1
    }

    fn node_depth(&self, node_idx: usize) -> usize {
        let mut depth = 0;
        let mut current = self.node_parent.get(&node_idx).copied();
        while let Some(parent) = current {
            depth += 1;
            if depth > self.node_parent.len() {
                break;
            }
            current = self.node_parent.get(&parent).copied();
        }
        depth
    }

    fn animation_target_nodes(&self) -> HashSet<usize> {
        if !self.settings.import_animations {
            return HashSet::new();
        }

        let mut animated_nodes = HashSet::new();
        for animation in self.document.animations() {
            for channel in animation.channels() {
                let property = channel.target().property();
                if matches!(
                    property,
                    Property::Translation | Property::Rotation | Property::Scale
                ) || (self.settings.import_morphs && property == Property::MorphTargetWeights)
                {
                    animated_nodes.insert(channel.target().node().index());
                }
            }
        }
        animated_nodes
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
        let document = self.document;
        let scale = self.settings.scale;
        let order = self.scene_order.clone();
        for node_idx in order {
            let Some(node) = document.nodes().nth(node_idx) else {
                continue;
            };
            let parent = self
                .node_parent
                .get(&node_idx)
                .and_then(|p| self.node_index.get(p).copied());
            let is_root = !self.node_parent.contains_key(&node_idx);
            let name = node_name(&node);
            let mut transform = transform_of(&node);
            if is_root && scale != 1.0 {
                transform.position = mul3(transform.position, scale);
                transform.scale = mul3(transform.scale, scale);
            }

            let attachment = if let Some(mesh) = node.mesh() {
                let skin = node.skin();
                let meshes = self.get_or_build_mesh(&mesh, skin.as_ref());
                if meshes.len() > 1 {
                    // A multi-primitive mesh becomes a plain parent node with
                    // one child per primitive; `node_build` renders one mesh
                    // per node.
                    let parent_idx = self.push_node(
                        name.clone(),
                        format!("node/{node_idx}"),
                        transform,
                        parent,
                        NodeAttachment::None,
                    );
                    self.node_index.insert(node_idx, parent_idx);
                    for (p, &mesh_index) in meshes.iter().enumerate() {
                        self.push_node(
                            format!("{name} Primitive {p}"),
                            format!("node/{node_idx}/primitive/{p}"),
                            ModelTransform::default(),
                            Some(parent_idx),
                            NodeAttachment::Mesh { mesh: mesh_index },
                        );
                    }
                    continue;
                }
                match meshes.first() {
                    Some(&mesh_index) => NodeAttachment::Mesh { mesh: mesh_index },
                    None => NodeAttachment::None,
                }
            } else if let Some(light) = node.light() {
                NodeAttachment::Light(light_to_model(&light))
            } else if let Some(camera) = node.camera() {
                NodeAttachment::Camera(camera_to_model(&camera))
            } else {
                NodeAttachment::None
            };

            let doc_index = self.push_node(
                name,
                format!("node/{node_idx}"),
                transform,
                parent,
                attachment,
            );
            self.node_index.insert(node_idx, doc_index);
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

    fn get_or_build_mesh(
        &mut self,
        mesh: &gltf::Mesh<'a>,
        skin: Option<&gltf::Skin<'a>>,
    ) -> Vec<usize> {
        let key = (mesh.index(), skin.map(|s| s.index()));
        if let Some(existing) = self.mesh_cache.get(&key) {
            return existing.clone();
        }
        let target_names = morph_target_names(mesh);
        let label = mesh_label(mesh);
        let mut result = Vec::new();
        for primitive in mesh.primitives() {
            if let Some(index) = self.build_primitive(&primitive, skin, &target_names, &label) {
                result.push(index);
            }
        }
        self.mesh_cache.insert(key, result.clone());
        result
    }

    fn build_primitive(
        &mut self,
        primitive: &gltf::Primitive<'a>,
        skin: Option<&gltf::Skin<'a>>,
        target_names: &[String],
        label: &str,
    ) -> Option<usize> {
        let mode = primitive.mode();
        let buffers = self.buffers;
        let reader = primitive.reader(|b| buffers.get(b.index()).map(|d| d.0.as_slice()));

        let positions: Vec<[f32; 3]> = match reader.read_positions() {
            Some(iter) => iter.collect(),
            None => {
                self.diagnostics.push(format!(
                    "{label}: a primitive has no readable POSITION attribute (possibly \
                     compressed) and was skipped"
                ));
                return None;
            }
        };
        if positions.is_empty() {
            return None;
        }

        let base_indices: Vec<u32> = match reader.read_indices() {
            Some(indices) => indices.into_u32().collect(),
            None => (0..positions.len() as u32).collect(),
        };
        let indices = match mode {
            Mode::Triangles => base_indices,
            Mode::TriangleStrip => strip_to_triangles(&base_indices),
            Mode::TriangleFan => fan_to_triangles(&base_indices),
            other => {
                self.diagnostics.push(format!(
                    "{label}: a primitive uses {} topology, which Acacia does not import; \
                     it was skipped",
                    mode_name(other)
                ));
                return None;
            }
        };
        if indices.len() < 3 {
            return None;
        }

        let normals: Vec<[f32; 3]> = reader
            .read_normals()
            .map(|iter| iter.collect())
            .unwrap_or_default();

        let flip_v = self.settings.flip_uv_v;
        let mut uv_sets: Vec<Vec<[f32; 2]>> = Vec::new();
        let mut set = 0;
        while let Some(iter) = reader.read_tex_coords(set) {
            uv_sets.push(
                iter.into_f32()
                    .map(|uv| if flip_v { [uv[0], 1.0 - uv[1]] } else { uv })
                    .collect(),
            );
            set += 1;
        }

        let colors: Vec<[f32; 4]> = reader
            .read_colors(0)
            .map(|colors| colors.into_rgba_f32().collect())
            .unwrap_or_default();
        let tangents: Vec<[f32; 4]> = reader
            .read_tangents()
            .map(|iter| iter.collect())
            .unwrap_or_default();

        let material_slot = self.material_slot_for(&primitive.material());
        let skin_index = self.build_primitive_skin(&reader, positions.len(), skin);
        let morph_targets = self.build_primitive_morphs(&reader, target_names);

        let index = self.doc.meshes.len();
        self.doc.meshes.push(ModelMesh {
            positions,
            normals,
            uv_sets,
            colors,
            tangents,
            indices,
            material_slot,
            skin: skin_index,
            morph_targets,
        });
        Some(index)
    }

    fn build_primitive_skin<'s, F>(
        &mut self,
        reader: &gltf::mesh::Reader<'s, 'a, F>,
        vertex_count: usize,
        skin: Option<&gltf::Skin<'a>>,
    ) -> Option<usize>
    where
        F: Clone + Fn(gltf::Buffer<'s>) -> Option<&'a [u8]>,
    {
        if !self.settings.import_skinning || self.doc.skeleton.is_none() {
            return None;
        }
        let skin = skin?;
        reader.read_joints(0)?;

        let joint_bones: Vec<u16> = skin
            .joints()
            .map(|node| self.bone_index.get(&node.index()).copied().unwrap_or(0))
            .collect();

        let mut joint_sets: Vec<Vec<[u16; 4]>> = Vec::new();
        let mut weight_sets: Vec<Vec<[f32; 4]>> = Vec::new();
        let mut set = 0;
        while let (Some(joints), Some(weights)) =
            (reader.read_joints(set), reader.read_weights(set))
        {
            joint_sets.push(joints.into_u16().collect());
            weight_sets.push(weights.into_f32().collect());
            set += 1;
        }

        let mut model_skin = ModelSkin::default();
        for vertex in 0..vertex_count {
            let mut joints = Vec::new();
            let mut weights = Vec::new();
            for group in 0..joint_sets.len() {
                let j = joint_sets[group].get(vertex).copied().unwrap_or([0; 4]);
                let w = weight_sets[group].get(vertex).copied().unwrap_or([0.0; 4]);
                for k in 0..4 {
                    if w[k] > 0.0 {
                        let bone = joint_bones.get(j[k] as usize).copied().unwrap_or(0);
                        joints.push(bone);
                        weights.push(w[k]);
                    }
                }
            }
            model_skin
                .influences
                .push(ModelInfluence { joints, weights });
        }
        let index = self.doc.skins.len();
        self.doc.skins.push(model_skin);
        Some(index)
    }

    fn build_primitive_morphs<'s, F>(
        &mut self,
        reader: &gltf::mesh::Reader<'s, 'a, F>,
        target_names: &[String],
    ) -> Vec<usize>
    where
        F: Clone + Fn(gltf::Buffer<'s>) -> Option<&'a [u8]>,
    {
        let mut targets = Vec::new();
        if !self.settings.import_morphs {
            return targets;
        }
        for (target, (positions, normals, _tangents)) in reader.read_morph_targets().enumerate() {
            let position_deltas: Vec<[f32; 3]> =
                positions.map(|iter| iter.collect()).unwrap_or_default();
            if position_deltas.is_empty() {
                continue;
            }
            let normal_deltas: Vec<[f32; 3]> =
                normals.map(|iter| iter.collect()).unwrap_or_default();
            let name = target_names
                .get(target)
                .cloned()
                .unwrap_or_else(|| format!("Morph{target}"));
            let index = self.doc.morphs.len();
            self.doc.morphs.push(ModelMorph {
                name,
                position_deltas,
                normal_deltas,
            });
            targets.push(index);
        }
        targets
    }

    // -- Animation -------------------------------------------------------

    fn build_animations(&mut self) {
        if !self.settings.import_animations || self.doc.skeleton.is_none() {
            return;
        }
        let document = self.document;
        let buffers = self.buffers;
        let sample_rate = self.settings.animation_sample_rate;
        let looping = self.settings.animation_loop;
        let cubic_mode = self.settings.cubic_spline;
        let animations: Vec<gltf::Animation<'a>> = document.animations().collect();

        for (anim_index, anim) in animations.iter().enumerate() {
            let mut bone_accums: HashMap<u16, BoneAccum> = HashMap::new();
            let mut morph_accums: Vec<MorphAccum> = Vec::new();
            let mut duration = 0.0f32;

            for channel in anim.channels() {
                let target = channel.target();
                let node_idx = target.node().index();
                let interp = interp_of(channel.sampler().interpolation());
                let reader = channel.reader(|b| buffers.get(b.index()).map(|d| d.0.as_slice()));
                let times: Vec<f32> = match reader.read_inputs() {
                    Some(iter) => iter.collect(),
                    None => continue,
                };
                if let Some(&last) = times.last() {
                    duration = duration.max(last);
                }
                let property = target.property();
                match property {
                    Property::Translation | Property::Rotation | Property::Scale => {
                        let bone = match self.bone_index.get(&node_idx) {
                            Some(&bone) => bone,
                            None => {
                                self.diagnostics.push(
                                    "an animation channel targets a node that is not a skeleton \
                                     bone; the channel was skipped"
                                        .to_string(),
                                );
                                continue;
                            }
                        };
                        let Some(outputs) = reader.read_outputs() else {
                            continue;
                        };
                        let accum = bone_accums.entry(bone).or_default();
                        match outputs {
                            ReadOutputs::Translations(iter) => {
                                accum.translation = Some(RawVec3 {
                                    times,
                                    values: iter.collect(),
                                    interp,
                                });
                            }
                            ReadOutputs::Scales(iter) => {
                                accum.scale = Some(RawVec3 {
                                    times,
                                    values: iter.collect(),
                                    interp,
                                });
                            }
                            ReadOutputs::Rotations(rotations) => {
                                accum.rotation = Some(RawQuat {
                                    times,
                                    values: rotations.into_f32().collect(),
                                    interp,
                                });
                            }
                            ReadOutputs::MorphTargetWeights(_) => {}
                        }
                    }
                    Property::MorphTargetWeights => {
                        if !self.settings.import_morphs {
                            continue;
                        }
                        let Some(ReadOutputs::MorphTargetWeights(weights)) = reader.read_outputs()
                        else {
                            continue;
                        };
                        morph_accums.push(MorphAccum {
                            node_idx,
                            times,
                            weights: weights.into_f32().collect(),
                            interp,
                        });
                    }
                }
            }

            let mut bone_tracks: Vec<ModelBoneTrack> = bone_accums
                .into_iter()
                .map(|(bone, accum)| finalize_bone_track(bone, accum, sample_rate, cubic_mode))
                .collect();
            bone_tracks.sort_by_key(|track| track.bone_index);

            let mut morph_tracks: Vec<ModelMorphTrack> = Vec::new();
            for accum in &morph_accums {
                let names = self.morph_names_for_node(accum.node_idx);
                finalize_morph_tracks(
                    accum,
                    &names,
                    self.bone_index.get(&accum.node_idx).copied(),
                    sample_rate,
                    cubic_mode,
                    &mut morph_tracks,
                );
            }
            morph_tracks.sort_by(|a, b| {
                a.target_name
                    .cmp(&b.target_name)
                    .then_with(|| a.target_bone_index.cmp(&b.target_bone_index))
            });

            if bone_tracks.is_empty() && morph_tracks.is_empty() {
                continue;
            }

            self.doc.animations.push(ModelAnimation {
                name: anim_name(anim, anim_index),
                duration,
                sample_rate,
                looping,
                bone_tracks,
                morph_tracks,
            });
        }
    }

    fn morph_names_for_node(&self, node_idx: usize) -> Vec<String> {
        let document = self.document;
        document
            .nodes()
            .nth(node_idx)
            .and_then(|node| node.mesh())
            .map(|mesh| morph_target_names(&mesh))
            .unwrap_or_default()
    }

    // -- Diagnostics -----------------------------------------------------

    fn build_diagnostics(&mut self) {
        let document = self.document;
        let required: HashSet<String> = document
            .extensions_required()
            .map(|ext| ext.to_string())
            .collect();
        let used: HashSet<String> = document
            .extensions_used()
            .map(|ext| ext.to_string())
            .collect();
        for ext in ["KHR_draco_mesh_compression", "EXT_meshopt_compression"] {
            if used.contains(ext) || required.contains(ext) {
                self.diagnostics.push(format!(
                    "the {ext} mesh-compression extension is present; Acacia does not decode it, \
                     so affected primitives are skipped"
                ));
            }
        }

        let mut diagnostics = std::mem::take(&mut self.diagnostics);
        diagnostics.sort();
        diagnostics.dedup();
        self.doc.diagnostics = diagnostics;
        self.doc.diagnostics_name = "gltf-import".to_string();
    }
}

// -- Scene traversal -----------------------------------------------------

fn compute_scene_order(document: &Document) -> Vec<usize> {
    let mut visited = HashSet::new();
    let mut order = Vec::new();
    if let Some(scene) = document.default_scene() {
        for node in scene.nodes() {
            dfs_order(&node, &mut visited, &mut order);
        }
    }
    for scene in document.scenes() {
        for node in scene.nodes() {
            dfs_order(&node, &mut visited, &mut order);
        }
    }
    order
}

fn dfs_order(node: &gltf::Node, visited: &mut HashSet<usize>, order: &mut Vec<usize>) {
    if !visited.insert(node.index()) {
        return;
    }
    order.push(node.index());
    for child in node.children() {
        dfs_order(&child, visited, order);
    }
}

// -- Animation resampling -------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Interp {
    Step,
    Linear,
    Cubic,
}

fn interp_of(interp: Interpolation) -> Interp {
    match interp {
        Interpolation::Step => Interp::Step,
        Interpolation::Linear => Interp::Linear,
        Interpolation::CubicSpline => Interp::Cubic,
    }
}

struct RawVec3 {
    times: Vec<f32>,
    values: Vec<[f32; 3]>,
    interp: Interp,
}

struct RawQuat {
    times: Vec<f32>,
    values: Vec<[f32; 4]>,
    interp: Interp,
}

#[derive(Default)]
struct BoneAccum {
    translation: Option<RawVec3>,
    rotation: Option<RawQuat>,
    scale: Option<RawVec3>,
}

struct MorphAccum {
    node_idx: usize,
    times: Vec<f32>,
    weights: Vec<f32>,
    interp: Interp,
}

/// Reduce a bone's accumulated T/R/S channels to a single-interpolation track.
///
/// The IR carries one interpolation per bone track, so when every present
/// channel is STEP or every one is LINEAR the keyframes pass through natively.
/// Any CUBICSPLINE channel (or a STEP/LINEAR mix) is either kept as native
/// value keyframes (with tangents dropped) when `cubic_spline = "keyframes"`,
/// or resampled to a dense set of LINEAR keyframes at the sample rate.
fn finalize_bone_track(
    bone: u16,
    accum: BoneAccum,
    rate: f32,
    mode: CubicSplineMode,
) -> ModelBoneTrack {
    let mut interps = Vec::new();
    if let Some(c) = &accum.translation {
        interps.push(c.interp);
    }
    if let Some(c) = &accum.rotation {
        interps.push(c.interp);
    }
    if let Some(c) = &accum.scale {
        interps.push(c.interp);
    }
    let all_step = !interps.is_empty() && interps.iter().all(|i| *i == Interp::Step);
    let all_linear = !interps.is_empty() && interps.iter().all(|i| *i == Interp::Linear);

    if all_step || all_linear {
        let interpolation = if all_step {
            ModelInterpolation::Step
        } else {
            ModelInterpolation::Linear
        };
        return ModelBoneTrack {
            bone_index: bone,
            translations: accum
                .translation
                .as_ref()
                .map(native_vec3_keys)
                .unwrap_or_default(),
            rotations: accum
                .rotation
                .as_ref()
                .map(native_quat_keys)
                .unwrap_or_default(),
            scales: accum
                .scale
                .as_ref()
                .map(native_vec3_keys)
                .unwrap_or_default(),
            interpolation,
        };
    }

    let has_step = interps.iter().any(|i| *i == Interp::Step);
    if mode == CubicSplineMode::Keyframes && !has_step {
        return ModelBoneTrack {
            bone_index: bone,
            translations: accum
                .translation
                .as_ref()
                .map(value_vec3_keys)
                .unwrap_or_default(),
            rotations: accum
                .rotation
                .as_ref()
                .map(value_quat_keys)
                .unwrap_or_default(),
            scales: accum
                .scale
                .as_ref()
                .map(value_vec3_keys)
                .unwrap_or_default(),
            interpolation: ModelInterpolation::Linear,
        };
    }

    // Resample every present channel onto a shared dense grid.
    let mut t0 = f32::INFINITY;
    let mut t1 = f32::NEG_INFINITY;
    for span in [
        accum.translation.as_ref().and_then(span_of),
        accum
            .rotation
            .as_ref()
            .map(|c| (c.times.first(), c.times.last()))
            .and_then(span_pair),
        accum.scale.as_ref().and_then(span_of),
    ]
    .into_iter()
    .flatten()
    {
        t0 = t0.min(span.0);
        t1 = t1.max(span.1);
    }
    if !t0.is_finite() || !t1.is_finite() {
        return ModelBoneTrack {
            bone_index: bone,
            translations: Vec::new(),
            rotations: Vec::new(),
            scales: Vec::new(),
            interpolation: ModelInterpolation::Linear,
        };
    }
    let grid = sample_grid(t0, t1, rate);
    ModelBoneTrack {
        bone_index: bone,
        translations: accum
            .translation
            .as_ref()
            .map(|c| {
                grid.iter()
                    .map(|&t| ModelKeyframe {
                        time: t,
                        value: eval_vec3(c, t),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        rotations: accum
            .rotation
            .as_ref()
            .map(|c| {
                grid.iter()
                    .map(|&t| ModelKeyframe {
                        time: t,
                        value: eval_quat(c, t),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        scales: accum
            .scale
            .as_ref()
            .map(|c| {
                grid.iter()
                    .map(|&t| ModelKeyframe {
                        time: t,
                        value: eval_vec3(c, t),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        interpolation: ModelInterpolation::Linear,
    }
}

fn finalize_morph_tracks(
    accum: &MorphAccum,
    names: &[String],
    target_bone_index: Option<u16>,
    rate: f32,
    mode: CubicSplineMode,
    out: &mut Vec<ModelMorphTrack>,
) {
    let key_count = accum.times.len();
    if key_count == 0 {
        return;
    }
    let per_key = if accum.interp == Interp::Cubic {
        accum.weights.len() / (3 * key_count)
    } else {
        accum.weights.len() / key_count
    };
    if per_key == 0 {
        return;
    }

    for target in 0..per_key {
        let name = names
            .get(target)
            .cloned()
            .unwrap_or_else(|| format!("Morph{target}"));
        let (weights, interpolation) = match accum.interp {
            Interp::Step | Interp::Linear => {
                let keys = (0..key_count)
                    .map(|k| ModelKeyframe {
                        time: accum.times[k],
                        value: accum.weights[k * per_key + target],
                    })
                    .collect();
                let interp = if accum.interp == Interp::Step {
                    ModelInterpolation::Step
                } else {
                    ModelInterpolation::Linear
                };
                (keys, interp)
            }
            Interp::Cubic if mode == CubicSplineMode::Keyframes => {
                let keys = (0..key_count)
                    .map(|k| ModelKeyframe {
                        time: accum.times[k],
                        value: morph_value(&accum.weights, per_key, k, target),
                    })
                    .collect();
                (keys, ModelInterpolation::Linear)
            }
            Interp::Cubic => {
                let t0 = accum.times[0];
                let t1 = accum.times[key_count - 1];
                let grid = sample_grid(t0, t1, rate);
                let keys = grid
                    .iter()
                    .map(|&t| ModelKeyframe {
                        time: t,
                        value: eval_morph_cubic(&accum.times, &accum.weights, per_key, target, t),
                    })
                    .collect();
                (keys, ModelInterpolation::Linear)
            }
        };
        out.push(ModelMorphTrack {
            target_name: name,
            target_bone_index,
            weights,
            interpolation,
        });
    }
}

fn span_of(c: &RawVec3) -> Option<(f32, f32)> {
    span_pair((c.times.first(), c.times.last()))
}

fn span_pair(pair: (Option<&f32>, Option<&f32>)) -> Option<(f32, f32)> {
    match pair {
        (Some(&a), Some(&b)) => Some((a, b)),
        _ => None,
    }
}

fn sample_grid(t0: f32, t1: f32, rate: f32) -> Vec<f32> {
    if !(t1 > t0) || !(rate > 0.0) {
        return vec![t0];
    }
    let step = 1.0 / rate;
    let mut times = Vec::new();
    let mut t = t0;
    while t < t1 {
        times.push(t);
        t += step;
    }
    times.push(t1);
    times
}

fn native_vec3_keys(c: &RawVec3) -> Vec<ModelKeyframe<Vec3>> {
    c.times
        .iter()
        .zip(c.values.iter())
        .map(|(&time, &value)| ModelKeyframe {
            time,
            value: Vec3::from(value),
        })
        .collect()
}

fn native_quat_keys(c: &RawQuat) -> Vec<ModelKeyframe<Quat>> {
    c.times
        .iter()
        .zip(c.values.iter())
        .map(|(&time, &value)| ModelKeyframe {
            time,
            value: quat_norm(value),
        })
        .collect()
}

fn value_vec3_keys(c: &RawVec3) -> Vec<ModelKeyframe<Vec3>> {
    if c.interp != Interp::Cubic {
        return native_vec3_keys(c);
    }
    c.times
        .iter()
        .enumerate()
        .map(|(k, &time)| ModelKeyframe {
            time,
            value: Vec3::from(cubic_vec3(&c.values, k)),
        })
        .collect()
}

fn value_quat_keys(c: &RawQuat) -> Vec<ModelKeyframe<Quat>> {
    if c.interp != Interp::Cubic {
        return native_quat_keys(c);
    }
    c.times
        .iter()
        .enumerate()
        .map(|(k, &time)| ModelKeyframe {
            time,
            value: quat_norm(cubic_quat(&c.values, k)),
        })
        .collect()
}

fn segment(times: &[f32], t: f32) -> (usize, usize, f32) {
    let n = times.len();
    if n == 0 {
        return (0, 0, 0.0);
    }
    if t <= times[0] {
        return (0, 0, 0.0);
    }
    let last = n - 1;
    if t >= times[last] {
        return (last, last, 0.0);
    }
    let mut k0 = 0;
    for k in 0..last {
        if times[k] <= t && t < times[k + 1] {
            k0 = k;
            break;
        }
    }
    let dt = times[k0 + 1] - times[k0];
    let s = if dt > 0.0 { (t - times[k0]) / dt } else { 0.0 };
    (k0, k0 + 1, s)
}

fn eval_vec3(c: &RawVec3, t: f32) -> Vec3 {
    let (k0, k1, s) = segment(&c.times, t);
    match c.interp {
        Interp::Step => Vec3::from(c.values.get(k0).copied().unwrap_or([0.0; 3])),
        Interp::Linear => {
            let a = Vec3::from(c.values.get(k0).copied().unwrap_or([0.0; 3]));
            if k0 == k1 {
                return a;
            }
            let b = Vec3::from(c.values.get(k1).copied().unwrap_or([0.0; 3]));
            a.lerp(b, s)
        }
        Interp::Cubic => {
            let v0 = Vec3::from(cubic_vec3(&c.values, k0));
            if k0 == k1 {
                return v0;
            }
            let out0 = Vec3::from(cubic_out_vec3(&c.values, k0));
            let in1 = Vec3::from(cubic_in_vec3(&c.values, k1));
            let v1 = Vec3::from(cubic_vec3(&c.values, k1));
            let dt = c.times[k1] - c.times[k0];
            hermite_vec3(v0, out0, v1, in1, dt, s)
        }
    }
}

fn eval_quat(c: &RawQuat, t: f32) -> Quat {
    let (k0, k1, s) = segment(&c.times, t);
    match c.interp {
        Interp::Step => quat_norm(c.values.get(k0).copied().unwrap_or([0.0, 0.0, 0.0, 1.0])),
        Interp::Linear => {
            let a = quat_norm(c.values.get(k0).copied().unwrap_or([0.0, 0.0, 0.0, 1.0]));
            if k0 == k1 {
                return a;
            }
            let b = quat_norm(c.values.get(k1).copied().unwrap_or([0.0, 0.0, 0.0, 1.0]));
            a.slerp(b, s)
        }
        Interp::Cubic => {
            let v0 = quat_norm(cubic_quat(&c.values, k0));
            if k0 == k1 {
                return v0;
            }
            let out0 = quat_raw(cubic_out_quat(&c.values, k0));
            let in1 = quat_raw(cubic_in_quat(&c.values, k1));
            let v1 = quat_norm(cubic_quat(&c.values, k1));
            let dt = c.times[k1] - c.times[k0];
            hermite_quat(v0, out0, v1, in1, dt, s)
        }
    }
}

fn eval_morph_cubic(times: &[f32], weights: &[f32], per_key: usize, target: usize, t: f32) -> f32 {
    let (k0, k1, s) = segment(times, t);
    let v0 = morph_value(weights, per_key, k0, target);
    if k0 == k1 {
        return v0;
    }
    let out0 = morph_out(weights, per_key, k0, target);
    let in1 = morph_in(weights, per_key, k1, target);
    let v1 = morph_value(weights, per_key, k1, target);
    let dt = times[k1] - times[k0];
    let (h00, h10, h01, h11) = hermite_basis(s);
    v0 * h00 + out0 * (h10 * dt) + v1 * h01 + in1 * (h11 * dt)
}

fn hermite_basis(s: f32) -> (f32, f32, f32, f32) {
    let s2 = s * s;
    let s3 = s2 * s;
    (
        2.0 * s3 - 3.0 * s2 + 1.0,
        s3 - 2.0 * s2 + s,
        -2.0 * s3 + 3.0 * s2,
        s3 - s2,
    )
}

fn hermite_vec3(v0: Vec3, out0: Vec3, v1: Vec3, in1: Vec3, dt: f32, s: f32) -> Vec3 {
    let (h00, h10, h01, h11) = hermite_basis(s);
    v0 * h00 + out0 * (h10 * dt) + v1 * h01 + in1 * (h11 * dt)
}

fn hermite_quat(v0: Quat, out0: Quat, v1: Quat, in1: Quat, dt: f32, s: f32) -> Quat {
    let (h00, h10, h01, h11) = hermite_basis(s);
    let r = quat_vec4(v0) * h00
        + quat_vec4(out0) * (h10 * dt)
        + quat_vec4(v1) * h01
        + quat_vec4(in1) * (h11 * dt);
    Quat::from_vec4(r).normalize()
}

fn quat_vec4(q: Quat) -> Vec4 {
    Vec4::new(q.x, q.y, q.z, q.w)
}

fn cubic_vec3(values: &[[f32; 3]], k: usize) -> [f32; 3] {
    values.get(3 * k + 1).copied().unwrap_or([0.0; 3])
}
fn cubic_out_vec3(values: &[[f32; 3]], k: usize) -> [f32; 3] {
    values.get(3 * k + 2).copied().unwrap_or([0.0; 3])
}
fn cubic_in_vec3(values: &[[f32; 3]], k: usize) -> [f32; 3] {
    values.get(3 * k).copied().unwrap_or([0.0; 3])
}
fn cubic_quat(values: &[[f32; 4]], k: usize) -> [f32; 4] {
    values
        .get(3 * k + 1)
        .copied()
        .unwrap_or([0.0, 0.0, 0.0, 1.0])
}
fn cubic_out_quat(values: &[[f32; 4]], k: usize) -> [f32; 4] {
    values
        .get(3 * k + 2)
        .copied()
        .unwrap_or([0.0, 0.0, 0.0, 0.0])
}
fn cubic_in_quat(values: &[[f32; 4]], k: usize) -> [f32; 4] {
    values.get(3 * k).copied().unwrap_or([0.0, 0.0, 0.0, 0.0])
}

fn morph_value(weights: &[f32], per_key: usize, k: usize, target: usize) -> f32 {
    weights
        .get((3 * k + 1) * per_key + target)
        .copied()
        .unwrap_or(0.0)
}
fn morph_out(weights: &[f32], per_key: usize, k: usize, target: usize) -> f32 {
    weights
        .get((3 * k + 2) * per_key + target)
        .copied()
        .unwrap_or(0.0)
}
fn morph_in(weights: &[f32], per_key: usize, k: usize, target: usize) -> f32 {
    weights
        .get((3 * k) * per_key + target)
        .copied()
        .unwrap_or(0.0)
}

fn quat_norm(v: [f32; 4]) -> Quat {
    let q = Quat::from_array(v);
    if q.length_squared() > 0.0 {
        q.normalize()
    } else {
        Quat::IDENTITY
    }
}

fn quat_raw(v: [f32; 4]) -> Quat {
    Quat::from_array(v)
}

// -- Raw-JSON PBR extensions ---------------------------------------------

struct Clearcoat {
    factor: f32,
    roughness: f32,
    texture: Option<usize>,
    roughness_texture: Option<usize>,
    normal_texture: Option<usize>,
}

fn parse_clearcoat(value: &Value) -> Clearcoat {
    Clearcoat {
        factor: json_f32(value, "clearcoatFactor", 0.0),
        roughness: json_f32(value, "clearcoatRoughnessFactor", 0.0),
        texture: json_texture_index(value, "clearcoatTexture"),
        roughness_texture: json_texture_index(value, "clearcoatRoughnessTexture"),
        normal_texture: json_texture_index(value, "clearcoatNormalTexture"),
    }
}

struct Sheen {
    color: [f32; 3],
    roughness: f32,
    color_texture: Option<usize>,
    roughness_texture: Option<usize>,
}

fn parse_sheen(value: &Value) -> Sheen {
    Sheen {
        color: json_vec3(value, "sheenColorFactor", [0.0, 0.0, 0.0]),
        roughness: json_f32(value, "sheenRoughnessFactor", 0.0),
        color_texture: json_texture_index(value, "sheenColorTexture"),
        roughness_texture: json_texture_index(value, "sheenRoughnessTexture"),
    }
}

struct Anisotropy {
    strength: f32,
    rotation: f32,
    texture: Option<usize>,
}

fn parse_anisotropy(value: &Value) -> Anisotropy {
    Anisotropy {
        strength: json_f32(value, "anisotropyStrength", 0.0),
        rotation: json_f32(value, "anisotropyRotation", 0.0),
        texture: json_texture_index(value, "anisotropyTexture"),
    }
}

fn json_f32(value: &Value, key: &str, default: f32) -> f32 {
    value
        .get(key)
        .and_then(|v| v.as_f64())
        .map(|v| v as f32)
        .unwrap_or(default)
}

fn json_vec3(value: &Value, key: &str, default: [f32; 3]) -> [f32; 3] {
    value
        .get(key)
        .and_then(|v| v.as_array())
        .filter(|arr| arr.len() >= 3)
        .map(|arr| {
            [
                arr[0].as_f64().unwrap_or(default[0] as f64) as f32,
                arr[1].as_f64().unwrap_or(default[1] as f64) as f32,
                arr[2].as_f64().unwrap_or(default[2] as f64) as f32,
            ]
        })
        .unwrap_or(default)
}

fn json_vec2(value: &Value, key: &str, default: [f32; 2]) -> [f32; 2] {
    value
        .get(key)
        .and_then(Value::as_array)
        .filter(|values| values.len() >= 2)
        .map(|values| {
            [
                values[0].as_f64().unwrap_or(default[0] as f64) as f32,
                values[1].as_f64().unwrap_or(default[1] as f64) as f32,
            ]
        })
        .unwrap_or(default)
}

fn parse_raw_texture_transform(value: &Value) -> MaterialUvTransform {
    (
        json_vec2(value, "offset", [0.0, 0.0]),
        json_f32(value, "rotation", 0.0),
        json_vec2(value, "scale", [1.0, 1.0]),
    )
}

fn raw_texture_info_transform(texture_info: &Value) -> Option<MaterialUvTransform> {
    texture_info
        .get("extensions")?
        .get("KHR_texture_transform")
        .map(parse_raw_texture_transform)
}

fn json_texture_index(value: &Value, key: &str) -> Option<usize> {
    value
        .get(key)?
        .get("index")?
        .as_u64()
        .map(|index| index as usize)
}

// -- Small conversions ----------------------------------------------------

fn transform_of(node: &gltf::Node) -> ModelTransform {
    let (position, rotation, scale) = node.transform().decomposed();
    ModelTransform {
        position,
        rotation,
        scale,
    }
}

fn bone_transform_of(node: &gltf::Node) -> ModelBoneTransform {
    let (translation, rotation, scale) = node.transform().decomposed();
    ModelBoneTransform {
        translation: Vec3::from(translation),
        rotation: quat_norm(rotation),
        scale: Vec3::from(scale),
    }
}

fn mul3(v: [f32; 3], s: f32) -> [f32; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

fn light_to_model(light: &gltf::khr_lights_punctual::Light) -> ModelLight {
    let color = light.color();
    let intensity = light.intensity();
    // glTF intensities are physical (lux for directional, candela for
    // point/spot) and angles are already in radians, so they pass straight
    // through. Absent ranges default to a finite 20 units, matching the FBX
    // importer's fallback.
    match light.kind() {
        Kind::Directional => ModelLight::Directional { color, intensity },
        Kind::Point => ModelLight::Point {
            color,
            intensity,
            range: light.range().unwrap_or(20.0),
        },
        Kind::Spot {
            inner_cone_angle,
            outer_cone_angle,
        } => ModelLight::Spot {
            color,
            intensity,
            range: light.range().unwrap_or(20.0),
            inner_angle: inner_cone_angle,
            outer_angle: outer_cone_angle,
        },
    }
}

fn camera_to_model(camera: &gltf::Camera) -> ModelCamera {
    match camera.projection() {
        gltf::camera::Projection::Perspective(p) => {
            let fov = p.yfov().to_degrees().clamp(1.0, 179.0);
            let aspect = p
                .aspect_ratio()
                .filter(|aspect| aspect.is_finite() && *aspect > 0.0)
                .unwrap_or(16.0 / 9.0);
            let near = p.znear().max(0.001);
            let far = p
                .zfar()
                .map(|f| f.max(near + 0.001))
                .unwrap_or_else(|| 1000.0_f32.max(near + 0.001));
            ModelCamera {
                projection: CameraProjection::Perspective,
                fov,
                aspect,
                orthographic_size: 20.0,
                near,
                far,
            }
        }
        gltf::camera::Projection::Orthographic(o) => {
            let xmag = if o.xmag().is_finite() && o.xmag() > 0.0 {
                o.xmag()
            } else {
                10.0
            };
            let ymag = if o.ymag().is_finite() && o.ymag() > 0.0 {
                o.ymag()
            } else {
                10.0
            };
            let near = o.znear().max(0.0);
            let far = o.zfar().max(near + 0.001);
            ModelCamera {
                projection: CameraProjection::Orthographic,
                fov: 60.0,
                aspect: xmag / ymag,
                orthographic_size: ymag * 2.0,
                near,
                far,
            }
        }
    }
}

fn gltf_sampler_to_model(sampler: &gltf::texture::Sampler) -> TextureSampler {
    TextureSampler {
        wrap_u: wrap_of(sampler.wrap_s()),
        wrap_v: wrap_of(sampler.wrap_t()),
        mag: mag_of(sampler.mag_filter()),
        min: min_of(sampler.min_filter()),
        mip: mip_of(sampler.min_filter()),
    }
}

fn wrap_of(wrap: WrappingMode) -> SamplerWrap {
    match wrap {
        WrappingMode::ClampToEdge => SamplerWrap::Clamp,
        WrappingMode::MirroredRepeat => SamplerWrap::Mirror,
        WrappingMode::Repeat => SamplerWrap::Repeat,
    }
}

fn mag_of(filter: Option<MagFilter>) -> SamplerFilter {
    match filter {
        Some(MagFilter::Nearest) => SamplerFilter::Nearest,
        _ => SamplerFilter::Linear,
    }
}

fn min_of(filter: Option<MinFilter>) -> SamplerFilter {
    match filter {
        Some(MinFilter::Nearest)
        | Some(MinFilter::NearestMipmapNearest)
        | Some(MinFilter::NearestMipmapLinear) => SamplerFilter::Nearest,
        _ => SamplerFilter::Linear,
    }
}

fn mip_of(filter: Option<MinFilter>) -> SamplerFilter {
    match filter {
        Some(MinFilter::NearestMipmapNearest) | Some(MinFilter::LinearMipmapNearest) => {
            SamplerFilter::Nearest
        }
        _ => SamplerFilter::Linear,
    }
}

fn effective_color_space(settings: &ResolvedSettings, default: ColorSpace) -> ColorSpace {
    match settings.texture_color_space {
        TextureColorSpacePolicy::Auto => default,
        TextureColorSpacePolicy::Srgb => ColorSpace::Srgb,
        TextureColorSpacePolicy::Linear => ColorSpace::Linear,
    }
}

fn color_space_name(color_space: ColorSpace) -> &'static str {
    match color_space {
        ColorSpace::Srgb => "sRGB",
        ColorSpace::Linear => "linear",
    }
}

fn gltf_alpha_mode(material: &gltf::Material) -> String {
    match material.alpha_mode() {
        gltf::material::AlphaMode::Opaque => "opaque".to_string(),
        gltf::material::AlphaMode::Blend => "blend".to_string(),
        gltf::material::AlphaMode::Mask => {
            format!("cutoff:{}", material.alpha_cutoff().unwrap_or(0.5))
        }
    }
}

fn strip_to_triangles(indices: &[u32]) -> Vec<u32> {
    if indices.len() < 3 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity((indices.len() - 2) * 3);
    for i in 0..indices.len() - 2 {
        let (a, b, c) = if i % 2 == 0 {
            (indices[i], indices[i + 1], indices[i + 2])
        } else {
            (indices[i + 1], indices[i], indices[i + 2])
        };
        out.extend_from_slice(&[a, b, c]);
    }
    out
}

fn fan_to_triangles(indices: &[u32]) -> Vec<u32> {
    if indices.len() < 3 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity((indices.len() - 2) * 3);
    for i in 1..indices.len() - 1 {
        out.extend_from_slice(&[indices[0], indices[i], indices[i + 1]]);
    }
    out
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Points => "point",
        Mode::Lines => "line",
        Mode::LineLoop => "line-loop",
        Mode::LineStrip => "line-strip",
        Mode::Triangles => "triangle",
        Mode::TriangleStrip => "triangle-strip",
        Mode::TriangleFan => "triangle-fan",
    }
}

fn morph_target_names(mesh: &gltf::Mesh) -> Vec<String> {
    if let Some(extras) = mesh.extras().as_ref() {
        if let Ok(value) = serde_json::from_str::<Value>(extras.get()) {
            if let Some(names) = value.get("targetNames").and_then(|v| v.as_array()) {
                return names
                    .iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect();
            }
        }
    }
    Vec::new()
}

fn material_name(material: &gltf::Material) -> String {
    match material.name() {
        Some(name) if !name.trim().is_empty() => name.trim().to_string(),
        _ => match material.index() {
            Some(index) => format!("Material{index}"),
            None => "DefaultMaterial".to_string(),
        },
    }
}

fn node_name(node: &gltf::Node) -> String {
    match node.name() {
        Some(name) if !name.trim().is_empty() => name.trim().to_string(),
        _ => format!("Node{}", node.index()),
    }
}

fn bone_name(node: &gltf::Node) -> String {
    match node.name() {
        Some(name) if !name.trim().is_empty() => name.trim().to_string(),
        _ => format!("Bone{}", node.index()),
    }
}

fn mesh_label(mesh: &gltf::Mesh) -> String {
    match mesh.name() {
        Some(name) if !name.trim().is_empty() => format!("mesh '{}'", name.trim()),
        _ => format!("mesh {}", mesh.index()),
    }
}

fn anim_name(anim: &gltf::Animation, index: usize) -> String {
    match anim.name() {
        Some(name) if !name.trim().is_empty() => name.trim().to_string(),
        _ => format!("Animation{index}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_asset::ImportContext;
    use acacia_model_import::ModelImportSettings;

    fn document(json: &str) -> Document {
        gltf::Gltf::from_slice(json.as_bytes())
            .expect("parse glTF json")
            .document
    }

    fn resolved(raw: ModelImportSettings) -> ResolvedSettings {
        let ctx = ImportContext::new(
            AssetId::new(),
            "model.gltf".to_string(),
            std::env::temp_dir().to_string_lossy().to_string(),
        );
        ResolvedSettings::resolve(&raw, &ctx).expect("resolve settings")
    }

    fn embedded_image() -> ResolvedImage {
        ResolvedImage {
            reference: String::new(),
            bytes: vec![0x89, 0x50, 0x4E, 0x47],
            suggested_name: Some("texture.png".to_string()),
            resolved: true,
        }
    }

    #[test]
    fn orthographic_camera_preserves_gltf_magnification() {
        let doc = document(
            r#"{
                "asset": {"version": "2.0"},
                "cameras": [{
                    "type": "orthographic",
                    "orthographic": {
                        "xmag": 4.5,
                        "ymag": 2.0,
                        "znear": 0.25,
                        "zfar": 200.0
                    }
                }]
            }"#,
        );
        let camera = camera_to_model(&doc.cameras().next().expect("orthographic camera"));

        assert_eq!(camera.projection, CameraProjection::Orthographic);
        assert_eq!(camera.aspect, 2.25);
        assert_eq!(camera.orthographic_size, 4.0);
        assert_eq!(camera.near, 0.25);
        assert_eq!(camera.far, 200.0);
    }

    // A cubic-spline rotation channel with two keys: identity at t=0 and a
    // 90-degree yaw at t=1. In/out tangents are zero. Layout per key is
    // [in-tangent, value, out-tangent].
    fn cubic_rotation() -> RawQuat {
        RawQuat {
            times: vec![0.0, 1.0],
            values: vec![
                [0.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
                [0.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 0.0],
                [
                    0.0,
                    std::f32::consts::FRAC_1_SQRT_2,
                    0.0,
                    std::f32::consts::FRAC_1_SQRT_2,
                ],
                [0.0, 0.0, 0.0, 0.0],
            ],
            interp: Interp::Cubic,
        }
    }

    #[test]
    fn multi_scene_places_all_nodes_default_scene_first() {
        let doc = document(
            r#"{
                "asset": {"version": "2.0"},
                "scene": 1,
                "scenes": [{"nodes": [0]}, {"nodes": [1]}],
                "nodes": [{"name": "A"}, {"name": "B"}]
            }"#,
        );
        let settings = resolved(ModelImportSettings::default());
        let model = build_document(&doc, &[], &[], &settings);

        assert_eq!(model.nodes.len(), 2);
        // The default scene (index 1 -> node "B") is walked first.
        assert_eq!(model.nodes[0].name, "B");
        assert_eq!(model.nodes[0].stable_key, "node/1");
        assert_eq!(model.nodes[1].name, "A");
        assert_eq!(model.nodes[1].stable_key, "node/0");
        // Every scene root parents under the synthesized root (None).
        assert!(model.nodes.iter().all(|node| node.parent.is_none()));
    }

    #[test]
    fn draco_compression_is_detected_and_diagnosed() {
        let doc = document(
            r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": ["KHR_draco_mesh_compression"],
                "scenes": [{"nodes": []}]
            }"#,
        );
        let settings = resolved(ModelImportSettings::default());
        let model = build_document(&doc, &[], &[], &settings);

        assert!(
            model
                .diagnostics
                .iter()
                .any(|line| line.contains("KHR_draco_mesh_compression")),
            "expected a Draco diagnostic, got: {:?}",
            model.diagnostics
        );
        assert!(model.meshes.is_empty());
    }

    #[test]
    fn texture_transform_divergence_is_diagnosed_per_material() {
        let doc = document(
            r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": ["KHR_texture_transform"],
                "images": [{"uri": "a.png"}, {"uri": "b.png"}],
                "samplers": [{}],
                "textures": [
                    {"source": 0, "sampler": 0},
                    {"source": 1, "sampler": 0}
                ],
                "materials": [{
                    "name": "M",
                    "pbrMetallicRoughness": {
                        "baseColorTexture": {
                            "index": 0,
                            "extensions": {"KHR_texture_transform": {"offset": [0.1, 0.1], "scale": [2.0, 2.0]}}
                        },
                        "metallicRoughnessTexture": {
                            "index": 1,
                            "extensions": {"KHR_texture_transform": {"scale": [4.0, 4.0]}}
                        }
                    }
                }]
            }"#,
        );
        let settings = resolved(ModelImportSettings::default());
        let images = vec![embedded_image(), embedded_image()];
        let model = build_document(&doc, &[], &images, &settings);

        assert_eq!(model.materials.len(), 1);
        // The single per-material transform comes from the base-color slot.
        assert_eq!(model.materials[0].tiling, [2.0, 2.0]);
        assert_eq!(model.materials[0].offset, [0.1, 0.1]);
        assert!(
            model.diagnostics.iter().any(|line| {
                line.contains("metallic_roughness")
                    && line.contains("differs from the base-color slot")
            }),
            "expected a divergent-transform diagnostic, got: {:?}",
            model.diagnostics
        );
    }

    #[test]
    fn texture_transform_falls_back_to_normal_without_a_base_texture() {
        let doc = document(
            r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": ["KHR_texture_transform"],
                "images": [{"uri": "normal.png"}, {"uri": "occlusion.png"}],
                "textures": [{"source": 0}, {"source": 1}],
                "materials": [{
                    "name": "Fallback",
                    "normalTexture": {
                        "index": 0,
                        "extensions": {"KHR_texture_transform": {
                            "offset": [0.2, 0.3], "rotation": 0.5, "scale": [2.0, 3.0]
                        }}
                    },
                    "occlusionTexture": {
                        "index": 1,
                        "extensions": {"KHR_texture_transform": {"scale": [4.0, 5.0]}}
                    }
                }]
            }"#,
        );
        let settings = resolved(ModelImportSettings::default());
        let images = vec![embedded_image(), embedded_image()];
        let model = build_document(&doc, &[], &images, &settings);

        let material = &model.materials[0];
        assert_eq!(material.tiling, [2.0, 3.0]);
        assert_eq!(material.offset, [0.2, 0.3]);
        assert_eq!(material.ext.uv_rotation, Some(0.5));
        assert!(model.diagnostics.iter().any(|line| {
            line.contains("occlusion")
                && line.contains("normal slot selected because no base-color texture is authored")
        }));
    }

    #[test]
    fn explicit_identity_base_texture_blocks_core_transform_fallback() {
        let doc = document(
            r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": ["KHR_texture_transform"],
                "images": [{"uri": "base.png"}, {"uri": "normal.png"}],
                "textures": [{"source": 0}, {"source": 1}],
                "materials": [{
                    "name": "IdentityBase",
                    "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}},
                    "normalTexture": {
                        "index": 1,
                        "extensions": {"KHR_texture_transform": {"scale": [3.0, 3.0]}}
                    }
                }]
            }"#,
        );
        let settings = resolved(ModelImportSettings::default());
        let images = vec![embedded_image(), embedded_image()];
        let model = build_document(&doc, &[], &images, &settings);

        assert_eq!(model.materials[0].tiling, [1.0, 1.0]);
        assert_eq!(model.materials[0].offset, [0.0, 0.0]);
        assert!(model.diagnostics.iter().any(|line| {
            line.contains("normal") && line.contains("differs from the base-color slot")
        }));
    }

    #[test]
    fn first_authored_identity_core_texture_blocks_later_transform_fallback() {
        let doc = document(
            r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": ["KHR_texture_transform"],
                "images": [{"uri": "normal.png"}, {"uri": "mr.png"}],
                "textures": [{"source": 0}, {"source": 1}],
                "materials": [{
                    "name": "IdentityNormal",
                    "normalTexture": {"index": 0},
                    "pbrMetallicRoughness": {
                        "metallicRoughnessTexture": {
                            "index": 1,
                            "extensions": {"KHR_texture_transform": {"scale": [4.0, 4.0]}}
                        }
                    }
                }]
            }"#,
        );
        let settings = resolved(ModelImportSettings::default());
        let images = vec![embedded_image(), embedded_image()];
        let model = build_document(&doc, &[], &images, &settings);

        assert_eq!(model.materials[0].tiling, [1.0, 1.0]);
        assert!(model.diagnostics.iter().any(|line| {
            line.contains("metallic_roughness")
                && line.contains("normal slot selected because no base-color texture is authored")
        }));
    }

    #[test]
    fn distinct_specular_sources_warn_while_one_combined_source_does_not() {
        let distinct = document(
            r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": ["KHR_materials_specular"],
                "images": [{"uri": "factor.png"}, {"uri": "color.png"}],
                "textures": [{"source": 0}, {"source": 1}],
                "materials": [{
                    "name": "Distinct",
                    "extensions": {"KHR_materials_specular": {
                        "specularTexture": {"index": 0},
                        "specularColorTexture": {"index": 1}
                    }}
                }]
            }"#,
        );
        let settings = resolved(ModelImportSettings::default());
        let distinct_model = build_document(
            &distinct,
            &[],
            &[embedded_image(), embedded_image()],
            &settings,
        );
        assert!(distinct_model.diagnostics.iter().any(|line| {
            line.contains("Distinct")
                && line.contains("distinct source textures")
                && line.contains("ignores the factor map's alpha")
        }));

        let combined = document(
            r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": ["KHR_materials_specular"],
                "images": [{"uri": "combined.png"}],
                "textures": [{"source": 0}],
                "materials": [{
                    "name": "Combined",
                    "extensions": {"KHR_materials_specular": {
                        "specularTexture": {"index": 0},
                        "specularColorTexture": {"index": 0}
                    }}
                }]
            }"#,
        );
        let combined_model = build_document(&combined, &[], &[embedded_image()], &settings);
        let ext = &combined_model.materials[0].ext;
        assert_eq!(ext.specular_texture, ext.specular_color_texture);
        assert_eq!(combined_model.textures[0].color_space, ColorSpace::Srgb);
        assert!(!combined_model.diagnostics.iter().any(|line| {
            line.contains("Combined")
                && (line.contains("distinct source textures")
                    || line.contains("both linear and sRGB"))
        }));
    }

    #[test]
    fn raw_extension_texture_transform_reports_shared_transform_limit() {
        let doc = document(
            r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": [
                    "KHR_materials_clearcoat",
                    "KHR_materials_transmission",
                    "KHR_texture_transform"
                ],
                "images": [{"uri": "coat.png"}, {"uri": "transmission.png"}],
                "textures": [{"source": 0}, {"source": 1}],
                "materials": [{
                    "name": "CoatTransform",
                    "extensions": {
                        "KHR_materials_clearcoat": {
                            "clearcoatFactor": 1.0,
                            "clearcoatTexture": {
                                "index": 0,
                                "extensions": {"KHR_texture_transform": {"scale": [2.0, 2.0]}}
                            }
                        },
                        "KHR_materials_transmission": {
                            "transmissionFactor": 1.0,
                            "transmissionTexture": {
                                "index": 1,
                                "extensions": {"KHR_texture_transform": {"offset": [0.2, 0.3]}}
                            }
                        }
                    }
                }]
            }"#,
        );
        let settings = resolved(ModelImportSettings::default());
        let model = build_document(&doc, &[], &[embedded_image(), embedded_image()], &settings);

        assert!(model.diagnostics.iter().any(|line| {
            line.contains("KHR_materials_clearcoat.clearcoatTexture")
                && line.contains("cannot be transformed independently")
        }));
        assert!(model.diagnostics.iter().any(|line| {
            line.contains("KHR_materials_transmission.transmissionTexture")
                && line.contains("cannot be transformed independently")
        }));
    }

    #[test]
    fn raw_json_material_extensions_are_parsed() {
        let doc = document(
            r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": [
                    "KHR_materials_clearcoat",
                    "KHR_materials_sheen",
                    "KHR_materials_anisotropy"
                ],
                "materials": [{
                    "name": "Coated",
                    "extensions": {
                        "KHR_materials_clearcoat": {"clearcoatFactor": 0.7, "clearcoatRoughnessFactor": 0.2},
                        "KHR_materials_sheen": {"sheenColorFactor": [0.1, 0.2, 0.3], "sheenRoughnessFactor": 0.5},
                        "KHR_materials_anisotropy": {"anisotropyStrength": 0.4, "anisotropyRotation": 1.2}
                    }
                }]
            }"#,
        );
        let settings = resolved(ModelImportSettings::default());
        let model = build_document(&doc, &[], &[], &settings);

        let ext = &model.materials[0].ext;
        assert_eq!(ext.clearcoat, Some(0.7));
        assert_eq!(ext.clearcoat_roughness, Some(0.2));
        assert_eq!(ext.sheen_color, Some([0.1, 0.2, 0.3]));
        assert_eq!(ext.sheen_roughness, Some(0.5));
        assert_eq!(ext.anisotropy_strength, Some(0.4));
        assert_eq!(ext.anisotropy_rotation, Some(1.2));
    }

    #[test]
    fn clearcoat_and_sheen_texture_samplers_are_preserved_per_slot() {
        let doc = document(
            r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": ["KHR_materials_clearcoat", "KHR_materials_sheen"],
                "images": [
                    {"uri": "cc.png"}, {"uri": "ccr.png"}, {"uri": "ccn.png"},
                    {"uri": "sheen.png"}, {"uri": "sheen-r.png"}
                ],
                "samplers": [
                    {"wrapS": 33071, "wrapT": 10497, "magFilter": 9728, "minFilter": 9984},
                    {"wrapS": 33648, "wrapT": 33071, "magFilter": 9729, "minFilter": 9987},
                    {"wrapS": 10497, "wrapT": 33648, "magFilter": 9728, "minFilter": 9986},
                    {"wrapS": 33071, "wrapT": 33071, "magFilter": 9729, "minFilter": 9985},
                    {"wrapS": 33648, "wrapT": 10497, "magFilter": 9728, "minFilter": 9987}
                ],
                "textures": [
                    {"source": 0, "sampler": 0}, {"source": 1, "sampler": 1},
                    {"source": 2, "sampler": 2}, {"source": 3, "sampler": 3},
                    {"source": 4, "sampler": 4}
                ],
                "materials": [{
                    "name": "Layered",
                    "extensions": {
                        "KHR_materials_clearcoat": {
                            "clearcoatFactor": 1.0,
                            "clearcoatTexture": {"index": 0},
                            "clearcoatRoughnessTexture": {"index": 1},
                            "clearcoatNormalTexture": {"index": 2}
                        },
                        "KHR_materials_sheen": {
                            "sheenColorFactor": [1.0, 1.0, 1.0],
                            "sheenColorTexture": {"index": 3},
                            "sheenRoughnessTexture": {"index": 4}
                        }
                    }
                }]
            }"#,
        );
        let settings = resolved(ModelImportSettings::default());
        let images = (0..5).map(|_| embedded_image()).collect::<Vec<_>>();
        let model = build_document(&doc, &[], &images, &settings);

        let samplers = &model.materials[0].ext.samplers;
        let clearcoat = samplers.clearcoat.expect("clearcoat sampler");
        assert_eq!(clearcoat.wrap_u, SamplerWrap::Clamp);
        assert_eq!(clearcoat.wrap_v, SamplerWrap::Repeat);
        assert_eq!(clearcoat.mag, SamplerFilter::Nearest);
        assert_eq!(clearcoat.min, SamplerFilter::Nearest);
        assert_eq!(clearcoat.mip, SamplerFilter::Nearest);

        let clearcoat_roughness = samplers
            .clearcoat_roughness
            .expect("clearcoat roughness sampler");
        assert_eq!(clearcoat_roughness.wrap_u, SamplerWrap::Mirror);
        assert_eq!(clearcoat_roughness.wrap_v, SamplerWrap::Clamp);
        assert_eq!(clearcoat_roughness.mag, SamplerFilter::Linear);
        assert_eq!(clearcoat_roughness.mip, SamplerFilter::Linear);

        let clearcoat_normal = samplers.clearcoat_normal.expect("clearcoat normal sampler");
        assert_eq!(clearcoat_normal.wrap_v, SamplerWrap::Mirror);
        assert_eq!(clearcoat_normal.mag, SamplerFilter::Nearest);
        assert_eq!(clearcoat_normal.min, SamplerFilter::Nearest);
        assert_eq!(clearcoat_normal.mip, SamplerFilter::Linear);

        let sheen_color = samplers.sheen_color.expect("sheen color sampler");
        assert_eq!(sheen_color.wrap_u, SamplerWrap::Clamp);
        assert_eq!(sheen_color.wrap_v, SamplerWrap::Clamp);
        assert_eq!(sheen_color.mip, SamplerFilter::Nearest);

        let sheen_roughness = samplers.sheen_roughness.expect("sheen roughness sampler");
        assert_eq!(sheen_roughness.wrap_u, SamplerWrap::Mirror);
        assert_eq!(sheen_roughness.wrap_v, SamplerWrap::Repeat);
        assert_eq!(sheen_roughness.mag, SamplerFilter::Nearest);
        assert_eq!(sheen_roughness.mip, SamplerFilter::Linear);
    }

    #[test]
    fn shared_extension_sampler_divergence_is_diagnosed_and_anisotropy_texture_survives_zero_strength(
    ) {
        let doc = document(
            r#"{
                "asset": {"version": "2.0"},
                "extensionsUsed": ["KHR_materials_transmission", "KHR_materials_anisotropy"],
                "images": [{"uri": "transmission.png"}, {"uri": "anisotropy.png"}],
                "samplers": [
                    {"wrapS": 33071, "wrapT": 33071},
                    {"wrapS": 33648, "wrapT": 33648}
                ],
                "textures": [
                    {"source": 0, "sampler": 0},
                    {"source": 1, "sampler": 1}
                ],
                "materials": [{
                    "name": "SharedSampler",
                    "extensions": {
                        "KHR_materials_transmission": {
                            "transmissionFactor": 0.5,
                            "transmissionTexture": {"index": 0}
                        },
                        "KHR_materials_anisotropy": {
                            "anisotropyStrength": 0.0,
                            "anisotropyTexture": {"index": 1}
                        }
                    }
                }]
            }"#,
        );
        let settings = resolved(ModelImportSettings::default());
        let images = vec![embedded_image(), embedded_image()];
        let model = build_document(&doc, &[], &images, &settings);

        let ext = &model.materials[0].ext;
        assert_eq!(ext.anisotropy_strength, Some(0.0));
        assert!(ext.anisotropy_texture.is_some());
        assert_eq!(
            ext.samplers
                .transmission
                .expect("transmission sampler")
                .wrap_u,
            SamplerWrap::Clamp
        );
        assert_eq!(
            ext.samplers.anisotropy.expect("anisotropy sampler").wrap_u,
            SamplerWrap::Mirror
        );
        assert!(
            model.diagnostics.iter().any(|line| {
                line.contains("SharedSampler")
                    && line.contains("shared specular/transmission/thickness/anisotropy")
            }),
            "expected a shared-sampler diagnostic, got: {:?}",
            model.diagnostics
        );
    }

    #[test]
    fn cubic_spline_resamples_to_dense_linear_keys() {
        let accum = BoneAccum {
            rotation: Some(cubic_rotation()),
            ..Default::default()
        };
        let track = finalize_bone_track(0, accum, 30.0, CubicSplineMode::Resample);

        assert_eq!(track.interpolation, ModelInterpolation::Linear);
        assert!(
            track.rotations.len() >= 10,
            "expected a dense resample, got {} keys",
            track.rotations.len()
        );
        let first = track.rotations.first().unwrap().value;
        let last = track.rotations.last().unwrap().value;
        assert!((first.w - 1.0).abs() < 1e-3, "first key should be identity");
        assert!(
            (last.y - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3,
            "last key should reach the 90-degree yaw"
        );
    }

    #[test]
    fn cubic_spline_keyframes_mode_keeps_value_keys() {
        let accum = BoneAccum {
            rotation: Some(cubic_rotation()),
            ..Default::default()
        };
        let track = finalize_bone_track(0, accum, 30.0, CubicSplineMode::Keyframes);

        // Native keyframe count is preserved; tangents are dropped and the
        // interpolation collapses to linear.
        assert_eq!(track.rotations.len(), 2);
        assert_eq!(track.interpolation, ModelInterpolation::Linear);
        assert!((track.rotations[0].value.w - 1.0).abs() < 1e-3);
        assert!((track.rotations[1].value.y - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);
    }

    #[test]
    fn linear_rotation_passes_through_natively() {
        let accum = BoneAccum {
            rotation: Some(RawQuat {
                times: vec![0.0, 1.0],
                values: vec![
                    [0.0, 0.0, 0.0, 1.0],
                    [
                        0.0,
                        std::f32::consts::FRAC_1_SQRT_2,
                        0.0,
                        std::f32::consts::FRAC_1_SQRT_2,
                    ],
                ],
                interp: Interp::Linear,
            }),
            ..Default::default()
        };
        let track = finalize_bone_track(0, accum, 30.0, CubicSplineMode::Resample);

        assert_eq!(track.interpolation, ModelInterpolation::Linear);
        assert_eq!(track.rotations.len(), 2);
    }
}
