use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};

use acacia_animation::{
    graph::descriptor::encode_clip_graph_descriptor, AnimationClip3D, AnimationCurve, BoneTrack,
    BoneTransform, InterpolationMode, Keyframe, LoopMode, MorphTarget, MorphTargetData, MorphTrack,
    Skeleton, Skin, SkinInfluence,
};
use acacia_api_desc::{DescriptorKey, FieldId};
use acacia_asset::{
    hash_bytes, AssetRegistryError, ImportContext, ImportOutput, ImportResult, Importer,
};
use acacia_core::AssetId;
use acacia_mesh::{encode_mesh, generate_tangents, BoundingBox, Mesh, VertexFormat};
use acacia_node::{NodeData, NodeFile, NodeHeader, NodeSettings, Transform3DData};
use fbxcel::tree::v7400::NodeHandle;
use fbxcel_dom::any::AnyDocument;
use fbxcel_dom::v7400::data::mesh::layer::{
    LayerElementColorHandle, LayerElementMaterialHandle, LayerElementNormalHandle,
    LayerElementUvHandle, MappingMode, ReferenceMode, TypedLayerElementHandle,
};
use fbxcel_dom::v7400::data::mesh::{TriangleVertexIndex, TriangleVertices};
use fbxcel_dom::v7400::object::deformer::{BlendShapeChannelHandle, TypedSubDeformerHandle};
use fbxcel_dom::v7400::object::geometry::TypedGeometryHandle;
use fbxcel_dom::v7400::object::material::MaterialHandle;
use fbxcel_dom::v7400::object::model::{LimbNodeHandle, TypedModelHandle};
use fbxcel_dom::v7400::object::nodeattribute::TypedNodeAttributeHandle;
use fbxcel_dom::v7400::object::property::loaders::{F64Arr3Loader, PrimitiveLoader};
use fbxcel_dom::v7400::object::property::ObjectProperties;
use fbxcel_dom::v7400::object::texture::TextureHandle;
use fbxcel_dom::v7400::object::{ObjectHandle, ObjectId, TypedObjectHandle};
use fbxcel_dom::v7400::Document;
use glam::{EulerRot, Mat4, Quat, Vec3, Vec4};
use serde::Deserialize;
use uuid::Uuid;

pub struct FbxImporter;

impl Importer for FbxImporter {
    fn extensions(&self) -> &[&str] {
        &["fbx"]
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(&ctx.source_path);
        let file = File::open(source)?;
        let reader = BufReader::new(file);

        let doc = match AnyDocument::from_seekable_reader(reader)
            .map_err(|e| AssetRegistryError::Import(format!("FBX parse error: {e}")))?
        {
            AnyDocument::V7400(_ver, doc) => doc,
            _ => return Err(AssetRegistryError::Import("unsupported FBX version".into())),
        };

        let settings = FbxImportSettings::load(source, ctx)?;
        let conversion = CoordinateConversion::from_document(&doc).with_scale(settings.scale);
        let meshes = extract_meshes(&doc, conversion, &settings)?;
        let should_import_skeleton = settings.import_skinning || settings.import_animations;
        let skeleton_id = if should_import_skeleton && has_limb_nodes(&doc) {
            Some(if meshes.is_empty() {
                ctx.asset_id
            } else {
                ctx.subasset_id("skeleton.acskeleton")
            })
        } else {
            None
        };
        let skeleton = skeleton_id
            .map(|id| extract_skeleton(&doc, conversion).map(|skeleton| (id, skeleton)))
            .transpose()?;
        let clips = if settings.import_animations {
            if let Some((id, skeleton)) = &skeleton {
                extract_animation_clips(&doc, *id, skeleton, &settings)?
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };
        let (materials, embedded_textures) = if settings.import_materials {
            extract_materials(ctx, &doc, &settings)
        } else {
            (Vec::new(), Vec::new())
        };

        // The pipeline routes outputs through `ctx.cache_path`, which
        // includes the active profile name. Use any subasset (or the primary)
        // cache path's parent to create the on-disk directory.
        let primary_cache_path = ctx.cache_path(ctx.asset_id);
        if let Some(parent) = std::path::Path::new(&primary_cache_path).parent() {
            fs::create_dir_all(parent)?;
        }

        let mut outputs = Vec::new();
        let mut primary_written = false;

        let bone_indices_by_id = skeleton
            .as_ref()
            .map(|(_, skeleton)| bone_indices_by_id(&doc, skeleton))
            .unwrap_or_default();
        let mut mesh_outputs = Vec::new();
        let mut mesh_assets_by_geometry: HashMap<ObjectId, Vec<MeshAssetBinding>> = HashMap::new();
        let mut skin_assets_by_mesh: HashMap<AssetId, AssetId> = HashMap::new();
        let mut morph_assets_by_mesh: HashMap<AssetId, AssetId> = HashMap::new();
        let mut animation_binding = None;
        for (index, mesh_data) in meshes.into_iter().enumerate() {
            let (asset_id, subasset) = if index == 0 {
                primary_written = true;
                (ctx.asset_id, None)
            } else {
                let fragment = format!("mesh/{index}.mesh");
                (ctx.subasset_id(&fragment), Some(fragment))
            };
            let dependencies = if index == 0 {
                std::mem::take(&mut ctx.dependencies)
            } else {
                Vec::new()
            };
            outputs.push(write_output(
                ctx,
                asset_id,
                subasset,
                "Mesh",
                &encode_mesh(&mesh_data.mesh),
                dependencies,
            )?);
            mesh_assets_by_geometry
                .entry(mesh_data.geometry_id)
                .or_default()
                .push(MeshAssetBinding {
                    asset_id,
                    material_object_id: mesh_data.material_object_id,
                });
            mesh_outputs.push((index, asset_id, mesh_data));
        }

        if let Some((skeleton_id, skeleton)) = skeleton {
            let bone_count = skeleton.bone_count;
            let bytes = bincode::serialize(&skeleton)
                .map_err(|err| AssetRegistryError::Import(err.to_string()))?;
            let (asset_id, subasset) = if primary_written {
                (skeleton_id, Some("skeleton.acskeleton".to_string()))
            } else {
                primary_written = true;
                (ctx.asset_id, None)
            };
            outputs.push(write_output(
                ctx,
                asset_id,
                subasset,
                "Skeleton",
                &bytes,
                Vec::new(),
            )?);

            let mut first_clip_id = None;
            for (index, clip) in clips.iter().enumerate() {
                let fragment = format!("animation/{index}.animclip");
                let bytes = bincode::serialize(&clip)
                    .map_err(|err| AssetRegistryError::Import(err.to_string()))?;
                let clip_id = ctx.subasset_id(&fragment);
                if first_clip_id.is_none() {
                    first_clip_id = Some(clip_id);
                }
                outputs.push(write_output(
                    ctx,
                    clip_id,
                    Some(fragment),
                    "AnimationClip3D",
                    &bytes,
                    vec![skeleton_id],
                )?);
            }

            let graph_id = if let Some(clip_id) = first_clip_id {
                let fragment = "animation/0.acanimgraph".to_string();
                let graph_id = ctx.subasset_id(&fragment);
                let bytes = encode_clip_graph_descriptor(skeleton_id, clip_id);
                outputs.push(write_output(
                    ctx,
                    graph_id,
                    Some(fragment),
                    "AnimationGraph",
                    &bytes,
                    vec![skeleton_id, clip_id],
                )?);
                Some(graph_id)
            } else {
                None
            };

            animation_binding = Some(AnimationNodeBinding {
                skeleton_id,
                graph_id,
                bone_count,
            });

            if settings.import_skinning {
                for (index, mesh_id, mesh_data) in &mesh_outputs {
                    let Some(influences) = extract_skin_influences(
                        &doc,
                        mesh_data.geometry_id,
                        &mesh_data.vertex_control_points,
                        &bone_indices_by_id,
                    )?
                    else {
                        continue;
                    };
                    let fragment = format!("skin/{index}.acskin");
                    let skin_id = ctx.subasset_id(&fragment);
                    let skin = Skin {
                        skeleton_id,
                        influences,
                    };
                    let bytes = bincode::serialize(&skin)
                        .map_err(|err| AssetRegistryError::Import(err.to_string()))?;
                    skin_assets_by_mesh.insert(*mesh_id, skin_id);
                    outputs.push(write_output(
                        ctx,
                        skin_id,
                        Some(fragment),
                        "Skin",
                        &bytes,
                        vec![skeleton_id, *mesh_id],
                    )?);
                }
            }
        }

        if settings.import_morphs {
            for (index, mesh_id, mesh_data) in &mesh_outputs {
                let Some(morphs) = extract_morph_targets_for_mesh(
                    &doc,
                    mesh_data.geometry_id,
                    &mesh_data.vertex_control_points,
                    &mesh_data.mesh.normals,
                    conversion,
                )?
                else {
                    continue;
                };
                let fragment = format!("morph/{index}.acmorph");
                let morph_id = ctx.subasset_id(&fragment);
                let bytes = bincode::serialize(&morphs)
                    .map_err(|err| AssetRegistryError::Import(err.to_string()))?;
                morph_assets_by_mesh.insert(*mesh_id, morph_id);
                outputs.push(write_output(
                    ctx,
                    morph_id,
                    Some(fragment),
                    "MorphTargetData",
                    &bytes,
                    vec![*mesh_id],
                )?);
            }
        }

        let mut material_assets_by_object = HashMap::new();
        for (index, material) in materials.into_iter().enumerate() {
            let fragment = format!("material/{index}.{}", material.extension);
            let (asset_id, subasset) = if primary_written {
                (ctx.subasset_id(&fragment), Some(fragment))
            } else {
                primary_written = true;
                (ctx.asset_id, None)
            };
            material_assets_by_object.insert(material.object_id, asset_id);
            outputs.push(write_output(
                ctx,
                asset_id,
                subasset,
                material.type_name,
                material.toml.as_bytes(),
                material.dependencies,
            )?);
        }

        for texture in embedded_textures {
            outputs.push(write_output(
                ctx,
                texture.asset_id,
                Some(texture.fragment),
                "Texture",
                &texture.bytes,
                Vec::new(),
            )?);
        }

        let diagnostics = collect_fbx_diagnostics(&doc, &settings)?;
        if !diagnostics.is_empty() {
            let fragment = "diagnostics/fbx-import.txt".to_string();
            let diagnostics_id = ctx.subasset_id(&fragment);
            let text = diagnostics.join("\n");
            outputs.push(write_output(
                ctx,
                diagnostics_id,
                Some(fragment),
                "TextAsset",
                text.as_bytes(),
                Vec::new(),
            )?);
        }

        if settings.generate_node {
            if let Some(node_bytes) = generate_node_asset(
                ctx,
                source,
                conversion,
                &doc,
                &mesh_assets_by_geometry,
                &material_assets_by_object,
                &skin_assets_by_mesh,
                &morph_assets_by_mesh,
                animation_binding,
            )? {
                let node_id = if primary_written {
                    ctx.subasset_id("node.acacia")
                } else {
                    ctx.asset_id
                };
                let subasset = if node_id == ctx.asset_id {
                    None
                } else {
                    Some("node.acacia".to_string())
                };
                let dependencies = node_dependencies(&node_bytes)?;
                outputs.push(write_output(
                    ctx,
                    node_id,
                    subasset,
                    "Node",
                    &node_bytes,
                    dependencies,
                )?);
            }
        }

        if outputs.is_empty() {
            return Err(AssetRegistryError::Import(
                "no importable mesh, skeleton, material, or animation data in FBX file".into(),
            ));
        }

        let primary = outputs[0].clone();
        Ok(ImportResult {
            output_path: primary.output_path,
            output_hash: primary.output_hash,
            dependencies: primary.dependencies,
            outputs,
        })
    }
}

pub fn referenced_external_files(path: &Path) -> Result<Vec<String>, AssetRegistryError> {
    let file = File::open(path)?;
    let reader = BufReader::new(file);
    let doc = match AnyDocument::from_seekable_reader(reader)
        .map_err(|e| AssetRegistryError::Import(format!("FBX parse error: {e}")))?
    {
        AnyDocument::V7400(_ver, doc) => doc,
        _ => return Err(AssetRegistryError::Import("unsupported FBX version".into())),
    };

    let mut files = extract_referenced_texture_files(&doc);
    files.sort();
    files.dedup();
    Ok(files)
}

pub fn fbx_import_settings_path(path: &Path) -> PathBuf {
    path.with_extension("fbximport")
}

#[derive(Debug, Deserialize)]
struct FbxImportSettingsFile {
    #[serde(default = "default_true")]
    generate_node: bool,
    #[serde(default = "default_true")]
    import_materials: bool,
    #[serde(default = "default_true")]
    import_animations: bool,
    #[serde(default = "default_true")]
    import_skinning: bool,
    #[serde(default = "default_true")]
    import_morphs: bool,
    #[serde(default = "default_sample_rate")]
    animation_sample_rate: f32,
    #[serde(default)]
    animation_loop: bool,
    #[serde(default = "default_scale")]
    scale: f32,
    #[serde(default)]
    flip_uv_v: bool,
    #[serde(default = "default_material_pipeline")]
    material_pipeline: String,
    #[serde(default)]
    textures: HashMap<String, String>,
    #[serde(default)]
    materials: HashMap<String, MaterialSettingsFile>,
}

#[derive(Debug, Default, Deserialize)]
struct MaterialSettingsFile {
    base_color: Option<[f32; 4]>,
    alpha_mode: Option<String>,
    metallic: Option<f32>,
    roughness: Option<f32>,
    emissive_color: Option<[f32; 3]>,
    emissive_strength: Option<f32>,
    tiling: Option<[f32; 2]>,
    offset: Option<[f32; 2]>,
    albedo_texture: Option<String>,
    normal_texture: Option<String>,
    shade_texture: Option<String>,
    shade_mask_texture: Option<String>,
    matcap_texture: Option<String>,
    matcap_mask_texture: Option<String>,
    metallic_roughness_texture: Option<String>,
    occlusion_texture: Option<String>,
    emissive_texture: Option<String>,
    alpha_texture: Option<String>,
    shade_color: Option<[f32; 4]>,
    rim_color: Option<[f32; 4]>,
    outline_color: Option<[f32; 4]>,
    shadow_strength: Option<f32>,
    shadow_threshold: Option<f32>,
    shadow_softness: Option<f32>,
    matcap_strength: Option<f32>,
    rim_strength: Option<f32>,
    rim_width: Option<f32>,
    outline_width: Option<f32>,
    double_sided: Option<bool>,
}

impl Default for FbxImportSettingsFile {
    fn default() -> Self {
        Self {
            generate_node: true,
            import_materials: true,
            import_animations: true,
            import_skinning: true,
            import_morphs: true,
            animation_sample_rate: 30.0,
            animation_loop: false,
            scale: 1.0,
            flip_uv_v: false,
            material_pipeline: default_material_pipeline(),
            textures: HashMap::new(),
            materials: HashMap::new(),
        }
    }
}

#[derive(Debug)]
struct FbxImportSettings {
    generate_node: bool,
    import_materials: bool,
    import_animations: bool,
    import_skinning: bool,
    import_morphs: bool,
    animation_sample_rate: f32,
    animation_loop: bool,
    scale: f32,
    flip_uv_v: bool,
    material_pipeline: FbxMaterialPipeline,
    textures: HashMap<String, AssetId>,
    materials: HashMap<String, MaterialSettings>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FbxMaterialPipeline {
    Pbr,
    Unlit,
    Stylized,
}

#[derive(Debug, Default, Clone)]
struct MaterialSettings {
    base_color: Option<[f32; 4]>,
    alpha_mode: Option<String>,
    metallic: Option<f32>,
    roughness: Option<f32>,
    emissive_color: Option<[f32; 3]>,
    emissive_strength: Option<f32>,
    tiling: Option<[f32; 2]>,
    offset: Option<[f32; 2]>,
    albedo_texture: Option<AssetId>,
    normal_texture: Option<AssetId>,
    shade_texture: Option<AssetId>,
    shade_mask_texture: Option<AssetId>,
    matcap_texture: Option<AssetId>,
    matcap_mask_texture: Option<AssetId>,
    metallic_roughness_texture: Option<AssetId>,
    occlusion_texture: Option<AssetId>,
    emissive_texture: Option<AssetId>,
    alpha_texture: Option<AssetId>,
    shade_color: Option<[f32; 4]>,
    rim_color: Option<[f32; 4]>,
    outline_color: Option<[f32; 4]>,
    shadow_strength: Option<f32>,
    shadow_threshold: Option<f32>,
    shadow_softness: Option<f32>,
    matcap_strength: Option<f32>,
    rim_strength: Option<f32>,
    rim_width: Option<f32>,
    outline_width: Option<f32>,
    double_sided: Option<bool>,
}

impl FbxImportSettings {
    fn load(source_path: &Path, ctx: &ImportContext) -> Result<Self, AssetRegistryError> {
        let path = fbx_import_settings_path(source_path);
        let raw = if path.exists() {
            let text = fs::read_to_string(&path)?;
            toml::from_str::<FbxImportSettingsFile>(&text).map_err(|err| {
                AssetRegistryError::Import(format!(
                    "invalid FBX import settings {}: {err}",
                    path.display()
                ))
            })?
        } else {
            FbxImportSettingsFile::default()
        };

        let scale = if raw.scale.is_finite() && raw.scale > 0.0 {
            raw.scale
        } else {
            return Err(AssetRegistryError::Import(format!(
                "FBX import scale must be positive and finite: {}",
                raw.scale
            )));
        };
        let animation_sample_rate =
            if raw.animation_sample_rate.is_finite() && raw.animation_sample_rate > 0.0 {
                raw.animation_sample_rate
            } else {
                return Err(AssetRegistryError::Import(format!(
                    "FBX animation_sample_rate must be positive and finite: {}",
                    raw.animation_sample_rate
                )));
            };
        let material_pipeline = parse_material_pipeline(&raw.material_pipeline)?;

        let mut textures = HashMap::new();
        for (key, value) in raw.textures {
            let asset_id = resolve_import_asset_reference(
                ctx,
                &format!("FBX texture reference '{key}'"),
                "texture",
                &value,
            )?;
            let normalized = normalize_texture_reference(&key);
            textures.insert(normalized.clone(), asset_id);
            if let Some(file_name) = Path::new(&normalized)
                .file_name()
                .and_then(|name| name.to_str())
            {
                textures.entry(file_name.to_string()).or_insert(asset_id);
            }
        }

        let mut materials = HashMap::new();
        for (key, value) in raw.materials {
            let normalized = normalize_material_key(&key);
            validate_material_override(&key, &value)?;
            let settings = MaterialSettings {
                base_color: value.base_color,
                alpha_mode: value.alpha_mode,
                metallic: value.metallic,
                roughness: value.roughness,
                emissive_color: value.emissive_color,
                emissive_strength: value.emissive_strength,
                tiling: value.tiling,
                offset: value.offset,
                albedo_texture: parse_optional_asset_reference(
                    ctx,
                    &key,
                    "albedo_texture",
                    value.albedo_texture,
                )?,
                normal_texture: parse_optional_asset_reference(
                    ctx,
                    &key,
                    "normal_texture",
                    value.normal_texture,
                )?,
                shade_texture: parse_optional_asset_reference(
                    ctx,
                    &key,
                    "shade_texture",
                    value.shade_texture,
                )?,
                shade_mask_texture: parse_optional_asset_reference(
                    ctx,
                    &key,
                    "shade_mask_texture",
                    value.shade_mask_texture,
                )?,
                matcap_texture: parse_optional_asset_reference(
                    ctx,
                    &key,
                    "matcap_texture",
                    value.matcap_texture,
                )?,
                matcap_mask_texture: parse_optional_asset_reference(
                    ctx,
                    &key,
                    "matcap_mask_texture",
                    value.matcap_mask_texture,
                )?,
                metallic_roughness_texture: parse_optional_asset_reference(
                    ctx,
                    &key,
                    "metallic_roughness_texture",
                    value.metallic_roughness_texture,
                )?,
                occlusion_texture: parse_optional_asset_reference(
                    ctx,
                    &key,
                    "occlusion_texture",
                    value.occlusion_texture,
                )?,
                emissive_texture: parse_optional_asset_reference(
                    ctx,
                    &key,
                    "emissive_texture",
                    value.emissive_texture,
                )?,
                alpha_texture: parse_optional_asset_reference(
                    ctx,
                    &key,
                    "alpha_texture",
                    value.alpha_texture,
                )?,
                shade_color: value.shade_color,
                rim_color: value.rim_color,
                outline_color: value.outline_color,
                shadow_strength: value.shadow_strength,
                shadow_threshold: value.shadow_threshold,
                shadow_softness: value.shadow_softness,
                matcap_strength: value.matcap_strength,
                rim_strength: value.rim_strength,
                rim_width: value.rim_width,
                outline_width: value.outline_width,
                double_sided: value.double_sided,
            };
            materials.insert(normalized, settings);
        }

        Ok(Self {
            generate_node: raw.generate_node,
            import_materials: raw.import_materials,
            import_animations: raw.import_animations,
            import_skinning: raw.import_skinning,
            import_morphs: raw.import_morphs,
            animation_sample_rate,
            animation_loop: raw.animation_loop,
            scale,
            flip_uv_v: raw.flip_uv_v,
            material_pipeline,
            textures,
            materials,
        })
    }

