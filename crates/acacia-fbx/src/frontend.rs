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
    CameraProjection, ColorSpace, MaterialCore, MaterialExt, MaterialPipeline, MaterialTextures,
    ModelAnimation, ModelBoneTrack, ModelBoneTransform, ModelCamera, ModelDocument, ModelInfluence,
    ModelInterpolation, ModelKeyframe, ModelLight, ModelMaterial, ModelMesh, ModelMorph,
    ModelMorphTrack, ModelNode, ModelSkeleton, ModelSkin, ModelTexture, ModelTransform,
    NodeAttachment, TextureBinding, TextureColorSpacePolicy, TextureSource,
};
use glam::{Mat4, Quat, Vec3, Vec4};
use ufbx::{
    BakeOpts, BlendChannel, BlendShape, Camera, Light, Material, MaterialMap, Mesh, Node, Scene,
    Texture,
};

use crate::settings::ResolvedSettings;

/// Raw bytes for textures ufbx referenced but did not embed, keyed by the ufbx
/// texture `element_id`. OBJ/MTL maps (`map_Kd`, ...) name external image files
/// that ufbx does not read during an in-memory load, so the frontend never sees
/// their content; the OBJ importer resolves and reads them and hands them here so
/// the shared texture path can embed them exactly like a glTF external image.
/// The FBX importer passes an empty map.
pub(crate) type ExternalTextures = HashMap<u32, ExternalTexture>;

/// One externally-resolved texture: the encoded image bytes plus the original
/// file name used to choose the emitted sub-asset's extension.
pub(crate) struct ExternalTexture {
    pub(crate) bytes: Vec<u8>,
    pub(crate) suggested_name: Option<String>,
}

/// Translate a normalized ufbx scene into a [`ModelDocument`].
///
/// `diagnostics_name` labels the emitted diagnostics sub-asset (`fbx-import` or
/// `obj-import`). `external_textures` supplies bytes for texture references ufbx
/// could not read itself (see [`ExternalTextures`]).
pub(crate) fn build_document(
    scene: &Scene,
    settings: &ResolvedSettings,
    diagnostics_name: &str,
    external_textures: &ExternalTextures,
) -> ModelDocument {
    let mut builder = Builder::new(scene, settings, diagnostics_name, external_textures);
    builder.build_materials();
    builder.build_skeleton();
    builder.build_nodes();
    builder.build_animations();
    builder.build_diagnostics();
    builder.doc
}

/// The list of external texture files a scene references, normalized, sorted,
/// and de-duplicated. Backs `crate::fbx_importer::referenced_external_files`.
pub(crate) fn referenced_texture_files(scene: &Scene) -> Vec<String> {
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
pub(crate) fn referenced_external_texture_files(scene: &Scene) -> Vec<String> {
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
pub(crate) fn resolve_relative(base: Option<&Path>, reference: &str) -> Option<PathBuf> {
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
        let tiling = over.as_ref().and_then(|o| o.tiling).unwrap_or([1.0, 1.0]);
        let offset = over.as_ref().and_then(|o| o.offset).unwrap_or([0.0, 0.0]);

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
        textures.albedo = self.resolve_slot(
            over.as_ref().and_then(|o| o.albedo_texture),
            &pbr.base_color,
            ColorSpace::Srgb,
        );
        match settings.pipeline {
            MaterialPipeline::Pbr => {
                textures.normal = self.resolve_slot(
                    over.as_ref().and_then(|o| o.normal_texture),
                    &pbr.normal_map,
                    ColorSpace::Linear,
                );
                textures.metallic_roughness = self.resolve_slot(
                    over.as_ref().and_then(|o| o.metallic_roughness_texture),
                    &pbr.metalness,
                    ColorSpace::Linear,
                );
                textures.occlusion = self.resolve_slot(
                    over.as_ref().and_then(|o| o.occlusion_texture),
                    &pbr.ambient_occlusion,
                    ColorSpace::Linear,
                );
                textures.emissive = self.resolve_slot(
                    over.as_ref().and_then(|o| o.emissive_texture),
                    &pbr.emission_color,
                    ColorSpace::Srgb,
                );
                textures.alpha = self.resolve_slot(
                    over.as_ref().and_then(|o| o.alpha_texture),
                    &pbr.opacity,
                    ColorSpace::Linear,
                );
            }
            MaterialPipeline::Unlit => {}
            MaterialPipeline::Stylized => {
                textures.normal = self.resolve_slot(
                    over.as_ref().and_then(|o| o.normal_texture),
                    &pbr.normal_map,
                    ColorSpace::Linear,
                );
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
        ext.double_sided = match settings.pipeline {
            MaterialPipeline::Stylized => over.as_ref().and_then(|o| o.double_sided).or(Some(true)),
            _ => over.as_ref().and_then(|o| o.double_sided).or_else(|| {
                if material.features.double_sided.enabled {
                    Some(true)
                } else {
                    None
                }
            }),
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
            if features.transmission.enabled && pbr.transmission_factor.has_value {
                ext.transmission = Some(pbr.transmission_factor.value_vec4.x as f32);
                ext.transmission_texture =
                    self.resolve_index(&pbr.transmission_factor, ColorSpace::Linear);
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
                ext.clearcoat_texture = self.resolve_index(&pbr.coat_factor, ColorSpace::Linear);
                if pbr.coat_roughness.has_value {
                    ext.clearcoat_roughness = Some(pbr.coat_roughness.value_vec4.x as f32);
                }
                ext.clearcoat_roughness_texture =
                    self.resolve_index(&pbr.coat_roughness, ColorSpace::Linear);
                ext.clearcoat_normal_texture =
                    self.resolve_index(&pbr.coat_normal, ColorSpace::Linear);
            }
            if features.sheen.enabled && pbr.sheen_color.has_value {
                let c = pbr.sheen_color.value_vec4;
                ext.sheen_color = Some([c.x as f32, c.y as f32, c.z as f32]);
                ext.sheen_color_texture = self.resolve_index(&pbr.sheen_color, ColorSpace::Srgb);
                if pbr.sheen_roughness.has_value {
                    ext.sheen_roughness = Some(pbr.sheen_roughness.value_vec4.x as f32);
                }
                ext.sheen_roughness_texture =
                    self.resolve_index(&pbr.sheen_roughness, ColorSpace::Linear);
            }
            if pbr.specular_anisotropy.has_value && pbr.specular_anisotropy.value_vec4.x != 0.0 {
                ext.anisotropy_strength = Some(pbr.specular_anisotropy.value_vec4.x as f32);
                if pbr.specular_rotation.has_value {
                    ext.anisotropy_rotation = Some(pbr.specular_rotation.value_vec4.x as f32);
                }
                ext.anisotropy_texture =
                    self.resolve_index(&pbr.specular_anisotropy, ColorSpace::Linear);
            }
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

    fn resolve_slot(
        &mut self,
        override_id: Option<AssetId>,
        map: &MaterialMap,
        color_space: ColorSpace,
    ) -> Option<TextureBinding> {
        if let Some(id) = override_id {
            return Some(self.bind_resolved(id));
        }
        self.bind_map_texture(map, color_space)
    }

    fn resolve_index(&mut self, map: &MaterialMap, color_space: ColorSpace) -> Option<usize> {
        match self.bind_map_texture(map, color_space) {
            Some(TextureBinding::Texture(index)) => Some(index),
            _ => None,
        }
    }

    fn bind_map_texture(
        &mut self,
        map: &MaterialMap,
        color_space: ColorSpace,
    ) -> Option<TextureBinding> {
        let settings = self.settings;
        let tex_ref = map.texture.as_ref()?;
        let texture: &Texture = tex_ref.as_ref();
        let reference = texture_reference(texture);
        if let Some(id) = settings.texture_asset_id(&reference) {
            return Some(TextureBinding::Texture(self.intern_resolved(id)));
        }
        let effective = effective_color_space(settings, color_space);
        let element_id = texture.element.element_id;
        // ufbx embeds texture bytes for FBX; for OBJ the importer resolves and
        // reads the external image itself and supplies the bytes here.
        if !texture.content.is_empty() {
            return Some(TextureBinding::Texture(self.intern_embedded(
                element_id,
                texture.content.to_vec(),
                file_name(&reference),
                effective,
            )));
        }
        if let Some(external) = self.external_textures.get(&element_id) {
            let bytes = external.bytes.clone();
            let suggested_name = external.suggested_name.clone();
            return Some(TextureBinding::Texture(self.intern_embedded(
                element_id,
                bytes,
                suggested_name,
                effective,
            )));
        }
        if !reference.is_empty() {
            return Some(TextureBinding::Source(reference));
        }
        None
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
        if is_bone.is_empty() {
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
        }
        self.doc.skeleton = Some(skeleton);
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
                    morph_tracks.push(ModelMorphTrack {
                        target_name: name.clone(),
                        weights: prop
                            .keys
                            .iter()
                            .map(|k| ModelKeyframe {
                                time: k.time as f32,
                                value: k.value.x as f32,
                            })
                            .collect(),
                        interpolation: ModelInterpolation::Linear,
                    });
                }
                morph_tracks.sort_by(|a, b| a.target_name.cmp(&b.target_name));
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
        let mut diagnostics: Vec<String> = Vec::new();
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
        near,
        far,
    }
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