    fn texture_asset_id(&self, reference: &str) -> Option<AssetId> {
        let normalized = normalize_texture_reference(reference);
        self.textures.get(&normalized).copied().or_else(|| {
            Path::new(&normalized)
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| self.textures.get(name).copied())
        })
    }

    fn material_settings(&self, material_name: &str) -> Option<&MaterialSettings> {
        let normalized = normalize_material_key(material_name);
        self.materials.get(&normalized).or_else(|| {
            self.materials
                .iter()
                .filter(|(key, _)| {
                    normalized.contains(key.as_str())
                        || key.contains(normalized.as_str())
                        || is_subsequence(key, &normalized)
                        || is_subsequence(&normalized, key)
                })
                .max_by_key(|(key, _)| key.len())
                .map(|(_, settings)| settings)
        })
    }
}

fn validate_material_override(
    material_name: &str,
    value: &MaterialSettingsFile,
) -> Result<(), AssetRegistryError> {
    if let Some(base_color) = value.base_color {
        validate_finite_range(material_name, "base_color", &base_color, 0.0, 1.0)?;
    }
    if let Some(color) = value.emissive_color {
        validate_finite_range(material_name, "emissive_color", &color, 0.0, f32::INFINITY)?;
    }
    if let Some(color) = value.shade_color {
        validate_finite_range(material_name, "shade_color", &color, 0.0, f32::INFINITY)?;
    }
    if let Some(color) = value.rim_color {
        validate_finite_range(material_name, "rim_color", &color, 0.0, f32::INFINITY)?;
    }
    if let Some(color) = value.outline_color {
        validate_finite_range(material_name, "outline_color", &color, 0.0, f32::INFINITY)?;
    }
    if let Some(tiling) = value.tiling {
        validate_finite_range(
            material_name,
            "tiling",
            &tiling,
            -f32::INFINITY,
            f32::INFINITY,
        )?;
    }
    if let Some(offset) = value.offset {
        validate_finite_range(
            material_name,
            "offset",
            &offset,
            -f32::INFINITY,
            f32::INFINITY,
        )?;
    }
    if let Some(metallic) = value.metallic {
        validate_finite_scalar(material_name, "metallic", metallic, 0.0, 1.0)?;
    }
    if let Some(roughness) = value.roughness {
        validate_finite_scalar(material_name, "roughness", roughness, 0.04, 1.0)?;
    }
    if let Some(emissive_strength) = value.emissive_strength {
        validate_finite_scalar(
            material_name,
            "emissive_strength",
            emissive_strength,
            0.0,
            f32::INFINITY,
        )?;
    }
    if let Some(value) = value.shadow_strength {
        validate_finite_scalar(material_name, "shadow_strength", value, 0.0, f32::INFINITY)?;
    }
    if let Some(value) = value.shadow_threshold {
        validate_finite_scalar(material_name, "shadow_threshold", value, 0.0, 1.0)?;
    }
    if let Some(value) = value.shadow_softness {
        validate_finite_scalar(material_name, "shadow_softness", value, 0.001, 1.0)?;
    }
    if let Some(value) = value.matcap_strength {
        validate_finite_scalar(material_name, "matcap_strength", value, 0.0, f32::INFINITY)?;
    }
    if let Some(value) = value.rim_strength {
        validate_finite_scalar(material_name, "rim_strength", value, 0.0, f32::INFINITY)?;
    }
    if let Some(value) = value.rim_width {
        validate_finite_scalar(material_name, "rim_width", value, 0.001, f32::INFINITY)?;
    }
    if let Some(value) = value.outline_width {
        validate_finite_scalar(material_name, "outline_width", value, 0.0, f32::INFINITY)?;
    }
    if let Some(alpha_mode) = &value.alpha_mode {
        validate_alpha_mode(material_name, alpha_mode)?;
    }
    Ok(())
}

fn validate_finite_range<const N: usize>(
    material_name: &str,
    field_name: &str,
    values: &[f32; N],
    min: f32,
    max: f32,
) -> Result<(), AssetRegistryError> {
    for value in values {
        validate_finite_scalar(material_name, field_name, *value, min, max)?;
    }
    Ok(())
}

fn validate_finite_scalar(
    material_name: &str,
    field_name: &str,
    value: f32,
    min: f32,
    max: f32,
) -> Result<(), AssetRegistryError> {
    if value.is_finite() && value >= min && value <= max {
        return Ok(());
    }
    Err(AssetRegistryError::Import(format!(
        "invalid {field_name} for FBX material '{material_name}': {value}"
    )))
}

fn validate_alpha_mode(material_name: &str, value: &str) -> Result<(), AssetRegistryError> {
    if value.is_empty() || value == "opaque" || value == "blend" {
        return Ok(());
    }
    if let Some(threshold) = value.strip_prefix("cutoff:") {
        let threshold: f32 = threshold
            .parse()
            .map_err(|err: std::num::ParseFloatError| {
                AssetRegistryError::Import(format!(
                    "invalid alpha_mode for FBX material '{material_name}': {err}"
                ))
            })?;
        return validate_finite_scalar(material_name, "alpha_mode cutoff", threshold, 0.0, 1.0);
    }
    Err(AssetRegistryError::Import(format!(
        "invalid alpha_mode for FBX material '{material_name}': {value}"
    )))
}

fn parse_optional_asset_reference(
    ctx: &ImportContext,
    material_name: &str,
    field_name: &str,
    value: Option<String>,
) -> Result<Option<AssetId>, AssetRegistryError> {
    value
        .map(|value| resolve_import_asset_reference(ctx, material_name, field_name, &value))
        .transpose()
}

fn resolve_import_asset_reference(
    ctx: &ImportContext,
    owner: &str,
    field_name: &str,
    value: &str,
) -> Result<AssetId, AssetRegistryError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(AssetRegistryError::Import(format!(
            "empty {field_name} asset reference for {owner}"
        )));
    }
    ctx.resolve_asset_reference(value).ok_or_else(|| {
        AssetRegistryError::Import(format!(
            "unresolved {field_name} asset reference for {owner}: {value}"
        ))
    })
}

fn default_true() -> bool {
    true
}

fn default_scale() -> f32 {
    1.0
}

fn default_sample_rate() -> f32 {
    30.0
}

fn default_material_pipeline() -> String {
    "pbr".to_string()
}

fn parse_material_pipeline(value: &str) -> Result<FbxMaterialPipeline, AssetRegistryError> {
    match value.trim().to_ascii_lowercase().as_str() {
        "" | "pbr" => Ok(FbxMaterialPipeline::Pbr),
        "unlit" => Ok(FbxMaterialPipeline::Unlit),
        "stylized" | "toon" => Ok(FbxMaterialPipeline::Stylized),
        other => Err(AssetRegistryError::Import(format!(
            "FBX material_pipeline must be 'pbr', 'unlit', or 'stylized', got '{other}'"
        ))),
    }
}

fn write_output(
    ctx: &ImportContext,
    asset_id: AssetId,
    subasset: Option<String>,
    type_name: &str,
    bytes: &[u8],
    dependencies: Vec<AssetId>,
) -> Result<ImportOutput, AssetRegistryError> {
    let output_path = ctx.cache_path(asset_id);
    fs::write(&output_path, bytes)?;
    Ok(ImportOutput {
        asset_id,
        subasset,
        type_name: type_name.to_string(),
        output_path,
        output_hash: hash_bytes(bytes),
        dependencies,
    })
}

struct ExtractedMesh {
    geometry_id: ObjectId,
    material_object_id: Option<ObjectId>,
    mesh: Mesh,
    vertex_control_points: Vec<u32>,
}

#[derive(Clone, Copy)]
struct MeshAssetBinding {
    asset_id: AssetId,
    material_object_id: Option<ObjectId>,
}

#[derive(Clone, Copy)]
struct AnimationNodeBinding {
    skeleton_id: AssetId,
    graph_id: Option<AssetId>,
    bone_count: u16,
}

struct ExtractedMeshGeometry {
    material_object_id: Option<ObjectId>,
    mesh: Mesh,
    vertex_control_points: Vec<u32>,
}

#[derive(Default)]
struct ExpandedMeshBuffers {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uv_sets: Vec<Vec<[f32; 2]>>,
    colors: Vec<[f32; 4]>,
    control_points: Vec<u32>,
}

struct DeduplicatedMeshBuffers {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    uv_sets: Vec<Vec<[f32; 2]>>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
    control_points: Vec<u32>,
}

struct ColorLayerSamples<'a> {
    colors: &'a [f64],
    indices: Option<&'a [i32]>,
    mapping_mode: MappingMode,
}

impl<'a> ColorLayerSamples<'a> {
    fn from_layer(layer: LayerElementColorHandle<'a>) -> Result<Self, AssetRegistryError> {
        let colors = layer
            .children_by_name("Colors")
            .next()
            .ok_or_else(|| {
                AssetRegistryError::Import("FBX color layer error: missing Colors".into())
            })?
            .attributes()
            .get(0)
            .ok_or_else(|| {
                AssetRegistryError::Import("FBX color layer error: Colors has no data".into())
            })?
            .get_arr_f64_or_type()
            .map_err(|ty| {
                AssetRegistryError::Import(format!(
                    "FBX color layer error: expected f64 Colors, got {ty:?}"
                ))
            })?;

        if colors.len() % 4 != 0 {
            return Err(AssetRegistryError::Import(format!(
                "FBX color layer error: Colors length must be a multiple of 4, got {}",
                colors.len()
            )));
        }

        let mapping_mode = layer.mapping_mode().map_err(|err| {
            AssetRegistryError::Import(format!("FBX color layer mapping error: {err}"))
        })?;

        let indices = match layer.reference_mode().map_err(|err| {
            AssetRegistryError::Import(format!("FBX color layer reference error: {err}"))
        })? {
            ReferenceMode::Direct => None,
            ReferenceMode::IndexToDirect => Some(color_index_slice(layer)?),
        };

        Ok(Self {
            colors,
            indices,
            mapping_mode,
        })
    }

    fn color(
        &self,
        triangles: &TriangleVertices<'_>,
        triangle_vertex: TriangleVertexIndex,
    ) -> Result<[f64; 4], AssetRegistryError> {
        let direct_index = self.direct_index(triangles, triangle_vertex)?;
        let color_count = self.colors.len() / 4;
        if direct_index >= color_count {
            return Err(AssetRegistryError::Import(format!(
                "FBX color sample error: color index {direct_index} out of range {color_count}"
            )));
        }
        let offset = direct_index * 4;
        Ok([
            self.colors[offset],
            self.colors[offset + 1],
            self.colors[offset + 2],
            self.colors[offset + 3],
        ])
    }

    fn direct_index(
        &self,
        triangles: &TriangleVertices<'_>,
        triangle_vertex: TriangleVertexIndex,
    ) -> Result<usize, AssetRegistryError> {
        let source_index = match self.mapping_mode {
            MappingMode::None | MappingMode::ByEdge => {
                return Err(AssetRegistryError::Import(format!(
                    "FBX color sample error: unsupported mapping mode {:?}",
                    self.mapping_mode
                )));
            }
            MappingMode::ByControlPoint => triangles
                .control_point_index(triangle_vertex)
                .ok_or_else(|| {
                    AssetRegistryError::Import(format!(
                        "FBX color sample error: missing control point for triangle vertex {}",
                        triangle_vertex.to_usize()
                    ))
                })?
                .to_u32() as usize,
            MappingMode::ByPolygonVertex => triangle_vertex.to_usize(),
            MappingMode::ByPolygon => triangles
                .polygon_index(triangle_vertex.triangle_index())
                .ok_or_else(|| {
                    AssetRegistryError::Import(format!(
                        "FBX color sample error: missing polygon for triangle vertex {}",
                        triangle_vertex.to_usize()
                    ))
                })?
                .to_usize(),
            MappingMode::AllSame => 0,
        };

        if let Some(indices) = self.indices {
            let index = match indices.get(source_index).copied() {
                Some(index) => index,
                None if self.colors.len() == 4 => return Ok(0),
                None => {
                    return Err(AssetRegistryError::Import(format!(
                        "FBX color sample error: ColorIndex source index {source_index} out of range {}",
                        indices.len()
                    )));
                }
            };
            Ok(if index < 0 {
                !index as usize
            } else {
                index as usize
            })
        } else {
            Ok(source_index)
        }
    }
}

fn color_index_slice(layer: LayerElementColorHandle<'_>) -> Result<&[i32], AssetRegistryError> {
    let index_node = layer
        .children_by_name("ColorsIndex")
        .next()
        .or_else(|| layer.children_by_name("ColorIndex").next())
        .ok_or_else(|| {
            AssetRegistryError::Import(
                "FBX color layer error: missing ColorsIndex/ColorIndex".into(),
            )
        })?;
    index_node
        .attributes()
        .get(0)
        .ok_or_else(|| AssetRegistryError::Import("FBX color layer index has no data".into()))?
        .get_arr_i32_or_type()
        .map_err(|ty| {
            AssetRegistryError::Import(format!(
                "FBX color layer error: expected i32 color indices, got {ty:?}"
            ))
        })
}

fn extract_meshes(
    doc: &Document,
    conversion: CoordinateConversion,
    settings: &FbxImportSettings,
) -> Result<Vec<ExtractedMesh>, AssetRegistryError> {
    let material_slots = material_slots_by_geometry(doc);
    let mut handles = doc
        .objects()
        .filter_map(|obj| match obj.get_typed() {
            TypedObjectHandle::Geometry(TypedGeometryHandle::Mesh(mesh)) => {
                Some((obj.object_id(), mesh))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    handles.sort_by_key(|(id, _)| *id);

    let mut meshes = Vec::with_capacity(handles.len());
    for (id, mesh) in handles {
        let slots = material_slots.get(&id).map(Vec::as_slice).unwrap_or(&[]);
        for geometry in extract_mesh_geometry(mesh, conversion, slots, settings)? {
            meshes.push(ExtractedMesh {
                geometry_id: id,
                material_object_id: geometry.material_object_id,
                mesh: geometry.mesh,
                vertex_control_points: geometry.vertex_control_points,
            });
        }
    }
    Ok(meshes)
}

fn extract_mesh_geometry(
    mesh: fbxcel_dom::v7400::object::geometry::MeshHandle<'_>,
    conversion: CoordinateConversion,
    material_slots: &[ObjectId],
    settings: &FbxImportSettings,
) -> Result<Vec<ExtractedMeshGeometry>, AssetRegistryError> {
    let poly_verts = mesh
        .polygon_vertices()
        .map_err(|e| AssetRegistryError::Import(format!("FBX polygon vertices error: {e}")))?;

    let triangle_vertices = poly_verts
        .triangulate_each(|_poly_verts, polygon, triangles| {
            if polygon.len() >= 3 {
                for i in 1..polygon.len() - 1 {
                    triangles.push([polygon[0], polygon[i], polygon[i + 1]]);
                }
            }
            Ok(())
        })
        .map_err(|e| AssetRegistryError::Import(format!("FBX triangulation error: {e}")))?;

    if triangle_vertices.is_empty() {
        return Err(AssetRegistryError::Import("mesh has no vertices".into()));
    }

    let normal_layer = first_normal_layer(mesh)?;
    let normal_data = normal_layer
        .as_ref()
        .map(|layer| {
            layer
                .normals()
                .map_err(|e| AssetRegistryError::Import(format!("FBX normal layer error: {e}")))
        })
        .transpose()?;
    let uv_layers = all_uv_layers(mesh)?;
    let uv_data = uv_layers
        .iter()
        .map(|layer| {
            layer
                .uv()
                .map_err(|e| AssetRegistryError::Import(format!("FBX UV layer error: {e}")))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let color_layer = first_color_layer(mesh)?;
    let color_data = color_layer.map(ColorLayerSamples::from_layer).transpose()?;
    let material_layer = first_material_layer(mesh)?;
    let material_data = material_layer
        .as_ref()
        .map(|layer| {
            layer
                .materials()
                .map_err(|e| AssetRegistryError::Import(format!("FBX material layer error: {e}")))
        })
        .transpose()?;

    let triangle_indices = triangle_vertices
        .triangle_vertex_indices()
        .collect::<Vec<_>>();
    let mut groups: BTreeMap<Option<u32>, ExpandedMeshBuffers> = BTreeMap::new();

    for triangle in triangle_indices.chunks(3) {
        if triangle.len() != 3 {
            continue;
        }
        let material_index = material_data.as_ref().and_then(|materials| {
            materials
                .material_index(&triangle_vertices, triangle[0])
                .ok()
                .map(|index| index.to_u32())
        });
        let group = groups.entry(material_index).or_default();
        for &tri_vi in triangle {
            let control_point_index = triangle_vertices
                .control_point_index(tri_vi)
                .ok_or_else(|| {
                    AssetRegistryError::Import(format!(
                        "FBX triangle vertex {} references a missing control point index",
                        tri_vi.to_usize()
                    ))
                })?
                .to_u32();
            let point = triangle_vertices.control_point(tri_vi).ok_or_else(|| {
                AssetRegistryError::Import(format!(
                    "FBX triangle vertex {} references a missing control point",
                    tri_vi.to_usize()
                ))
            })?;
            group.control_points.push(control_point_index);
            group.positions.push(conversion.position([
                point.x as f32,
                point.y as f32,
                point.z as f32,
            ]));

            if let Some(normal_data) = &normal_data {
                let normal = normal_data
                    .normal(&triangle_vertices, tri_vi)
                    .map_err(|e| {
                        AssetRegistryError::Import(format!("FBX normal sample error: {e}"))
                    })?;
                group.normals.push(conversion.normal([
                    normal.x as f32,
                    normal.y as f32,
                    normal.z as f32,
                ]));
            }

            if !uv_data.is_empty() && group.uv_sets.len() != uv_data.len() {
                group.uv_sets.resize_with(uv_data.len(), Vec::new);
            }
            for (set_index, uv_data) in uv_data.iter().enumerate() {
                let uv = uv_data
                    .uv(&triangle_vertices, tri_vi)
                    .map_err(|e| AssetRegistryError::Import(format!("FBX UV sample error: {e}")))?;
                group.uv_sets[set_index]
                    .push(apply_uv_settings([uv.x as f32, uv.y as f32], settings));
            }

            if let Some(color_data) = &color_data {
                let color = color_data.color(&triangle_vertices, tri_vi)?;
                group.colors.push([
                    color[0] as f32,
                    color[1] as f32,
                    color[2] as f32,
                    color[3] as f32,
                ]);
            }
        }
    }

    let mut outputs = Vec::with_capacity(groups.len());
    for (material_index, mut group) in groups {
        let group_vertex_count = group.positions.len();
        if group.normals.len() != group_vertex_count {
            group.normals = generate_flat_normals(&group.positions);
        }
        if group.uv_sets.is_empty() {
            group.uv_sets.push(vec![[0.0, 0.0]; group_vertex_count]);
        }
        for uv_set in &mut group.uv_sets {
            if uv_set.len() != group_vertex_count {
                *uv_set = vec![[0.0, 0.0]; group_vertex_count];
            }
        }
        if group.colors.len() != group_vertex_count {
            group.colors.clear();
        }

        let deduped = deduplicate_vertices(
            group.positions,
            group.normals,
            group.uv_sets,
            group.colors,
            group.control_points,
        );
        let (min, max) = compute_bounds(&deduped.positions);
        let tangents = generate_tangents(
            &deduped.positions,
            &deduped.normals,
            &deduped.uvs,
            &deduped.indices,
        );
        let vertex_format = if !deduped.uvs.is_empty() {
            VertexFormat::PositionNormalUv
        } else if !deduped.normals.is_empty() {
            VertexFormat::PositionNormal
        } else {
            VertexFormat::Position
        };
        let material_object_id = material_index
            .and_then(|index| material_slots.get(index as usize).copied())
            .or_else(|| material_slots.first().copied());
        outputs.push(ExtractedMeshGeometry {
            material_object_id,
            mesh: Mesh {
                positions: deduped.positions,
                normals: deduped.normals,
                uvs: deduped.uvs,
                uv_sets: deduped.uv_sets,
                colors: deduped.colors,
                tangents,
                indices: deduped.indices,
                bounds: BoundingBox { min, max },
                vertex_format,
                lods: Vec::new(),
            },
            vertex_control_points: deduped.control_points,
        });
    }

    if outputs.is_empty() {
        return Err(AssetRegistryError::Import(
            "mesh has no triangulated output".into(),
        ));
    }

    Ok(outputs)
}

#[derive(Clone, Copy)]
struct CoordinateConversion {
    up_axis: i32,
    unit_scale: f32,
}

impl CoordinateConversion {
    fn from_document(doc: &Document) -> Self {
        let Some(settings) = doc.global_settings() else {
            return Self {
                up_axis: 1,
                unit_scale: 1.0,
            };
        };
        let props = settings.raw_properties();
        let up_axis = props
            .get_property("UpAxis")
            .and_then(|prop| prop.load_value(PrimitiveLoader::<i32>::new()).ok())
            .unwrap_or(1);
        let unit_scale = props
            .get_property("UnitScaleFactor")
            .and_then(|prop| prop.load_value(PrimitiveLoader::<f64>::new()).ok())
            .map(|scale| (scale as f32) * 0.01)
            .unwrap_or(1.0);
        Self {
            up_axis,
            unit_scale,
        }
    }

    fn with_scale(mut self, scale: f32) -> Self {
        self.unit_scale *= scale;
        self
    }

    fn position(self, value: [f32; 3]) -> [f32; 3] {
        let value = if self.up_axis == 2 {
            [value[0], value[2], -value[1]]
        } else {
            value
        };
        [
            value[0] * self.unit_scale,
            value[1] * self.unit_scale,
            value[2] * self.unit_scale,
        ]
    }

    fn normal(self, value: [f32; 3]) -> [f32; 3] {
        if self.up_axis == 2 {
            [value[0], value[2], -value[1]]
        } else {
            value
        }
    }

    fn basis_matrix(self) -> Mat4 {
        if self.up_axis == 2 {
            Mat4::from_cols(
                Vec4::new(1.0, 0.0, 0.0, 0.0),
                Vec4::new(0.0, 0.0, -1.0, 0.0),
                Vec4::new(0.0, 1.0, 0.0, 0.0),
                Vec4::W,
            )
        } else {
            Mat4::IDENTITY
        }
    }

    fn conversion_matrix(self) -> Mat4 {
        Mat4::from_scale(Vec3::splat(self.unit_scale)) * self.basis_matrix()
    }

    fn transform_matrix(self, matrix: Mat4) -> Mat4 {
        let conversion = self.conversion_matrix();
        conversion * matrix * conversion.inverse()
    }
}

fn has_limb_nodes(doc: &Document) -> bool {
    doc.objects().any(|obj| {
        matches!(
            obj.get_typed(),
            TypedObjectHandle::Model(TypedModelHandle::LimbNode(_))
        )
    })
}

fn extract_skeleton(
    doc: &Document,
    conversion: CoordinateConversion,
) -> Result<Skeleton, AssetRegistryError> {
    let mut bones = doc
        .objects()
        .filter_map(|obj| match obj.get_typed() {
            TypedObjectHandle::Model(TypedModelHandle::LimbNode(limb)) => {
                Some((obj.object_id(), limb))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    bones.sort_by_key(|(id, _)| id.raw());

    if bones.is_empty() {
        return Err(AssetRegistryError::Import(
            "FBX skeleton has no limb nodes".into(),
        ));
    }

    let bone_ids = bones
        .iter()
        .map(|(id, _)| *id)
        .collect::<std::collections::HashSet<_>>();
    let mut bone_by_id = HashMap::new();
    for (id, limb) in &bones {
        bone_by_id.insert(*id, *limb);
    }

    let mut children: HashMap<Option<ObjectId>, Vec<ObjectId>> = HashMap::new();
    for (id, limb) in &bones {
        let parent = limb_parent_id(*limb).filter(|parent| bone_ids.contains(parent));
        children.entry(parent).or_default().push(*id);
    }
    for child_ids in children.values_mut() {
        child_ids.sort_by_key(|id| id.raw());
    }

    let mut ordered = Vec::with_capacity(bones.len());
    fn visit(
        id: ObjectId,
        children: &HashMap<Option<ObjectId>, Vec<ObjectId>>,
        ordered: &mut Vec<ObjectId>,
    ) {
        ordered.push(id);
        if let Some(child_ids) = children.get(&Some(id)) {
            for child_id in child_ids {
                visit(*child_id, children, ordered);
            }
        }
    }
    if let Some(roots) = children.get(&None) {
        for root in roots {
            visit(*root, &children, &mut ordered);
        }
    }
    if ordered.len() != bones.len() {
        for (id, _) in &bones {
            if !ordered.contains(id) {
                visit(*id, &children, &mut ordered);
            }
        }
    }

    let mut index_by_id = HashMap::new();
    for (index, id) in ordered.iter().enumerate() {
        index_by_id.insert(*id, index as i16);
    }

    let mut bone_names = Vec::with_capacity(ordered.len());
    let mut parent_indices = Vec::with_capacity(ordered.len());
    let mut rest_pose = Vec::with_capacity(ordered.len());

    for id in &ordered {
        let limb = bone_by_id[id];
        bone_names.push(clean_object_name(limb.name().unwrap_or("Bone")));
        let parent = limb_parent_id(limb)
            .and_then(|parent| index_by_id.get(&parent).copied())
            .unwrap_or(-1);
        parent_indices.push(parent);
        rest_pose.push(read_model_transform(limb, conversion));
    }

    let inverse_bind_matrices = extract_inverse_bind_matrices(doc, &index_by_id, ordered.len());
    Ok(Skeleton::new(
        bone_names,
        parent_indices,
        rest_pose,
        inverse_bind_matrices,
    ))
}

fn limb_parent_id(limb: LimbNodeHandle<'_>) -> Option<ObjectId> {
    match limb.parent_model()? {
        TypedModelHandle::LimbNode(parent) => Some(parent.object_id()),
        _ => None,
    }
}

fn read_model_transform(
    limb: LimbNodeHandle<'_>,
    conversion: CoordinateConversion,
) -> BoneTransform {
    let props = limb.properties_by_native_typename("FbxNode");
    read_transform_properties(&props, conversion)
}

fn read_transform_properties(
    props: &ObjectProperties<'_>,
    conversion: CoordinateConversion,
) -> BoneTransform {
    let translation = read_vec3_property(props, "Lcl Translation", Vec3::ZERO);
    let rotation_deg = read_vec3_property(props, "Lcl Rotation", Vec3::ZERO);
    let scale = read_vec3_property(props, "Lcl Scaling", Vec3::ONE);
    let pre_rotation_deg = read_vec3_property(props, "PreRotation", Vec3::ZERO);
    let post_rotation_deg = read_vec3_property(props, "PostRotation", Vec3::ZERO);
    let rotation_offset = read_vec3_property(props, "RotationOffset", Vec3::ZERO);
    let rotation_pivot = read_vec3_property(props, "RotationPivot", Vec3::ZERO);
    let scaling_offset = read_vec3_property(props, "ScalingOffset", Vec3::ZERO);
    let scaling_pivot = read_vec3_property(props, "ScalingPivot", Vec3::ZERO);

    let source_matrix = Mat4::from_translation(translation)
        * Mat4::from_translation(rotation_offset)
        * Mat4::from_translation(rotation_pivot)
        * Mat4::from_quat(euler_degrees_to_quat(pre_rotation_deg))
        * Mat4::from_quat(euler_degrees_to_quat(rotation_deg))
        * Mat4::from_quat(euler_degrees_to_quat(post_rotation_deg).inverse())
        * Mat4::from_translation(-rotation_pivot)
        * Mat4::from_translation(scaling_offset)
        * Mat4::from_translation(scaling_pivot)
        * Mat4::from_scale(scale)
        * Mat4::from_translation(-scaling_pivot);

    let matrix = conversion.transform_matrix(source_matrix);
    let (scale, rotation, translation) = matrix.to_scale_rotation_translation();
    BoneTransform {
        translation,
        rotation,
        scale,
    }
}

fn read_vec3_property(props: &ObjectProperties<'_>, name: &str, default: Vec3) -> Vec3 {
    props
        .get_property(name)
        .and_then(|prop| prop.load_value(F64Arr3Loader::new()).ok())
        .map(|v| Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32))
        .unwrap_or(default)
}

fn read_f32_property_any(props: &ObjectProperties<'_>, names: &[&str], default: f32) -> f32 {
    names
        .iter()
        .find_map(|name| {
            props
                .get_property(name)
                .and_then(|prop| prop.load_value(PrimitiveLoader::<f64>::new()).ok())
        })
        .map(|value| value as f32)
        .unwrap_or(default)
}

fn read_i32_property_any(props: &ObjectProperties<'_>, names: &[&str], default: i32) -> i32 {
    names
        .iter()
        .find_map(|name| {
            props
                .get_property(name)
                .and_then(|prop| prop.load_value(PrimitiveLoader::<i32>::new()).ok())
        })
        .unwrap_or(default)
}

fn euler_degrees_to_quat(value: Vec3) -> Quat {
    Quat::from_euler(
        EulerRot::XYZ,
        value.x.to_radians(),
        value.y.to_radians(),
        value.z.to_radians(),
    )
    .normalize()
}

fn extract_inverse_bind_matrices(
    doc: &Document,
    index_by_id: &HashMap<ObjectId, i16>,
    bone_count: usize,
) -> Vec<Mat4> {
    let mut matrices = vec![Mat4::IDENTITY; bone_count];
    for obj in doc.objects() {
        let TypedObjectHandle::SubDeformer(
            fbxcel_dom::v7400::object::deformer::TypedSubDeformerHandle::Cluster(cluster),
        ) = obj.get_typed()
        else {
            continue;
        };
        let Some(target_bone) = cluster
            .source_objects()
            .filter(|conn| conn.label().is_none())
            .filter_map(|conn| conn.object_handle())
            .find_map(|obj| match obj.get_typed() {
                TypedObjectHandle::Model(TypedModelHandle::LimbNode(limb)) => {
                    Some(limb.object_id())
                }
                _ => None,
            })
        else {
            continue;
        };
        let Some(&bone_index) = index_by_id.get(&target_bone) else {
            continue;
        };
        let Some(values) = obj
            .node()
            .children_by_name("TransformLink")
            .next()
            .and_then(|node| node.attributes().get(0))
            .and_then(|attr| attr.get_arr_f64())
        else {
            continue;
        };
        if values.len() == 16 {
            let mut cols = [0.0_f32; 16];
            for (out, value) in cols.iter_mut().zip(values.iter()) {
                *out = *value as f32;
            }
            let bind = Mat4::from_cols_array(&cols);
            matrices[bone_index as usize] = bind.inverse();
        }
    }
    matrices
}

fn bone_indices_by_id(doc: &Document, skeleton: &Skeleton) -> HashMap<ObjectId, u16> {
    let mut out = HashMap::new();
    for obj in doc.objects() {
        let TypedObjectHandle::Model(TypedModelHandle::LimbNode(limb)) = obj.get_typed() else {
            continue;
        };
        let Some(name) = limb.name().map(clean_object_name) else {
            continue;
        };
        if let Some(index) = skeleton.bone_index(&name) {
            out.insert(obj.object_id(), index);
        }
    }
    out
}

fn extract_skin_influences(
    doc: &Document,
    geometry_id: ObjectId,
    vertex_control_points: &[u32],
    bone_indices_by_id: &HashMap<ObjectId, u16>,
) -> Result<Option<Vec<SkinInfluence>>, AssetRegistryError> {
    let Some(geometry) = geometry_id.to_object_handle(doc) else {
        return Ok(None);
    };
    let TypedObjectHandle::Geometry(TypedGeometryHandle::Mesh(mesh)) = geometry.get_typed() else {
        return Ok(None);
    };
    let mut by_control_point: HashMap<u32, Vec<(u16, f32)>> = HashMap::new();
    for skin in mesh.skins() {
        for cluster in skin.clusters() {
            let Some(bone_id) = cluster
                .source_objects()
                .filter(|conn| conn.label().is_none())
                .filter_map(|conn| conn.object_handle())
                .find_map(|obj| match obj.get_typed() {
                    TypedObjectHandle::Model(TypedModelHandle::LimbNode(limb)) => {
                        Some(limb.object_id())
                    }
                    _ => None,
                })
            else {
                continue;
            };
            let Some(&bone_index) = bone_indices_by_id.get(&bone_id) else {
                continue;
            };
            let Some(indices) = cluster
                .node()
                .children_by_name("Indexes")
                .next()
                .and_then(|node| node.attributes().get(0))
                .and_then(|attr| attr.get_arr_i32())
            else {
                continue;
            };
            let Some(weights) = cluster
                .node()
                .children_by_name("Weights")
                .next()
                .and_then(|node| node.attributes().get(0))
                .and_then(|attr| attr.get_arr_f64())
            else {
                continue;
            };
            for (control_point, weight) in indices.iter().zip(weights.iter()) {
                if *control_point < 0 || *weight <= 0.0 {
                    continue;
                }
                by_control_point
                    .entry(*control_point as u32)
                    .or_default()
                    .push((bone_index, *weight as f32));
            }
        }
    }
    if by_control_point.is_empty() {
        return Ok(None);
    }

    let influences = vertex_control_points
        .iter()
        .map(|control_point| {
            let mut weights = by_control_point
                .get(control_point)
                .cloned()
                .unwrap_or_default();
            weights.sort_by(|a, b| b.1.total_cmp(&a.1));
            let mut influence = SkinInfluence::default();
            let total: f32 = weights.iter().take(4).map(|(_, weight)| *weight).sum();
            if total > 0.0 {
                for (slot, (joint, weight)) in weights.into_iter().take(4).enumerate() {
                    influence.joints[slot] = joint;
                    influence.weights[slot] = weight / total;
                }
            }
            influence
        })
        .collect();
    Ok(Some(influences))
}

fn extract_morph_targets_for_mesh(
    doc: &Document,
    geometry_id: ObjectId,
    vertex_control_points: &[u32],
    base_vertex_normals: &[[f32; 3]],
    conversion: CoordinateConversion,
) -> Result<Option<MorphTargetData>, AssetRegistryError> {
    let Some(object) = geometry_id.to_object_handle(doc) else {
        return Ok(None);
    };
    let TypedObjectHandle::Geometry(TypedGeometryHandle::Mesh(mesh)) = object.get_typed() else {
        return Ok(None);
    };
    let base_control_points = read_geometry_vec3_array(mesh.node(), "Vertices", conversion, true)?;
    if base_control_points.is_empty() {
        return Ok(None);
    }

    let mut targets = Vec::new();
    for blendshape in mesh.blendshapes() {
        for channel in blendshape.blendshape_channels() {
            let channel_name = channel
                .name()
                .map(clean_object_name)
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| format!("Morph{}", targets.len()));
            for shape in channel.shapes() {
                let target_name = shape
                    .name()
                    .map(clean_object_name)
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| channel_name.clone());
                let indexes = read_geometry_i32_array(shape.node(), "Indexes")?;
                let vertices =
                    read_geometry_vec3_array(shape.node(), "Vertices", conversion, true)?;
                let normals = read_geometry_vec3_array(shape.node(), "Normals", conversion, false)?;
                if indexes.is_empty() || vertices.is_empty() {
                    continue;
                }
                let mut control_point_deltas: HashMap<u32, [f32; 3]> = HashMap::new();
                for (index, vertex) in indexes.iter().zip(vertices.iter()) {
                    let control_point = (*index).max(0) as u32;
                    let Some(base) = base_control_points.get(control_point as usize) else {
                        continue;
                    };
                    control_point_deltas.insert(
                        control_point,
                        [
                            vertex[0] - base[0],
                            vertex[1] - base[1],
                            vertex[2] - base[2],
                        ],
                    );
                }
                let mut control_point_normals: HashMap<u32, [f32; 3]> = HashMap::new();
                if normals.len() == indexes.len()
                    && base_vertex_normals.len() == vertex_control_points.len()
                {
                    for (index, normal) in indexes.iter().zip(normals.iter()) {
                        let control_point = (*index).max(0) as u32;
                        control_point_normals.insert(control_point, *normal);
                    }
                }
                let mut position_deltas = vec![[0.0, 0.0, 0.0]; vertex_control_points.len()];
                let mut normal_deltas = vec![[0.0, 0.0, 0.0]; vertex_control_points.len()];
                for (vertex_index, control_point) in vertex_control_points.iter().enumerate() {
                    if let Some(delta) = control_point_deltas.get(control_point) {
                        position_deltas[vertex_index] = *delta;
                    }
                    if let (Some(target_normal), Some(base_normal)) = (
                        control_point_normals.get(control_point),
                        base_vertex_normals.get(vertex_index),
                    ) {
                        normal_deltas[vertex_index] = [
                            target_normal[0] - base_normal[0],
                            target_normal[1] - base_normal[1],
                            target_normal[2] - base_normal[2],
                        ];
                    }
                }
                if position_deltas.iter().all(|delta| {
                    delta
                        .iter()
                        .all(|component| component.abs() <= f32::EPSILON)
                }) {
                    continue;
                }
                targets.push(MorphTarget {
                    name: target_name,
                    position_deltas,
                    normal_deltas,
                });
            }
        }
    }

    if targets.is_empty() {
        return Ok(None);
    }
    Ok(Some(MorphTargetData {
        vertex_count: vertex_control_points.len() as u32,
        targets,
    }))
}

fn read_geometry_vec3_array(
    node: NodeHandle<'_>,
    child_name: &str,
    conversion: CoordinateConversion,
    is_position: bool,
) -> Result<Vec<[f32; 3]>, AssetRegistryError> {
    let Some(attr) = node
        .children_by_name(child_name)
        .next()
        .and_then(|node| node.attributes().get(0))
    else {
        return Ok(Vec::new());
    };
    let Some(values) = attr
        .get_arr_f64()
        .map(|values| values.iter().copied().collect::<Vec<_>>())
        .or_else(|| {
            attr.get_arr_f32()
                .map(|values| values.iter().map(|value| *value as f64).collect())
        })
    else {
        return Err(AssetRegistryError::Import(format!(
            "FBX {child_name} array must contain floating point values"
        )));
    };
    if values.len() % 3 != 0 {
        return Err(AssetRegistryError::Import(format!(
            "FBX {child_name} array length must be a multiple of 3"
        )));
    }
    Ok(values
        .chunks_exact(3)
        .map(|chunk| {
            let value = [chunk[0] as f32, chunk[1] as f32, chunk[2] as f32];
            if is_position {
                conversion.position(value)
            } else {
                conversion.normal(value)
            }
        })
        .collect())
}

fn read_geometry_i32_array(
    node: NodeHandle<'_>,
    child_name: &str,
) -> Result<Vec<i32>, AssetRegistryError> {
    let Some(attr) = node
        .children_by_name(child_name)
        .next()
        .and_then(|node| node.attributes().get(0))
    else {
        return Ok(Vec::new());
    };
    if let Some(values) = attr.get_arr_i32() {
        return Ok(values.iter().copied().collect());
    }
    if let Some(values) = attr.get_arr_i64() {
        return Ok(values.iter().map(|value| *value as i32).collect());
    }
    Err(AssetRegistryError::Import(format!(
        "FBX {child_name} array must contain integer values"
    )))
}

struct ExtractedMaterial {
    object_id: ObjectId,
    extension: &'static str,
    type_name: &'static str,
    toml: String,
    dependencies: Vec<AssetId>,
}

struct EmbeddedTextureOutput {
    asset_id: AssetId,
    fragment: String,
    bytes: Vec<u8>,
}

fn extract_materials(
    ctx: &ImportContext,
    doc: &Document,
    settings: &FbxImportSettings,
) -> (Vec<ExtractedMaterial>, Vec<EmbeddedTextureOutput>) {
    let mut materials = doc
        .objects()
        .filter_map(|obj| match obj.get_typed() {
            TypedObjectHandle::Material(material) => Some((obj.object_id().raw(), material)),
            _ => None,
        })
        .collect::<Vec<_>>();
    materials.sort_by_key(|(id, _)| *id);
    let mut embedded_textures = Vec::new();
    let mut embedded_by_clip = HashMap::new();
    let materials = materials
        .into_iter()
        .map(|(_, material)| {
            material_to_output(
                ctx,
                material,
                settings,
                &mut embedded_by_clip,
                &mut embedded_textures,
            )
        })
        .collect();
    (materials, embedded_textures)
}

fn extract_referenced_texture_files(doc: &Document) -> Vec<String> {
    let mut references = Vec::new();
    for obj in doc.objects() {
        let TypedObjectHandle::Material(material) = obj.get_typed() else {
            continue;
        };
        for texture in material_texture_handles(material) {
            if let Some(reference) = texture
                .video_clip()
                .and_then(|clip| clip.relative_filename().ok())
                .map(normalize_texture_reference)
                .filter(|path| !path.trim().is_empty())
            {
                references.push(reference);
            }
        }
    }
    references.sort();
    references.dedup();
    references
}

fn collect_fbx_diagnostics(
    doc: &Document,
    settings: &FbxImportSettings,
) -> Result<Vec<String>, AssetRegistryError> {
    let mut diagnostics = Vec::new();
    for obj in doc.objects() {
        let TypedObjectHandle::Geometry(TypedGeometryHandle::Mesh(mesh)) = obj.get_typed() else {
            continue;
        };
        let name = mesh
            .name()
            .map(clean_object_name)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| format!("Geometry{}", mesh.object_id().raw()));
        let uv_layers = count_layer_elements(mesh, LayerElementKind::Uv)?;
        if uv_layers > 1 {
            diagnostics.push(format!(
                "mesh '{name}' has {uv_layers} UV sets; Acacia preserves all sets in the mesh asset and the default material pipeline samples UV0"
            ));
        }
        if count_layer_elements(mesh, LayerElementKind::Color)? > 0 {
            diagnostics.push(format!(
                "mesh '{name}' has vertex colors; Acacia preserves them in the mesh asset and default material shaders multiply them into the surface color"
            ));
        }
        if !settings.import_morphs && mesh.blendshapes().next().is_some() {
            diagnostics.push(format!(
                "mesh '{name}' has blend shapes but import_morphs is disabled"
            ));
        }
    }

    for reference in extract_referenced_texture_files(doc) {
        if !is_supported_texture_reference(&reference) {
            diagnostics.push(format!(
                "texture reference '{reference}' uses an extension outside the built-in image importer set"
            ));
        }
    }
    diagnostics.sort();
    diagnostics.dedup();
    Ok(diagnostics)
}

#[derive(Clone, Copy)]
enum LayerElementKind {
    Uv,
    Color,
}

fn count_layer_elements(
    mesh: fbxcel_dom::v7400::object::geometry::MeshHandle<'_>,
    kind: LayerElementKind,
) -> Result<usize, AssetRegistryError> {
    let mut count = 0;
    for layer in mesh.layers() {
        for entry in layer.layer_element_entries() {
            let typed = entry
                .typed_layer_element()
                .map_err(|e| AssetRegistryError::Import(format!("FBX layer element error: {e}")))?;
            match (kind, typed) {
                (LayerElementKind::Uv, TypedLayerElementHandle::Uv(_)) => count += 1,
                (LayerElementKind::Color, TypedLayerElementHandle::Color(_)) => count += 1,
                _ => {}
            }
        }
    }
    Ok(count)
}

fn is_supported_texture_reference(reference: &str) -> bool {
    matches!(
        Path::new(reference)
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

fn material_to_output(
    ctx: &ImportContext,
    material: MaterialHandle<'_>,
    settings: &FbxImportSettings,
    embedded_by_clip: &mut HashMap<ObjectId, AssetId>,
    embedded_textures: &mut Vec<EmbeddedTextureOutput>,
) -> ExtractedMaterial {
    let material_name = material.name().map(clean_object_name).unwrap_or_default();
    let material_settings = settings.material_settings(&material_name);
    let props = material.properties();
    let mut base_color = props
        .diffuse_color_or_default()
        .map(|color| [color.r as f32, color.g as f32, color.b as f32, 1.0])
        .unwrap_or([0.8, 0.8, 0.8, 1.0]);
    base_color[3] =
        (1.0 - props.transparency_factor_or_default().unwrap_or(0.0)).clamp(0.0, 1.0) as f32;
    if let Some(override_color) = material_settings.and_then(|value| value.base_color) {
        base_color = override_color;
    }
    let default_alpha_mode = if base_color[3] < 0.999 {
        "blend"
    } else {
        "opaque"
    };
    let alpha_mode = material_settings
        .and_then(|value| value.alpha_mode.as_deref())
        .unwrap_or(default_alpha_mode);
    let tiling = material_settings
        .and_then(|value| value.tiling)
        .unwrap_or([1.0, 1.0]);
    let offset = material_settings
        .and_then(|value| value.offset)
        .unwrap_or([0.0, 0.0]);
    let mut out = match settings.material_pipeline {
        FbxMaterialPipeline::Pbr => {
            let emissive = props
                .emissive_color_or_default()
                .map(|color| [color.r as f32, color.g as f32, color.b as f32])
                .unwrap_or([0.0, 0.0, 0.0]);
            let emissive_color = material_settings
                .and_then(|value| value.emissive_color)
                .unwrap_or(emissive);
            let emissive_strength = material_settings
                .and_then(|value| value.emissive_strength)
                .unwrap_or_else(|| {
                    props.emissive_factor_or_default().unwrap_or(1.0).max(0.0) as f32
                });
            let reflection_factor = material_settings
                .and_then(|value| value.metallic)
                .unwrap_or_else(|| {
                    props
                        .reflection_factor_or_default()
                        .unwrap_or(0.0)
                        .clamp(0.0, 1.0) as f32
                });
            let shininess = props.shininess_or_default().unwrap_or(20.0).max(0.0) as f32;
            let roughness = material_settings
                .and_then(|value| value.roughness)
                .unwrap_or_else(|| (2.0 / (shininess + 2.0)).sqrt().clamp(0.04, 1.0));
            format!(
                concat!(
                    "base_color = [{:.6}, {:.6}, {:.6}, {:.6}]\n",
                    "metallic = {:.6}\n",
                    "roughness = {:.6}\n",
                    "emissive_color = [{:.6}, {:.6}, {:.6}]\n",
                    "emissive_strength = {:.6}\n",
                    "alpha_mode = \"{}\"\n",
                    "tiling = [{:.6}, {:.6}]\n",
                    "offset = [{:.6}, {:.6}]\n"
                ),
                base_color[0],
                base_color[1],
                base_color[2],
                base_color[3],
                reflection_factor,
                roughness,
                emissive_color[0],
                emissive_color[1],
                emissive_color[2],
                emissive_strength,
                alpha_mode,
                tiling[0],
                tiling[1],
                offset[0],
                offset[1]
            )
        }
        FbxMaterialPipeline::Unlit => format!(
            concat!(
                "base_color = [{:.6}, {:.6}, {:.6}, {:.6}]\n",
                "alpha_mode = \"{}\"\n",
                "tiling = [{:.6}, {:.6}]\n",
                "offset = [{:.6}, {:.6}]\n"
            ),
            base_color[0],
            base_color[1],
            base_color[2],
            base_color[3],
            alpha_mode,
            tiling[0],
            tiling[1],
            offset[0],
            offset[1]
        ),
        FbxMaterialPipeline::Stylized => {
            let shade_color = material_settings
                .and_then(|value| value.shade_color)
                .unwrap_or([0.72, 0.68, 0.82, 1.0]);
            let rim_color = material_settings
                .and_then(|value| value.rim_color)
                .unwrap_or([0.85, 0.78, 1.0, 1.0]);
            let outline_color = material_settings
                .and_then(|value| value.outline_color)
                .unwrap_or([0.025, 0.023, 0.032, 1.0]);
            let shadow_strength = material_settings
                .and_then(|value| value.shadow_strength)
                .unwrap_or(0.45);
            let shadow_threshold = material_settings
                .and_then(|value| value.shadow_threshold)
                .unwrap_or(0.55);
            let shadow_softness = material_settings
                .and_then(|value| value.shadow_softness)
                .unwrap_or(0.08);
            let matcap_strength = material_settings
                .and_then(|value| value.matcap_strength)
                .unwrap_or(0.0);
            let rim_strength = material_settings
                .and_then(|value| value.rim_strength)
                .unwrap_or(0.08);
            let rim_width = material_settings
                .and_then(|value| value.rim_width)
                .unwrap_or(1.8);
            let outline_width = material_settings
                .and_then(|value| value.outline_width)
                .unwrap_or(0.0);
            let double_sided = material_settings
                .and_then(|value| value.double_sided)
                .unwrap_or(true);
            format!(
                concat!(
                    "base_color = [{:.6}, {:.6}, {:.6}, {:.6}]\n",
                    "shade_color = [{:.6}, {:.6}, {:.6}, {:.6}]\n",
                    "rim_color = [{:.6}, {:.6}, {:.6}, {:.6}]\n",
                    "outline_color = [{:.6}, {:.6}, {:.6}, {:.6}]\n",
                    "alpha_mode = \"{}\"\n",
                    "tiling = [{:.6}, {:.6}]\n",
                    "offset = [{:.6}, {:.6}]\n",
                    "shadow_strength = {:.6}\n",
                    "shadow_threshold = {:.6}\n",
                    "shadow_softness = {:.6}\n",
                    "matcap_strength = {:.6}\n",
                    "rim_strength = {:.6}\n",
                    "rim_width = {:.6}\n",
                    "outline_width = {:.6}\n",
                    "double_sided = {}\n"
                ),
                base_color[0],
                base_color[1],
                base_color[2],
                base_color[3],
                shade_color[0],
                shade_color[1],
                shade_color[2],
                shade_color[3],
                rim_color[0],
                rim_color[1],
                rim_color[2],
                rim_color[3],
                outline_color[0],
                outline_color[1],
                outline_color[2],
                outline_color[3],
                alpha_mode,
                tiling[0],
                tiling[1],
                offset[0],
                offset[1],
                shadow_strength,
                shadow_threshold,
                shadow_softness,
                matcap_strength,
                rim_strength,
                rim_width,
                outline_width,
                double_sided
            )
        }
    };
    let mut dependencies = Vec::new();
    let mut bound = BoundMaterialTextureFields::default();
    if let Some(sidecar) = material_settings {
        push_configured_material_texture(
            &mut out,
            &mut dependencies,
            &mut bound.albedo,
            "albedo_texture",
            sidecar.albedo_texture,
        );
        if settings.material_pipeline == FbxMaterialPipeline::Pbr {
            push_configured_material_texture(
                &mut out,
                &mut dependencies,
                &mut bound.normal,
                "normal_texture",
                sidecar.normal_texture,
            );
            push_configured_material_texture(
                &mut out,
                &mut dependencies,
                &mut bound.metallic_roughness,
                "metallic_roughness_texture",
                sidecar.metallic_roughness_texture,
            );
            push_configured_material_texture(
                &mut out,
                &mut dependencies,
                &mut bound.occlusion,
                "occlusion_texture",
                sidecar.occlusion_texture,
            );
            push_configured_material_texture(
                &mut out,
                &mut dependencies,
                &mut bound.emissive,
                "emissive_texture",
                sidecar.emissive_texture,
            );
        }
        if settings.material_pipeline == FbxMaterialPipeline::Stylized {
            push_configured_material_texture(
                &mut out,
                &mut dependencies,
                &mut bound.normal,
                "normal_texture",
                sidecar.normal_texture,
            );
            push_configured_material_texture(
                &mut out,
                &mut dependencies,
                &mut bound.shade,
                "shade_texture",
                sidecar.shade_texture,
            );
            push_configured_material_texture(
                &mut out,
                &mut dependencies,
                &mut bound.shade_mask,
                "shade_mask_texture",
                sidecar.shade_mask_texture,
            );
            push_configured_material_texture(
                &mut out,
                &mut dependencies,
                &mut bound.matcap,
                "matcap_texture",
                sidecar.matcap_texture,
            );
            push_configured_material_texture(
                &mut out,
                &mut dependencies,
                &mut bound.matcap_mask,
                "matcap_mask_texture",
                sidecar.matcap_mask_texture,
            );
        }
        if settings.material_pipeline == FbxMaterialPipeline::Pbr {
            push_configured_material_texture(
                &mut out,
                &mut dependencies,
                &mut bound.alpha,
                "alpha_texture",
                sidecar.alpha_texture,
            );
        }
    }
    if !bound.albedo {
        push_material_texture_binding(
            ctx,
            settings,
            &mut out,
            &mut dependencies,
            embedded_by_clip,
            embedded_textures,
            material.diffuse_texture(),
            "albedo_texture",
            "albedo_source",
        );
    }
    if settings.material_pipeline == FbxMaterialPipeline::Pbr && !bound.alpha {
        push_material_texture_binding(
            ctx,
            settings,
            &mut out,
            &mut dependencies,
            embedded_by_clip,
            embedded_textures,
            material.transparent_texture(),
            "alpha_texture",
            "alpha_source",
        );
    }
    if settings.material_pipeline == FbxMaterialPipeline::Pbr && !bound.normal {
        push_material_texture_binding(
            ctx,
            settings,
            &mut out,
            &mut dependencies,
            embedded_by_clip,
            embedded_textures,
            material.normal_map_texture(),
            "normal_texture",
            "normal_source",
        );
    }
    if settings.material_pipeline == FbxMaterialPipeline::Stylized && !bound.normal {
        push_material_texture_binding(
            ctx,
            settings,
            &mut out,
            &mut dependencies,
            embedded_by_clip,
            embedded_textures,
            material.normal_map_texture(),
            "normal_texture",
            "normal_source",
        );
    }
    if settings.material_pipeline == FbxMaterialPipeline::Pbr && !bound.emissive {
        push_material_texture_binding(
            ctx,
            settings,
            &mut out,
            &mut dependencies,
            embedded_by_clip,
            embedded_textures,
            material.emissive_texture(),
            "emissive_texture",
            "emissive_source",
        );
    }
    dependencies.sort_by_key(|asset_id| asset_id.to_string());
    dependencies.dedup();
    // Material files use the unified `.acaciadata` envelope; the variant
    // is encoded in a `type = "..."` header so JSImportGenerator-style
    // type dispatch can pick the right loader (see
    // acacia_loader::server::catalog_type_aliases).
    let (header_type, type_name) = match settings.material_pipeline {
        FbxMaterialPipeline::Pbr => ("acacia.material.pbr", "PbrMaterial"),
        FbxMaterialPipeline::Unlit => ("acacia.material.unlit", "Material"),
        FbxMaterialPipeline::Stylized => ("acacia.material.stylized", "StylizedMaterial"),
    };
    let mut envelope = String::with_capacity(out.len() + 32);
    envelope.push_str("type = \"");
    envelope.push_str(header_type);
    envelope.push_str("\"\n\n");
    envelope.push_str(&out);
    ExtractedMaterial {
        object_id: material.object_id(),
        extension: "acaciadata",
        type_name,
        toml: envelope,
        dependencies,
    }
}

#[derive(Default)]
struct BoundMaterialTextureFields {
    albedo: bool,
    normal: bool,
    shade: bool,
    shade_mask: bool,
    matcap: bool,
    matcap_mask: bool,
    metallic_roughness: bool,
    occlusion: bool,
    emissive: bool,
    alpha: bool,
}

fn push_configured_material_texture(
    out: &mut String,
    dependencies: &mut Vec<AssetId>,
    bound: &mut bool,
    field: &str,
    asset_id: Option<AssetId>,
) {
    let Some(asset_id) = asset_id else {
        return;
    };
    dependencies.push(asset_id);
    out.push_str(&format!("{field} = \"{asset_id}\"\n"));
    *bound = true;
}

fn material_texture_handles(material: MaterialHandle<'_>) -> Vec<TextureHandle<'_>> {
    [
        material.diffuse_texture(),
        material.transparent_texture(),
        material.normal_map_texture(),
        material.specular_texture(),
        material.emissive_texture(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[allow(clippy::too_many_arguments)]
fn push_material_texture_binding(
    ctx: &ImportContext,
    settings: &FbxImportSettings,
    out: &mut String,
    dependencies: &mut Vec<AssetId>,
    embedded_by_clip: &mut HashMap<ObjectId, AssetId>,
    embedded_textures: &mut Vec<EmbeddedTextureOutput>,
    texture: Option<TextureHandle<'_>>,
    field: &str,
    source_field: &str,
) {
    let Some(texture) = texture else {
        return;
    };
    let Some(clip) = texture.video_clip() else {
        return;
    };

    let reference = clip
        .relative_filename()
        .ok()
        .map(normalize_texture_reference)
        .unwrap_or_default();
    if let Some(asset_id) = settings.texture_asset_id(&reference) {
        dependencies.push(asset_id);
        out.push_str(&format!("{field} = \"{asset_id}\"\n"));
    } else if let Some(bytes) = clip.content() {
        let asset_id = *embedded_by_clip.entry(clip.object_id()).or_insert_with(|| {
            let index = embedded_textures.len();
            let extension = embedded_texture_extension(&reference, bytes);
            let fragment = format!("texture/{index}.{extension}");
            let asset_id = ctx.subasset_id(&fragment);
            embedded_textures.push(EmbeddedTextureOutput {
                asset_id,
                fragment,
                bytes: bytes.to_vec(),
            });
            asset_id
        });
        dependencies.push(asset_id);
        out.push_str(&format!("{field} = \"{asset_id}\"\n"));
    } else if !reference.is_empty() {
        out.push_str(&format!("{source_field} = \"{reference}\"\n"));
    }
}

fn normalize_texture_reference(reference: &str) -> String {
    reference.trim().replace('\\', "/")
}

fn normalize_material_key(name: &str) -> String {
    name.chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect()
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let mut chars = needle.chars();
    let Some(mut current) = chars.next() else {
        return false;
    };
    for ch in haystack.chars() {
        if ch == current {
            if let Some(next) = chars.next() {
                current = next;
            } else {
                return true;
            }
        }
    }
    false
}

fn embedded_texture_extension(reference: &str, bytes: &[u8]) -> &'static str {
    match Path::new(reference)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => return "png",
        Some("jpg" | "jpeg") => return "jpg",
        Some("tga") => return "tga",
        Some("bmp") => return "bmp",
        Some("gif") => return "gif",
        Some("webp") => return "webp",
        Some("tif" | "tiff") => return "tiff",
        _ => {}
    }

    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        "jpg"
    } else if bytes.starts_with(b"BM") {
        "bmp"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        "webp"
    } else {
        "png"
    }
}

#[derive(Clone)]
struct ExtractedModelNode {
    object_id: ObjectId,
    parent_id: Option<ObjectId>,
    name: String,
    transform: Transform3DData,
    geometry_id: Option<ObjectId>,
    camera: Option<ExtractedCamera>,
    light: Option<ExtractedLight>,
}

#[derive(Clone)]
struct ExtractedCamera {
    projection_type: &'static str,
    fov: f32,
    near: f32,
    far: f32,
}

#[derive(Clone)]
enum ExtractedLight {
    Directional {
        color: Vec3,
        intensity: f32,
    },
    Point {
        color: Vec3,
        intensity: f32,
        range: f32,
    },
    Spot {
        color: Vec3,
        intensity: f32,
        range: f32,
        inner_angle: f32,
        outer_angle: f32,
    },
}

fn generate_node_asset(
    ctx: &ImportContext,
    source: &Path,
    conversion: CoordinateConversion,
    doc: &Document,
    mesh_assets_by_geometry: &HashMap<ObjectId, Vec<MeshAssetBinding>>,
    material_assets_by_object: &HashMap<ObjectId, AssetId>,
    skin_assets_by_mesh: &HashMap<AssetId, AssetId>,
    morph_assets_by_mesh: &HashMap<AssetId, AssetId>,
    animation_binding: Option<AnimationNodeBinding>,
) -> Result<Option<Vec<u8>>, AssetRegistryError> {
    let mut model_nodes = extract_model_nodes(doc, conversion);
    if mesh_assets_by_geometry.is_empty()
        && model_nodes
            .iter()
            .all(|node| node.geometry_id.is_none() && node.camera.is_none() && node.light.is_none())
    {
        return Ok(None);
    }

    let material_by_geometry = first_material_by_geometry(doc);
    let default_material = material_assets_by_object
        .iter()
        .min_by_key(|(object_id, _)| object_id.raw())
        .map(|(_, asset_id)| *asset_id);
    let source_name = source
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("Model");
    let root_id = stable_node_uuid(ctx.asset_id, "root");
    let mut nodes = vec![NodeData {
        id: root_id,
        name: source_name.to_string(),
        order: 0,
        parent: None,
        dimension: None,
        transform_3d: Some(Transform3DData::default()),
        transform_2d: None,
        components: toml::Table::new(),
        scripts: toml::Table::new(),
        instance: None,
        overrides: None,
    }];

    model_nodes.sort_by_key(|node| node.object_id.raw());
    let model_id_set = model_nodes
        .iter()
        .map(|node| node.object_id)
        .collect::<std::collections::HashSet<_>>();
    let mut covered_geometries = std::collections::HashSet::new();

    for (order, model) in model_nodes.iter().enumerate() {
        let parent = model
            .parent_id
            .filter(|parent| model_id_set.contains(parent))
            .map(|parent| stable_node_uuid(ctx.asset_id, &format!("model/{}", parent.raw())))
            .unwrap_or(root_id);
        let mut node = NodeData {
            id: stable_node_uuid(ctx.asset_id, &format!("model/{}", model.object_id.raw())),
            name: model.name.clone(),
            order: order as i32,
            parent: Some(parent),
            dimension: None,
            transform_3d: Some(model.transform.clone()),
            transform_2d: None,
            components: toml::Table::new(),
            scripts: toml::Table::new(),
            instance: None,
            overrides: None,
        };
        if let Some(geometry_id) = model.geometry_id {
            if let Some(bindings) = mesh_assets_by_geometry.get(&geometry_id) {
                covered_geometries.insert(geometry_id);
                if let [binding] = bindings.as_slice() {
                    add_render_components(
                        &mut node.components,
                        binding.asset_id,
                        binding_material_id(
                            *binding,
                            geometry_id,
                            &material_by_geometry,
                            material_assets_by_object,
                            default_material,
                        ),
                        skin_assets_by_mesh.get(&binding.asset_id).copied(),
                        morph_assets_by_mesh.get(&binding.asset_id).copied(),
                        animation_binding,
                    )?;
                }
            }
        }
        if let Some(camera) = &model.camera {
            add_camera_component(&mut node.components, camera)?;
        }
        if let Some(light) = &model.light {
            add_light_component(&mut node.components, light)?;
        }
        let node_id = node.id;
        nodes.push(node);

        if let Some(geometry_id) = model.geometry_id {
            if let Some(bindings) = mesh_assets_by_geometry.get(&geometry_id) {
                if bindings.len() > 1 {
                    for (binding_index, binding) in bindings.iter().enumerate() {
                        let mut child = NodeData {
                            id: stable_node_uuid(
                                ctx.asset_id,
                                &format!("model/{}/submesh/{binding_index}", model.object_id.raw()),
                            ),
                            name: format!("{} Material {}", model.name, binding_index),
                            order: binding_index as i32,
                            parent: Some(node_id),
                            dimension: None,
                            transform_3d: Some(Transform3DData::default()),
                            transform_2d: None,
                            components: toml::Table::new(),
                            scripts: toml::Table::new(),
                            instance: None,
                            overrides: None,
                        };
                        add_render_components(
                            &mut child.components,
                            binding.asset_id,
                            binding_material_id(
                                *binding,
                                geometry_id,
                                &material_by_geometry,
                                material_assets_by_object,
                                default_material,
                            ),
                            skin_assets_by_mesh.get(&binding.asset_id).copied(),
                            morph_assets_by_mesh.get(&binding.asset_id).copied(),
                            animation_binding,
                        )?;
                        nodes.push(child);
                    }
                }
            }
        }
    }

    let mut uncovered = mesh_assets_by_geometry
        .iter()
        .filter(|(geometry_id, _)| !covered_geometries.contains(geometry_id))
        .collect::<Vec<_>>();
    uncovered.sort_by_key(|(geometry_id, _)| geometry_id.raw());
    for (index, (geometry_id, bindings)) in uncovered.into_iter().enumerate() {
        for (binding_index, binding) in bindings.iter().enumerate() {
            let mut node = NodeData {
                id: stable_node_uuid(
                    ctx.asset_id,
                    &format!("geometry/{}/submesh/{binding_index}", geometry_id.raw()),
                ),
                name: if bindings.len() == 1 {
                    format!("Mesh{}", index)
                } else {
                    format!("Mesh{} Material {}", index, binding_index)
                },
                order: (model_nodes.len() + index + binding_index) as i32,
                parent: Some(root_id),
                dimension: None,
                transform_3d: Some(Transform3DData::default()),
                transform_2d: None,
                components: toml::Table::new(),
                scripts: toml::Table::new(),
                instance: None,
                overrides: None,
            };
            add_render_components(
                &mut node.components,
                binding.asset_id,
                binding_material_id(
                    *binding,
                    *geometry_id,
                    &material_by_geometry,
                    material_assets_by_object,
                    default_material,
                ),
                skin_assets_by_mesh.get(&binding.asset_id).copied(),
                morph_assets_by_mesh.get(&binding.asset_id).copied(),
                animation_binding,
            )?;
            nodes.push(node);
        }
    }

    let file = NodeFile {
        header: NodeHeader {
            id: stable_node_uuid(ctx.asset_id, "file"),
            name: source_name.to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes,
    };
    let text = toml::to_string_pretty(&file)
        .map_err(|err| AssetRegistryError::Import(format!("node serialization failed: {err}")))?;
    Ok(Some(text.into_bytes()))
}

fn binding_material_id(
    binding: MeshAssetBinding,
    geometry_id: ObjectId,
    material_by_geometry: &HashMap<ObjectId, ObjectId>,
    material_assets_by_object: &HashMap<ObjectId, AssetId>,
    default_material: Option<AssetId>,
) -> Option<AssetId> {
    binding
        .material_object_id
        .and_then(|material_object| material_assets_by_object.get(&material_object).copied())
        .or_else(|| {
            material_by_geometry
                .get(&geometry_id)
                .and_then(|material_object| material_assets_by_object.get(material_object))
                .copied()
        })
        .or(default_material)
}

fn node_dependencies(bytes: &[u8]) -> Result<Vec<AssetId>, AssetRegistryError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|err| AssetRegistryError::Import(format!("node utf8 error: {err}")))?;
    let file: NodeFile = toml::from_str(text)
        .map_err(|err| AssetRegistryError::Import(format!("node dependency scan failed: {err}")))?;
    let mut dependencies = Vec::new();
    for node in file.nodes {
        collect_asset_ids_from_table(&node.components, &mut dependencies);
    }
    dependencies.sort_by_key(|asset_id| asset_id.to_string());
    dependencies.dedup();
    Ok(dependencies)
}

fn collect_asset_ids_from_table(table: &toml::Table, dependencies: &mut Vec<AssetId>) {
    for value in table.values() {
        collect_asset_ids_from_value(value, dependencies);
    }
}

fn collect_asset_ids_from_value(value: &toml::Value, dependencies: &mut Vec<AssetId>) {
    match value {
        toml::Value::String(value) => {
            if let Ok(asset_id) = value.parse::<AssetId>() {
                if asset_id != AssetId::NIL {
                    dependencies.push(asset_id);
                }
            }
        }
        toml::Value::Array(values) => {
            for value in values {
                collect_asset_ids_from_value(value, dependencies);
            }
        }
        toml::Value::Table(table) => collect_asset_ids_from_table(table, dependencies),
        _ => {}
    }
}

fn extract_model_nodes(
    doc: &Document,
    conversion: CoordinateConversion,
) -> Vec<ExtractedModelNode> {
    doc.objects()
        .filter_map(|obj| {
            let typed = obj.get_typed();
            let geometry_id = match typed {
                TypedObjectHandle::Model(TypedModelHandle::Mesh(mesh)) => {
                    mesh.geometry().ok().map(|geometry| geometry.object_id())
                }
                TypedObjectHandle::Model(_) => None,
                _ => return None,
            };
            let camera = match typed {
                TypedObjectHandle::Model(TypedModelHandle::Camera(_)) => {
                    extract_camera_component(obj)
                }
                _ => None,
            };
            let light = match typed {
                TypedObjectHandle::Model(TypedModelHandle::Light(_)) => {
                    extract_light_component(obj)
                }
                _ => None,
            };
            let props = obj.properties_by_native_typename("FbxNode");
            Some(ExtractedModelNode {
                object_id: obj.object_id(),
                parent_id: parent_model_id(obj),
                name: obj
                    .name()
                    .map(clean_object_name)
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| format!("Node{}", obj.object_id().raw())),
                transform: transform_data(read_transform_properties(&props, conversion)),
                geometry_id,
                camera,
                light,
            })
        })
        .collect()
}

fn parent_model_id(obj: ObjectHandle<'_>) -> Option<ObjectId> {
    obj.destination_objects()
        .filter(|connection| connection.label().is_none())
        .filter_map(|connection| connection.object_handle())
        .find_map(|parent| match parent.get_typed() {
            TypedObjectHandle::Model(_) => Some(parent.object_id()),
            _ => None,
        })
}

fn extract_camera_component(model: ObjectHandle<'_>) -> Option<ExtractedCamera> {
    let props = camera_attribute_properties(model);
    let fov = read_f32_property_any(&props, &["FieldOfView", "FOV"], 60.0).clamp(1.0, 179.0);
    let near = read_f32_property_any(&props, &["NearPlane"], 0.1).max(0.001);
    let far = read_f32_property_any(&props, &["FarPlane"], 1000.0).max(near + 0.001);
    let projection = read_i32_property_any(&props, &["ProjectionType"], 0);
    Some(ExtractedCamera {
        projection_type: if projection == 1 {
            "Orthographic"
        } else {
            "Perspective"
        },
        fov,
        near,
        far,
    })
}

fn camera_attribute_properties(model: ObjectHandle<'_>) -> ObjectProperties<'_> {
    for connection in model
        .source_objects()
        .filter(|connection| connection.label().is_none())
    {
        let Some(object) = connection.object_handle() else {
            continue;
        };
        if matches!(
            object.get_typed(),
            TypedObjectHandle::NodeAttribute(TypedNodeAttributeHandle::Camera(_))
        ) {
            return object.properties_by_native_typename("FbxCamera");
        }
    }
    model.properties_by_native_typename("FbxCamera")
}

fn extract_light_component(model: ObjectHandle<'_>) -> Option<ExtractedLight> {
    let props = light_attribute_properties(model);
    let color = read_vec3_property(&props, "Color", Vec3::ONE);
    let intensity_percent = read_f32_property_any(&props, &["Intensity"], 100.0).max(0.0);
    let light_type = read_i32_property_any(&props, &["LightType"], 0);
    let range =
        read_f32_property_any(&props, &["FarAttenuationEnd", "DecayStart"], 20.0).max(0.001);
    match light_type {
        1 => Some(ExtractedLight::Directional {
            color,
            intensity: intensity_percent / 100.0,
        }),
        2 => {
            let outer_angle = read_f32_property_any(&props, &["OuterAngle", "Cone angle"], 30.0)
                .clamp(0.1, 179.0)
                .to_radians();
            let inner_angle = read_f32_property_any(&props, &["InnerAngle", "HotSpot"], 15.0)
                .clamp(0.0, outer_angle.to_degrees())
                .to_radians();
            Some(ExtractedLight::Spot {
                color,
                intensity: intensity_percent / 100.0 * 800.0,
                range,
                inner_angle,
                outer_angle,
            })
        }
        _ => Some(ExtractedLight::Point {
            color,
            intensity: intensity_percent / 100.0 * 800.0,
            range,
        }),
    }
}

fn light_attribute_properties(model: ObjectHandle<'_>) -> ObjectProperties<'_> {
    for connection in model
        .source_objects()
        .filter(|connection| connection.label().is_none())
    {
        let Some(object) = connection.object_handle() else {
            continue;
        };
        if matches!(
            object.get_typed(),
            TypedObjectHandle::NodeAttribute(TypedNodeAttributeHandle::Light(_))
        ) {
            return object.properties_by_native_typename("FbxLight");
        }
    }
    model.properties_by_native_typename("FbxLight")
}

fn material_slots_by_geometry(doc: &Document) -> HashMap<ObjectId, Vec<ObjectId>> {
    let mut out = HashMap::new();
    for obj in doc.objects() {
        let TypedObjectHandle::Model(TypedModelHandle::Mesh(mesh)) = obj.get_typed() else {
            continue;
        };
        let Some(geometry_id) = mesh.geometry().ok().map(|geometry| geometry.object_id()) else {
            continue;
        };
        let materials = mesh
            .materials()
            .map(|material| material.object_id())
            .collect::<Vec<_>>();
        if !materials.is_empty() {
            out.entry(geometry_id).or_insert(materials);
        }
    }
    out
}

fn first_material_by_geometry(doc: &Document) -> HashMap<ObjectId, ObjectId> {
    material_slots_by_geometry(doc)
        .into_iter()
        .filter_map(|(geometry, materials)| {
            materials
                .first()
                .copied()
                .map(|material| (geometry, material))
        })
        .collect()
}

fn add_render_components(
    components: &mut toml::Table,
    mesh_id: AssetId,
    material_id: Option<AssetId>,
    skin_id: Option<AssetId>,
    morph_id: Option<AssetId>,
    animation_binding: Option<AnimationNodeBinding>,
) -> Result<(), AssetRegistryError> {
    let (mesh_component, mesh_payload) = stable_component_payload(
        "acacia.render3d.MeshFilter3D",
        &[("Mesh", toml::Value::String(mesh_id.to_string()))],
    )?;
    components.insert(mesh_component, mesh_payload);

    let material_id = material_id.unwrap_or(AssetId::NIL);
    let (renderer_component, renderer_payload) = stable_component_payload(
        "acacia.render3d.MeshRenderer3D",
        &[
            ("Material", toml::Value::String(material_id.to_string())),
            ("Enabled", toml::Value::Boolean(true)),
            ("SortLayer", toml::Value::Integer(0)),
            ("SortOrder", toml::Value::Integer(0)),
            ("CastsShadows", toml::Value::Boolean(true)),
        ],
    )?;
    components.insert(renderer_component, renderer_payload);

    if let (Some(skin_id), Some(animation)) = (skin_id, animation_binding) {
        add_animation_components(components, skin_id, animation)?;
    }
    if let Some(morph_id) = morph_id {
        let (morph_component, morph_payload) = stable_component_payload(
            "acacia.animation.MorphTargetRef",
            &[("Morphs", toml::Value::String(morph_id.to_string()))],
        )?;
        components.insert(morph_component, morph_payload);
        let (weights_component, weights_payload) =
            stable_component_payload("acacia.animation.MorphWeights", &[])?;
        components.insert(weights_component, weights_payload);
    }
    Ok(())
}

fn add_camera_component(
    components: &mut toml::Table,
    camera: &ExtractedCamera,
) -> Result<(), AssetRegistryError> {
    let (camera_component, camera_payload) = stable_component_payload(
        "acacia.render3d.Camera3D",
        &[
            (
                "ProjectionType",
                toml::Value::String(camera.projection_type.to_string()),
            ),
            ("Fov", toml::Value::Float(camera.fov as f64)),
            ("Near", toml::Value::Float(camera.near as f64)),
            ("Far", toml::Value::Float(camera.far as f64)),
            ("Enabled", toml::Value::Boolean(true)),
            ("Priority", toml::Value::Integer(0)),
            ("ClearMode", toml::Value::String("Skybox".to_string())),
            ("RenderType", toml::Value::String("Base".to_string())),
            ("ClearColorR", toml::Value::Float(0.0)),
            ("ClearColorG", toml::Value::Float(0.0)),
            ("ClearColorB", toml::Value::Float(0.0)),
            ("ClearColorA", toml::Value::Float(1.0)),
            ("ViewportX", toml::Value::Float(0.0)),
            ("ViewportY", toml::Value::Float(0.0)),
            ("ViewportWidth", toml::Value::Float(1.0)),
            ("ViewportHeight", toml::Value::Float(1.0)),
            ("CullingMask", toml::Value::Integer(u32::MAX as i64)),
            ("TargetTexture", toml::Value::Integer(0)),
        ],
    )?;
    components.insert(camera_component, camera_payload);
    Ok(())
}

fn add_light_component(
    components: &mut toml::Table,
    light: &ExtractedLight,
) -> Result<(), AssetRegistryError> {
    match light {
        ExtractedLight::Directional { color, intensity } => {
            let (component, payload) = stable_component_payload(
                "acacia.render3d.DirectionalLight3D",
                &[
                    ("color", vec3_value(*color)),
                    ("intensity", toml::Value::Float(*intensity as f64)),
                    ("enabled", toml::Value::Boolean(true)),
                ],
            )?;
            components.insert(component, payload);
        }
        ExtractedLight::Point {
            color,
            intensity,
            range,
        } => {
            let (component, payload) = stable_component_payload(
                "acacia.render3d.PointLight3D",
                &[
                    ("color", vec3_value(*color)),
                    ("intensity", toml::Value::Float(*intensity as f64)),
                    ("range", toml::Value::Float(*range as f64)),
                    ("enabled", toml::Value::Boolean(true)),
                ],
            )?;
            components.insert(component, payload);
        }
        ExtractedLight::Spot {
            color,
            intensity,
            range,
            inner_angle,
            outer_angle,
        } => {
            let (component, payload) = stable_component_payload(
                "acacia.render3d.SpotLight3D",
                &[
                    ("color", vec3_value(*color)),
                    ("intensity", toml::Value::Float(*intensity as f64)),
                    ("range", toml::Value::Float(*range as f64)),
                    ("inner_angle", toml::Value::Float(*inner_angle as f64)),
                    ("outer_angle", toml::Value::Float(*outer_angle as f64)),
                    ("enabled", toml::Value::Boolean(true)),
                ],
            )?;
            components.insert(component, payload);
        }
    }
    Ok(())
}

fn vec3_value(value: Vec3) -> toml::Value {
    toml::Value::Array(vec![
        toml::Value::Float(value.x as f64),
        toml::Value::Float(value.y as f64),
        toml::Value::Float(value.z as f64),
    ])
}

fn add_animation_components(
    components: &mut toml::Table,
    skin_id: AssetId,
    animation: AnimationNodeBinding,
) -> Result<(), AssetRegistryError> {
    let (skeleton_component, skeleton_payload) = stable_component_payload(
        "acacia.animation.SkeletonRef",
        &[(
            "Skeleton",
            toml::Value::String(animation.skeleton_id.to_string()),
        )],
    )?;
    components.insert(skeleton_component, skeleton_payload);

    let graph_id = animation.graph_id.unwrap_or(AssetId::NIL);
    let (animator_component, animator_payload) = stable_component_payload(
        "acacia.animation.Animator3D",
        &[
            ("Graph", toml::Value::String(graph_id.to_string())),
            ("Speed", toml::Value::Float(1.0)),
            ("Enabled", toml::Value::Boolean(true)),
            ("LodLevel", toml::Value::Integer(0)),
        ],
    )?;
    components.insert(animator_component, animator_payload);

    let bone_count = toml::Value::Integer(animation.bone_count as i64);
    let (pose_component, pose_payload) = stable_component_payload(
        "acacia.animation.PoseOutput",
        &[("BoneCount", bone_count.clone())],
    )?;
    components.insert(pose_component, pose_payload);

    let (skinning_component, skinning_payload) = stable_component_payload(
        "acacia.animation.SkinningData",
        &[("BoneCount", bone_count)],
    )?;
    components.insert(skinning_component, skinning_payload);

    let (skin_ref_component, skin_ref_payload) = stable_component_payload(
        "acacia.animation.SkinRef",
        &[("Skin", toml::Value::String(skin_id.to_string()))],
    )?;
    components.insert(skin_ref_component, skin_ref_payload);

    let (skinned_renderer_component, skinned_renderer_payload) =
        stable_component_payload("acacia.render3d.SkinnedMeshRenderer", &[])?;
    components.insert(skinned_renderer_component, skinned_renderer_payload);
    Ok(())
}

fn stable_component_payload(
    component_key: &str,
    fields: &[(&str, toml::Value)],
) -> Result<(String, toml::Value), AssetRegistryError> {
    let key = DescriptorKey::new(component_key)
        .map_err(|err| AssetRegistryError::Import(format!("invalid component key: {err}")))?;
    let mut encoded_fields = toml::Table::new();
    for (field_path, value) in fields {
        encoded_fields.insert(
            FieldId::from_component_field(&key, field_path).to_string(),
            value.clone(),
        );
    }
    let mut payload = toml::Table::new();
    payload.insert(
        acacia_node::file::COMPONENT_FIELDS_FIELD.to_string(),
        toml::Value::Table(encoded_fields),
    );
    Ok((key.descriptor_id().to_string(), toml::Value::Table(payload)))
}

fn transform_data(transform: BoneTransform) -> Transform3DData {
    Transform3DData {
        position: transform.translation.to_array(),
        rotation: transform.rotation.to_array(),
        scale: transform.scale.to_array(),
    }
}

fn stable_node_uuid(asset_id: AssetId, fragment: &str) -> Uuid {
    Uuid::new_v5(
        &Uuid::NAMESPACE_URL,
        format!("acacia://node/{asset_id}#{fragment}").as_bytes(),
    )
}

#[derive(Clone)]
struct ChannelCurve {
    times: Vec<f32>,
    values: Vec<f32>,
}

impl ChannelCurve {
    fn sample(&self, time: f32) -> f32 {
        if self.times.is_empty() {
            return 0.0;
        }
        if self.times.len() == 1 || time <= self.times[0] {
            return self.values[0];
        }
        for index in 0..self.times.len() - 1 {
            let start = self.times[index];
            let end = self.times[index + 1];
            if time <= end {
                let alpha = if end > start {
                    (time - start) / (end - start)
                } else {
                    0.0
                };
                return self.values[index] + (self.values[index + 1] - self.values[index]) * alpha;
            }
        }
        *self.values.last().unwrap_or(&0.0)
    }
}

#[derive(Default, Clone)]
struct PropertyCurves {
    x: Option<ChannelCurve>,
    y: Option<ChannelCurve>,
    z: Option<ChannelCurve>,
}

impl PropertyCurves {
    fn all_times(&self) -> Vec<f32> {
        let mut times = Vec::new();
        for channel in [&self.x, &self.y, &self.z].into_iter().flatten() {
            times.extend(channel.times.iter().copied());
        }
        times.sort_by(f32::total_cmp);
        times.dedup_by(|a, b| (*a - *b).abs() < 1e-5);
        times
    }

    fn sample_vec3(&self, time: f32, default: Vec3) -> Vec3 {
        Vec3::new(
            self.x
                .as_ref()
                .map_or(default.x, |curve| curve.sample(time)),
            self.y
                .as_ref()
                .map_or(default.y, |curve| curve.sample(time)),
            self.z
                .as_ref()
                .map_or(default.z, |curve| curve.sample(time)),
        )
    }
}

#[derive(Default, Clone)]
struct BoneCurves {
    translation: PropertyCurves,
    rotation: PropertyCurves,
    scale: PropertyCurves,
}

fn extract_animation_clips(
    doc: &Document,
    skeleton_id: acacia_core::AssetId,
    skeleton: &Skeleton,
    settings: &FbxImportSettings,
) -> Result<Vec<AnimationClip3D>, AssetRegistryError> {
    let bone_lookup = skeleton
        .bone_names
        .iter()
        .enumerate()
        .map(|(index, name)| (name.clone(), index as u16))
        .collect::<HashMap<_, _>>();
    let mut clips = Vec::new();
    let stacks = doc
        .objects()
        .filter(|obj| is_animation_object(*obj, "AnimStack"))
        .collect::<Vec<_>>();

    for stack in stacks {
        let mut curves_by_bone: HashMap<u16, BoneCurves> = HashMap::new();
        let mut morph_curves: HashMap<String, ChannelCurve> = HashMap::new();
        for layer in stack
            .source_objects()
            .filter_map(|conn| conn.object_handle())
            .filter(|obj| is_animation_object(*obj, "AnimLayer"))
        {
            for curve_node in layer
                .source_objects()
                .filter_map(|conn| conn.object_handle())
                .filter(|obj| is_animation_object(*obj, "AnimCurveNode"))
            {
                if let Some((bone_index, property)) =
                    animation_curve_node_target(curve_node, &bone_lookup)
                {
                    let curves = curves_by_bone.entry(bone_index).or_default();
                    let property_curves = match property.as_str() {
                        "Lcl Translation" => &mut curves.translation,
                        "Lcl Rotation" => &mut curves.rotation,
                        "Lcl Scaling" => &mut curves.scale,
                        _ => continue,
                    };
                    for connection in curve_node.source_objects() {
                        let Some(curve_obj) = connection.object_handle() else {
                            continue;
                        };
                        if !is_animation_object(curve_obj, "AnimCurve") {
                            continue;
                        }
                        let Some(curve) = read_channel_curve(curve_obj)? else {
                            continue;
                        };
                        match connection.label().unwrap_or("") {
                            "d|X" | "X" => property_curves.x = Some(curve),
                            "d|Y" | "Y" => property_curves.y = Some(curve),
                            "d|Z" | "Z" => property_curves.z = Some(curve),
                            _ => {}
                        }
                    }
                    continue;
                }

                let Some((target_name, property)) = animation_curve_node_morph_target(curve_node)
                else {
                    continue;
                };
                if !matches!(
                    property.as_str(),
                    "DeformPercent" | "d|DeformPercent" | "Weight" | "d|Weight"
                ) {
                    continue;
                }
                for connection in curve_node.source_objects() {
                    let Some(curve_obj) = connection.object_handle() else {
                        continue;
                    };
                    if !is_animation_object(curve_obj, "AnimCurve") {
                        continue;
                    }
                    let Some(curve) = read_channel_curve(curve_obj)? else {
                        continue;
                    };
                    morph_curves.insert(target_name.clone(), curve);
                    break;
                }
            }
        }

        if curves_by_bone.is_empty() && morph_curves.is_empty() {
            continue;
        }
        let clip_name = clean_object_name(stack.name().unwrap_or("Take"));
        let mut duration = 0.0_f32;
        let mut tracks = Vec::new();
        for (bone_index, curves) in curves_by_bone {
            let rest = skeleton
                .rest_pose
                .get(bone_index as usize)
                .copied()
                .unwrap_or(BoneTransform::IDENTITY);
            let mut times = curves.translation.all_times();
            times.extend(curves.rotation.all_times());
            times.extend(curves.scale.all_times());
            times.sort_by(f32::total_cmp);
            times.dedup_by(|a, b| (*a - *b).abs() < 1e-5);
            if times.is_empty() {
                continue;
            }
            duration = duration.max(*times.last().unwrap_or(&0.0));
            let translations = times
                .iter()
                .map(|time| Keyframe {
                    time: *time,
                    value: curves.translation.sample_vec3(*time, rest.translation),
                })
                .collect();
            let rotations = times
                .iter()
                .map(|time| Keyframe {
                    time: *time,
                    value: euler_degrees_to_quat(curves.rotation.sample_vec3(*time, Vec3::ZERO)),
                })
                .collect();
            let scales = times
                .iter()
                .map(|time| Keyframe {
                    time: *time,
                    value: curves.scale.sample_vec3(*time, rest.scale),
                })
                .collect();
            tracks.push(BoneTrack {
                bone_index,
                translations: AnimationCurve::new(translations, InterpolationMode::Linear),
                rotations: AnimationCurve::new(rotations, InterpolationMode::Linear),
                scales: AnimationCurve::new(scales, InterpolationMode::Linear),
            });
        }
        let mut morph_tracks = morph_curves
            .into_iter()
            .filter_map(|(target_name, curve)| {
                let keyframes = curve
                    .times
                    .iter()
                    .zip(curve.values.iter())
                    .filter_map(|(time, value)| {
                        let weight = *value * 0.01;
                        weight.is_finite().then_some(Keyframe {
                            time: *time,
                            value: weight,
                        })
                    })
                    .collect::<Vec<_>>();
                let last_time = keyframes.last().map(|key| key.time).unwrap_or(0.0);
                duration = duration.max(last_time);
                (!keyframes.is_empty()).then_some(MorphTrack {
                    target_name,
                    weights: AnimationCurve::new(keyframes, InterpolationMode::Linear),
                })
            })
            .collect::<Vec<_>>();
        morph_tracks.sort_by(|a, b| a.target_name.cmp(&b.target_name));
        if tracks.is_empty() && morph_tracks.is_empty() {
            continue;
        }
        tracks.sort_by_key(|track| track.bone_index);
        let mut clip = AnimationClip3D::new(skeleton_id, duration, settings.animation_sample_rate);
        clip.tracks = tracks;
        clip.morph_tracks = morph_tracks;
        clip.loop_mode = if settings.animation_loop {
            LoopMode::Loop
        } else {
            LoopMode::Once
        };
        let _ = clip_name;
        clips.push(clip);
    }

    Ok(clips)
}

fn is_animation_object(obj: ObjectHandle<'_>, class_name: &str) -> bool {
    obj.class() == class_name || obj.subclass() == class_name || obj.node().name() == class_name
}

fn animation_curve_node_target(
    curve_node: ObjectHandle<'_>,
    bone_lookup: &HashMap<String, u16>,
) -> Option<(u16, String)> {
    for connection in curve_node.destination_objects() {
        let Some(property) = connection.label() else {
            continue;
        };
        let object = connection.object_handle()?;
        let TypedObjectHandle::Model(TypedModelHandle::LimbNode(limb)) = object.get_typed() else {
            continue;
        };
        let name = clean_object_name(limb.name()?);
        let bone_index = *bone_lookup.get(&name)?;
        return Some((bone_index, property.to_string()));
    }
    None
}

fn animation_curve_node_morph_target(curve_node: ObjectHandle<'_>) -> Option<(String, String)> {
    for connection in curve_node.destination_objects() {
        let Some(property) = connection.label() else {
            continue;
        };
        let object = connection.object_handle()?;
        let TypedObjectHandle::SubDeformer(TypedSubDeformerHandle::BlendShapeChannel(channel)) =
            object.get_typed()
        else {
            continue;
        };
        return Some((morph_target_name(channel), property.to_string()));
    }
    None
}

fn morph_target_name(channel: BlendShapeChannelHandle<'_>) -> String {
    channel
        .shapes()
        .find_map(|shape| shape.name().map(clean_object_name))
        .filter(|name| !name.is_empty())
        .or_else(|| {
            channel
                .name()
                .map(clean_object_name)
                .filter(|name| !name.is_empty())
        })
        .unwrap_or_else(|| format!("Morph{}", channel.object_id().raw()))
}

fn read_channel_curve(curve: ObjectHandle<'_>) -> Result<Option<ChannelCurve>, AssetRegistryError> {
    let Some(times) = curve
        .node()
        .children_by_name("KeyTime")
        .next()
        .and_then(|node| node.attributes().get(0))
        .and_then(|attr| attr.get_arr_i64())
    else {
        return Ok(None);
    };
    let Some(values_attr) = curve
        .node()
        .children_by_name("KeyValueFloat")
        .next()
        .and_then(|node| node.attributes().get(0))
    else {
        return Ok(None);
    };
    let values = values_attr
        .get_arr_f32()
        .map(|values| values.iter().copied().collect::<Vec<_>>())
        .or_else(|| {
            values_attr
                .get_arr_f64()
                .map(|values| values.iter().map(|v| *v as f32).collect::<Vec<_>>())
        });
    let Some(values) = values else {
        return Ok(None);
    };
    let count = times.len().min(values.len());
    if count == 0 {
        return Ok(None);
    }
    let base = times[0];
    Ok(Some(ChannelCurve {
        times: times
            .iter()
            .take(count)
            .map(|time| ((*time - base) as f64 / 46_186_158_000.0) as f32)
            .collect(),
        values: values.into_iter().take(count).collect(),
    }))
}

fn clean_object_name(name: &str) -> String {
    name.split_once('\0')
        .map(|(name, _)| name)
        .unwrap_or(name)
        .trim()
        .to_string()
}

fn first_normal_layer(
    mesh: fbxcel_dom::v7400::object::geometry::MeshHandle<'_>,
) -> Result<Option<LayerElementNormalHandle<'_>>, AssetRegistryError> {
    for layer in mesh.layers() {
        for entry in layer.layer_element_entries() {
            let typed = entry
                .typed_layer_element()
                .map_err(|e| AssetRegistryError::Import(format!("FBX layer element error: {e}")))?;
            if let TypedLayerElementHandle::Normal(normal) = typed {
                return Ok(Some(normal));
            }
        }
    }
    Ok(None)
}

fn all_uv_layers(
    mesh: fbxcel_dom::v7400::object::geometry::MeshHandle<'_>,
) -> Result<Vec<LayerElementUvHandle<'_>>, AssetRegistryError> {
    let mut layers = Vec::new();
    for layer in mesh.layers() {
        for entry in layer.layer_element_entries() {
            let typed = entry
                .typed_layer_element()
                .map_err(|e| AssetRegistryError::Import(format!("FBX layer element error: {e}")))?;
            if let TypedLayerElementHandle::Uv(uv) = typed {
                layers.push(uv);
            }
        }
    }
    Ok(layers)
}

fn apply_uv_settings(mut uv: [f32; 2], settings: &FbxImportSettings) -> [f32; 2] {
    if settings.flip_uv_v {
        uv[1] = 1.0 - uv[1];
    }
    uv
}

fn first_color_layer(
    mesh: fbxcel_dom::v7400::object::geometry::MeshHandle<'_>,
) -> Result<Option<LayerElementColorHandle<'_>>, AssetRegistryError> {
    for layer in mesh.layers() {
        for entry in layer.layer_element_entries() {
            let typed = entry
                .typed_layer_element()
                .map_err(|e| AssetRegistryError::Import(format!("FBX layer element error: {e}")))?;
            if let TypedLayerElementHandle::Color(color) = typed {
                return Ok(Some(color));
            }
        }
    }
    Ok(None)
}

fn first_material_layer(
    mesh: fbxcel_dom::v7400::object::geometry::MeshHandle<'_>,
) -> Result<Option<LayerElementMaterialHandle<'_>>, AssetRegistryError> {
    for layer in mesh.layers() {
        for entry in layer.layer_element_entries() {
            let typed = entry
                .typed_layer_element()
                .map_err(|e| AssetRegistryError::Import(format!("FBX layer element error: {e}")))?;
            if let TypedLayerElementHandle::Material(material) = typed {
                return Ok(Some(material));
            }
        }
    }
    Ok(None)
}

fn generate_flat_normals(positions: &[[f32; 3]]) -> Vec<[f32; 3]> {
    let mut normals = vec![[0.0, 0.0, 1.0]; positions.len()];
    for tri in (0..positions.len()).step_by(3) {
        if tri + 2 >= positions.len() {
            break;
        }
        let a = glam::Vec3::from_array(positions[tri]);
        let b = glam::Vec3::from_array(positions[tri + 1]);
        let c = glam::Vec3::from_array(positions[tri + 2]);
        let normal = (b - a).cross(c - a).normalize_or_zero();
        let normal = if normal.length_squared() > 1e-8 {
            normal.to_array()
        } else {
            [0.0, 0.0, 1.0]
        };
        normals[tri] = normal;
        normals[tri + 1] = normal;
        normals[tri + 2] = normal;
    }
    normals
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct VertexKey {
    position: [u32; 3],
    normal: [u32; 3],
    uv_sets: Vec<[u32; 2]>,
    color: [u32; 4],
    control_point: u32,
}

fn deduplicate_vertices(
    expanded_positions: Vec<[f32; 3]>,
    expanded_normals: Vec<[f32; 3]>,
    expanded_uv_sets: Vec<Vec<[f32; 2]>>,
    expanded_colors: Vec<[f32; 4]>,
    expanded_control_points: Vec<u32>,
) -> DeduplicatedMeshBuffers {
    let has_normals = !expanded_normals.is_empty();
    let has_uvs = expanded_uv_sets
        .first()
        .map(|uvs| !uvs.is_empty())
        .unwrap_or(false);
    let has_colors = !expanded_colors.is_empty();
    let mut remap = HashMap::new();
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut uv_sets = vec![Vec::new(); expanded_uv_sets.len()];
    let mut colors = Vec::new();
    let mut control_points = Vec::new();
    let mut indices = Vec::with_capacity(expanded_positions.len());

    for (i, position) in expanded_positions.iter().copied().enumerate() {
        let normal = if has_normals {
            expanded_normals[i]
        } else {
            [0.0; 3]
        };
        let vertex_uv_sets = expanded_uv_sets
            .iter()
            .map(|set| set.get(i).copied().unwrap_or([0.0; 2]))
            .collect::<Vec<_>>();
        let uv = vertex_uv_sets.first().copied().unwrap_or([0.0; 2]);
        let color = if has_colors {
            expanded_colors[i]
        } else {
            [0.0; 4]
        };
        let key = VertexKey {
            position: f32x3_bits(position),
            normal: f32x3_bits(normal),
            uv_sets: vertex_uv_sets.iter().copied().map(f32x2_bits).collect(),
            color: f32x4_bits(color),
            control_point: expanded_control_points[i],
        };
        let index = match remap.get(&key) {
            Some(index) => *index,
            None => {
                let index = positions.len() as u32;
                positions.push(position);
                if has_normals {
                    normals.push(normal);
                }
                if has_uvs {
                    uvs.push(uv);
                }
                for (set_index, set) in expanded_uv_sets.iter().enumerate() {
                    if !set.is_empty() {
                        uv_sets[set_index].push(set.get(i).copied().unwrap_or([0.0; 2]));
                    }
                }
                if has_colors {
                    colors.push(color);
                }
                control_points.push(expanded_control_points[i]);
                remap.insert(key, index);
                index
            }
        };
        indices.push(index);
    }

    DeduplicatedMeshBuffers {
        positions,
        normals,
        uvs,
        uv_sets,
        colors,
        indices,
        control_points,
    }
}

fn f32x3_bits(value: [f32; 3]) -> [u32; 3] {
    [value[0].to_bits(), value[1].to_bits(), value[2].to_bits()]
}

fn f32x2_bits(value: [f32; 2]) -> [u32; 2] {
    [value[0].to_bits(), value[1].to_bits()]
}

fn f32x4_bits(value: [f32; 4]) -> [u32; 4] {
    [
        value[0].to_bits(),
        value[1].to_bits(),
        value[2].to_bits(),
        value[3].to_bits(),
    ]
}

/// Decode FBX polygon vertex indices and fan-triangulate n-gons.
///
/// FBX encodes polygon boundaries by negating the last index of each polygon:
/// the stored value is `-(index + 1)`. For example, triangle `[0, 1, 2]` is
/// stored as `[0, 1, -3]`.
#[cfg(test)]
fn triangulate_polygons(
    raw: &[i32],
    num_control_points: usize,
) -> Result<Vec<u32>, AssetRegistryError> {
    let mut result = Vec::new();
    let mut polygon: Vec<u32> = Vec::new();

    for &raw_idx in raw {
        let (cp_idx, is_last) = if raw_idx < 0 {
            ((-(raw_idx as i64) - 1) as u32, true)
        } else {
            (raw_idx as u32, false)
        };

        if cp_idx as usize >= num_control_points {
            return Err(AssetRegistryError::Import(format!(
                "vertex index {cp_idx} out of range (max {num_control_points})"
            )));
        }

        polygon.push(cp_idx);

        if is_last {
            // Fan triangulation: first vertex + consecutive pairs
            if polygon.len() >= 3 {
                for i in 1..polygon.len() - 1 {
                    result.push(polygon[0]);
                    result.push(polygon[i]);
                    result.push(polygon[i + 1]);
                }
            }
            polygon.clear();
        }
    }

    if !polygon.is_empty() {
        return Err(AssetRegistryError::Import(
            "unterminated polygon in FBX data".into(),
        ));
    }

    Ok(result)
}

fn compute_bounds(positions: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    if positions.is_empty() {
        return ([0.0; 3], [0.0; 3]);
    }
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for pos in positions {
        for i in 0..3 {
            min[i] = min[i].min(pos[i]);
            max[i] = max[i].max(pos[i]);
        }
    }
    (min, max)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;

    // -- Unit tests for triangulation logic --

    #[test]
    fn triangulate_single_triangle() {
        // Triangle [0, 1, 2] encoded as [0, 1, -3]
        let raw = [0i32, 1, -3];
        let result = triangulate_polygons(&raw, 3).unwrap();
        assert_eq!(result, vec![0, 1, 2]);
    }

    #[test]
    fn triangulate_quad() {
        // Quad [0, 1, 2, 3] encoded as [0, 1, 2, -4]
        let raw = [0i32, 1, 2, -4];
        let result = triangulate_polygons(&raw, 4).unwrap();
        assert_eq!(result, vec![0, 1, 2, 0, 2, 3]);
    }

    #[test]
    fn triangulate_multiple_polygons() {
        // Triangle [0,1,2] then quad [3,4,5,6]
        let raw = [0i32, 1, -3, 3, 4, 5, -7];
        let result = triangulate_polygons(&raw, 7).unwrap();
        assert_eq!(result, vec![0, 1, 2, 3, 4, 5, 3, 5, 6]);
    }

    #[test]
    fn triangulate_rejects_out_of_range() {
        let raw = [0i32, 1, -10]; // index 9 out of range for 3 control points
        assert!(triangulate_polygons(&raw, 3).is_err());
    }

    #[test]
    fn triangulate_rejects_unterminated() {
        let raw = [0i32, 1, 2]; // no negative sentinel
        assert!(triangulate_polygons(&raw, 3).is_err());
    }

    // -- Unit tests for bounds computation --

    #[test]
    fn bounds_empty() {
        let (min, max) = compute_bounds(&[]);
        assert_eq!(min, [0.0; 3]);
        assert_eq!(max, [0.0; 3]);
    }

    #[test]
    fn bounds_triangle() {
        let positions = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let (min, max) = compute_bounds(&positions);
        assert_eq!(min, [0.0, 0.0, 0.0]);
        assert_eq!(max, [1.0, 1.0, 0.0]);
    }

    #[test]
    fn coordinate_conversion_converts_full_transform_matrix() {
        let conversion = CoordinateConversion {
            up_axis: 2,
            unit_scale: 0.01,
        };
        let source = Mat4::from_translation(Vec3::new(100.0, 200.0, 300.0))
            * Mat4::from_rotation_z(90.0_f32.to_radians());
        let converted = conversion.transform_matrix(source);
        let (_scale, rotation, translation) = converted.to_scale_rotation_translation();

        assert!((translation - Vec3::new(1.0, 3.0, -2.0)).length() < 1e-5);
        assert!((rotation * Vec3::X - Vec3::NEG_Z).length() < 1e-5);
    }

    #[test]
    fn deduplicate_vertices_reuses_identical_attribute_sets() {
        let positions = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ];
        let normals = vec![[0.0, 0.0, 1.0]; 6];
        let uvs = vec![
            [0.0, 0.0],
            [1.0, 0.0],
            [1.0, 1.0],
            [0.0, 0.0],
            [1.0, 1.0],
            [0.0, 1.0],
        ];

        let control_points = vec![0, 1, 2, 0, 2, 3];
        let deduped =
            deduplicate_vertices(positions, normals, vec![uvs], Vec::new(), control_points);

        assert_eq!(deduped.positions.len(), 4);
        assert_eq!(deduped.normals.len(), 4);
        assert_eq!(deduped.uvs.len(), 4);
        assert_eq!(deduped.uv_sets.len(), 1);
        assert_eq!(deduped.indices, vec![0, 1, 2, 0, 2, 3]);
        assert_eq!(deduped.control_points, vec![0, 1, 2, 3]);
    }

    #[test]
    fn fbx_import_settings_resolves_material_texture_paths() {
        let test_dir =
            std::env::temp_dir().join(format!("acacia-fbx-test-settings-{}", std::process::id()));
        let asset_dir = test_dir.join("assets");
        let cache_dir = test_dir.join(".cache");
        fs::create_dir_all(asset_dir.join("models")).unwrap();

        let fbx_path = asset_dir.join("models/hero.fbx");
        let texture_id = AssetId::new();
        fs::write(
            fbx_import_settings_path(&fbx_path),
            r#"
material_pipeline = "unlit"

[materials.Hair]
albedo_texture = "textures/hair.png"
alpha_mode = "cutoff:0.35"
"#,
        )
        .unwrap();

        let mut ctx = ImportContext::new(
            AssetId::new(),
            fbx_path.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
        );
        ctx.asset_dir = Some(asset_dir.to_string_lossy().to_string());
        ctx.source_relative_path = Some("models/hero.fbx".to_string());
        ctx.asset_ids_by_path
            .insert("textures/hair.png".to_string(), texture_id);

        let settings = FbxImportSettings::load(&fbx_path, &ctx).expect("load settings");
        let hair = settings.material_settings("Hair").expect("hair material");
        assert_eq!(hair.albedo_texture, Some(texture_id));
        assert_eq!(hair.alpha_mode.as_deref(), Some("cutoff:0.35"));

        fs::remove_dir_all(&test_dir).ok();
    }

    #[test]
    fn fbx_import_settings_rejects_unresolved_material_texture_paths() {
        let test_dir = std::env::temp_dir().join(format!(
            "acacia-fbx-test-settings-missing-{}",
            std::process::id()
        ));
        let asset_dir = test_dir.join("assets");
        let cache_dir = test_dir.join(".cache");
        fs::create_dir_all(asset_dir.join("models")).unwrap();

        let fbx_path = asset_dir.join("models/hero.fbx");
        fs::write(
            fbx_import_settings_path(&fbx_path),
            r#"
[materials.Hair]
albedo_texture = "textures/missing.png"
"#,
        )
        .unwrap();

        let mut ctx = ImportContext::new(
            AssetId::new(),
            fbx_path.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
        );
        ctx.asset_dir = Some(asset_dir.to_string_lossy().to_string());
        ctx.source_relative_path = Some("models/hero.fbx".to_string());

        let err =
            FbxImportSettings::load(&fbx_path, &ctx).expect_err("missing texture should fail");
        assert!(err.to_string().contains("unresolved albedo_texture"));

        fs::remove_dir_all(&test_dir).ok();
    }

    // -- Importer trait tests --

    #[test]
    fn fbx_importer_extensions() {
        let importer = FbxImporter;
        assert_eq!(importer.extensions(), &["fbx"]);
    }

    #[test]
    fn fbx_importer_rejects_invalid_file() {
        let test_dir =
            std::env::temp_dir().join(format!("acacia-fbx-test-invalid-{}", std::process::id()));
        let cache_dir = std::env::temp_dir().join(format!(
            "acacia-fbx-test-invalid-cache-{}",
            std::process::id()
        ));
        fs::create_dir_all(&test_dir).unwrap();

        let bad_path = test_dir.join("not_an_fbx.fbx");
        fs::write(&bad_path, b"this is not a valid FBX file").unwrap();

        let mut ctx = ImportContext::new(
            AssetId::new(),
            bad_path.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
        );

        let importer = FbxImporter;
        let result = importer.import(&mut ctx);
        assert!(result.is_err(), "invalid file must produce an error");

        fs::remove_dir_all(&test_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    // -- Integration test: import a minimal FBX binary --

    // -- FBX binary builder helpers --

    /// Write an FBX 7.4 node header, returning the offset of the end_offset
    /// field (to be backfilled later).
    fn node_start(buf: &mut Vec<u8>, name: &[u8], props: &[u8], num_props: u32) -> usize {
        let off = buf.len();
        buf.extend_from_slice(&[0u8; 4]); // patched with end_offset in node_end_*
        buf.extend_from_slice(&num_props.to_le_bytes());
        buf.extend_from_slice(&(props.len() as u32).to_le_bytes());
        buf.push(name.len() as u8);
        buf.extend_from_slice(name);
        buf.extend_from_slice(props);
        off
    }

    /// Finalize a parent node (write null record and backfill end_offset).
    fn node_end_parent(buf: &mut Vec<u8>, off: usize) {
        buf.extend_from_slice(&[0u8; 13]); // null record for children
        let end = buf.len() as u32;
        buf[off..off + 4].copy_from_slice(&end.to_le_bytes());
    }

    /// Finalize a leaf node (backfill end_offset, no null record).
    fn node_end_leaf(buf: &mut [u8], off: usize) {
        let end = buf.len() as u32;
        buf[off..off + 4].copy_from_slice(&end.to_le_bytes());
    }

    fn prop_i32(val: i32) -> Vec<u8> {
        let mut p = vec![b'I'];
        p.extend_from_slice(&val.to_le_bytes());
        p
    }

    fn prop_i64(val: i64) -> Vec<u8> {
        let mut p = vec![b'L'];
        p.extend_from_slice(&val.to_le_bytes());
        p
    }

    fn prop_string(s: &[u8]) -> Vec<u8> {
        let mut p = vec![b'S'];
        p.extend_from_slice(&(s.len() as u32).to_le_bytes());
        p.extend_from_slice(s);
        p
    }

    fn prop_f64_array(data: &[f64]) -> Vec<u8> {
        let mut p = vec![b'd'];
        p.extend_from_slice(&(data.len() as u32).to_le_bytes());
        p.extend_from_slice(&0u32.to_le_bytes()); // encoding = raw
        p.extend_from_slice(&((data.len() * 8) as u32).to_le_bytes());
        for &v in data {
            p.extend_from_slice(&v.to_le_bytes());
        }
        p
    }

    fn prop_i32_array(data: &[i32]) -> Vec<u8> {
        let mut p = vec![b'i'];
        p.extend_from_slice(&(data.len() as u32).to_le_bytes());
        p.extend_from_slice(&0u32.to_le_bytes()); // encoding = raw
        p.extend_from_slice(&((data.len() * 4) as u32).to_le_bytes());
        for &v in data {
            p.extend_from_slice(&v.to_le_bytes());
        }
        p
    }

    fn concat_props(props: &[Vec<u8>]) -> Vec<u8> {
        props.iter().flat_map(|p| p.iter().copied()).collect()
    }

    /// Build a minimal FBX 7.4 binary containing a single triangle mesh.
    ///
    /// Required top-level nodes for fbxcel-dom:
    ///   Documents  (with Count + Document children)
    ///   Objects    (with Geometry -> Vertices + PolygonVertexIndex)
    fn build_triangle_fbx() -> Vec<u8> {
        let mut buf = Vec::new();

        // --- Header (27 bytes) ---
        buf.extend_from_slice(b"Kaydara FBX Binary  \0");
        buf.extend_from_slice(&[0x1a, 0x00]);
        buf.extend_from_slice(&7400u32.to_le_bytes());

        // --- Documents node ---
        let docs_off = node_start(&mut buf, b"Documents", &[], 0);
        {
            // Count: I(1)
            let off = node_start(&mut buf, b"Count", &prop_i32(1), 1);
            node_end_leaf(&mut buf, off);

            // Document: L(1000), S(""), S("Scene")
            let doc_props =
                concat_props(&[prop_i64(1000), prop_string(b""), prop_string(b"Scene")]);
            let doc_off = node_start(&mut buf, b"Document", &doc_props, 3);
            {
                // RootNode: L(0)
                let rn = node_start(&mut buf, b"RootNode", &prop_i64(0), 1);
                node_end_leaf(&mut buf, rn);
            }
            node_end_parent(&mut buf, doc_off);
        }
        node_end_parent(&mut buf, docs_off);

        // --- Connections node (empty) ---
        let conn_off = node_start(&mut buf, b"Connections", &[], 0);
        node_end_leaf(&mut buf, conn_off);

        // --- Objects node ---
        let objects_off = node_start(&mut buf, b"Objects", &[], 0);
        {
            // Geometry node
            let geo_props = concat_props(&[
                prop_i64(1),
                prop_string(b"Triangle\x00\x01Geometry"),
                prop_string(b"Mesh"),
            ]);
            let geo_off = node_start(&mut buf, b"Geometry", &geo_props, 3);
            {
                // Vertices: d([0,0,0, 1,0,0, 0,1,0])
                let vp = prop_f64_array(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
                let v_off = node_start(&mut buf, b"Vertices", &vp, 1);
                node_end_leaf(&mut buf, v_off);

                // PolygonVertexIndex: i([0, 1, -3])
                let ip = prop_i32_array(&[0, 1, -3]);
                let i_off = node_start(&mut buf, b"PolygonVertexIndex", &ip, 1);
                node_end_leaf(&mut buf, i_off);
            }
            node_end_parent(&mut buf, geo_off);
        }
        node_end_parent(&mut buf, objects_off);

        // --- Top-level null sentinel ---
        buf.extend_from_slice(&[0u8; 13]);

        // --- Footer ---
        let content_len = buf.len() - 27;
        let pad = (16 - (content_len % 16)) % 16;
        buf.extend_from_slice(&vec![0u8; pad]);

        buf.extend_from_slice(&[0u8; 4]); // unknown1
        buf.extend_from_slice(&[0u8; 4]); // unknown2
        buf.extend_from_slice(&[0u8; 120]); // unknown3
        buf.extend_from_slice(&[
            0xfa, 0xbc, 0xab, 0x09, 0xd0, 0xc8, 0xd4, 0x66, 0xb1, 0x76, 0xfb, 0x83, 0x1c, 0xf7,
            0x26, 0x7e,
        ]);

        buf
    }

    #[test]
    fn fbx_importer_imports_triangle() {
        let test_dir =
            std::env::temp_dir().join(format!("acacia-fbx-test-triangle-{}", std::process::id()));
        let cache_dir = std::env::temp_dir().join(format!(
            "acacia-fbx-test-triangle-cache-{}",
            std::process::id()
        ));
        fs::create_dir_all(&test_dir).unwrap();

        let fbx_path = test_dir.join("triangle.fbx");
        let fbx_bytes = build_triangle_fbx();
        fs::write(&fbx_path, &fbx_bytes).unwrap();

        let asset_id = AssetId::new();
        let mut ctx = ImportContext::new(
            asset_id,
            fbx_path.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
        );

        let importer = FbxImporter;
        let result = importer.import(&mut ctx).expect("import should succeed");

        assert!(
            Path::new(&result.output_path).exists(),
            "output file must exist"
        );
        assert!(
            result.output_path.ends_with(".bin"),
            "output must use the canonical import cache extension"
        );
        assert!(!result.output_hash.is_empty(), "hash must not be empty");
        assert!(result.dependencies.is_empty());

        // Decode and verify geometry
        let encoded = fs::read(&result.output_path).unwrap();
        let loader = acacia_mesh::MeshLoader;
        use acacia_loader::{AssetLoader, LoadContext};
        let mut load_ctx = LoadContext::new(asset_id);
        let mesh = loader
            .load(&encoded, &mut load_ctx)
            .expect("mesh must decode");

        assert_eq!(mesh.vertex_count(), 3);
        assert_eq!(mesh.index_count(), 3);
        assert_eq!(mesh.positions[0], [0.0, 0.0, 0.0]);
        assert_eq!(mesh.positions[1], [1.0, 0.0, 0.0]);
        assert_eq!(mesh.positions[2], [0.0, 1.0, 0.0]);
        assert_eq!(mesh.bounds.min, [0.0, 0.0, 0.0]);
        assert_eq!(mesh.bounds.max, [1.0, 1.0, 0.0]);
        assert_eq!(mesh.vertex_format, VertexFormat::PositionNormalUv);
        assert_eq!(mesh.normals, vec![[0.0, 0.0, 1.0]; 3]);
        assert_eq!(mesh.uvs, vec![[0.0, 0.0]; 3]);
        assert_eq!(mesh.uv_sets, vec![mesh.uvs.clone()]);
        assert_eq!(mesh.tangents.len(), 3);

        let node_output = result
            .outputs
            .iter()
            .find(|output| output.type_name == "Node")
            .expect("FBX import should emit a generated node subasset");
        assert_eq!(node_output.dependencies, vec![asset_id]);
        let node_text = fs::read_to_string(&node_output.output_path).unwrap();
        let node_file: NodeFile = toml::from_str(&node_text).unwrap();
        assert_eq!(node_file.nodes.len(), 2);
        assert!(node_file
            .nodes
            .iter()
            .any(|node| !node.components.is_empty()));

        fs::remove_dir_all(&test_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }
}
