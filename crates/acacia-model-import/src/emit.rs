//! The shared model emitter.
//!
//! [`emit_model`] turns a [`ModelDocument`] into the full set of Acacia asset
//! outputs, preserving acacia-fbx's primary / sub-asset assignment rule and
//! byte-stable fragment strings so FBX and glTF produce identical asset
//! structures by construction.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

#[cfg(feature = "animation")]
use acacia_animation3d::graph::descriptor::encode_clip_graph_descriptor;
#[cfg(feature = "animation")]
use acacia_animation3d::graph::node::AnimationGraph;
#[cfg(feature = "animation")]
use acacia_animation3d::{
    scoped_morph_target_name, AnimationClip3D, AnimationCurve, BoneTrack, BoneTransform,
    InterpolationMode, Keyframe, LoopMode, MorphTrack, Skeleton,
};
#[cfg(feature = "mesh")]
use acacia_asset::ImportAssetDependency;
use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportOutput, ImportResult};
use acacia_core::{Asset, AssetId};

#[cfg(feature = "animation")]
use crate::document::{
    ModelAnimation, ModelBoneTrack, ModelInterpolation, ModelKeyframe, ModelMorphTrack,
    ModelSkeleton,
};
use crate::document::{ModelDocument, TextureSource};
use crate::material::write_material;
#[cfg(all(feature = "mesh", feature = "animation"))]
use crate::morph_schema::{
    build_morph_binding_schemas, render_morph_binding_descriptor, MORPH_BINDING_TYPE_NAME,
};
#[cfg(feature = "animation")]
use crate::node_build::AnimationNodeBinding;
use crate::node_build::{build_node_file, node_dependencies};
use crate::settings::ModelImportSettings;
use crate::texture::{TextureEncodeRequest, TextureEncoder};

#[cfg(all(feature = "mesh", feature = "animation"))]
use crate::document::ModelInfluence;
#[cfg(feature = "mesh")]
use crate::document::ModelMesh;
#[cfg(all(feature = "mesh", feature = "animation"))]
use acacia_animation3d::{MorphTarget, MorphTargetData, Skin, SkinInfluence};
#[cfg(feature = "mesh")]
use acacia_mesh::{
    encode_mesh, encode_mesh_with_lod_refs, generate_lods, generate_tangents, BoundingBox, Mesh,
    VertexFormat,
};
/// Emit every asset for `doc`, writing outputs into the import context's cache
/// and returning them. `texture_encoder` handles embedded texture bytes;
/// [`crate::texture::PassthroughEncoder`] writes them unchanged.
///
/// Only `settings.generate_node` and `settings.lod` are consumed here; every
/// other setting shapes the document upstream in the frontend.
pub fn emit_model(
    ctx: &ImportExecuteRequest,
    doc: &ModelDocument,
    settings: &ModelImportSettings,
    texture_encoder: &dyn TextureEncoder,
) -> Result<ImportResult, AssetRegistryError> {
    // The pipeline routes outputs through `ctx.cache_path`, which includes the
    // active profile name. Create the on-disk directory from any cache path's
    // parent.
    let primary_cache_path = ctx.output_path(ctx.asset_id());
    if let Some(parent) = Path::new(&primary_cache_path).parent() {
        fs::create_dir_all(parent)?;
    }

    let mut outputs = Vec::new();
    let mut primary_written = false;

    // Resolve texture asset ids up front so materials can reference them.
    // Embedded texture outputs are held back and appended after materials to
    // preserve the FBX output ordering.
    let mut texture_ids: Vec<Option<AssetId>> = Vec::with_capacity(doc.textures.len());
    let mut texture_outputs: Vec<ImportOutput> = Vec::new();
    for (index, texture) in doc.textures.iter().enumerate() {
        match &texture.source {
            TextureSource::Embedded {
                bytes,
                suggested_name,
            } => {
                let encoded = texture_encoder.encode(TextureEncodeRequest {
                    bytes,
                    color_space: texture.color_space,
                    suggested_name: suggested_name.as_deref(),
                })?;
                let fragment = format!("texture/{index}.{}", encoded.extension);
                let asset_id = ctx.subasset_id(&fragment)?;
                texture_ids.push(Some(asset_id));
                texture_outputs.push(write_output(
                    ctx,
                    asset_id,
                    Some(fragment),
                    "acacia.image.texture",
                    &encoded.bytes,
                    Vec::new(),
                )?);
            }
            TextureSource::Asset { asset_id } => texture_ids.push(Some(*asset_id)),
        }
    }

    #[cfg(feature = "mesh")]
    let mut mesh_ids: Vec<AssetId> = Vec::with_capacity(doc.meshes.len());
    #[cfg(not(feature = "mesh"))]
    let mesh_ids: Vec<AssetId> = Vec::new();
    #[cfg(all(feature = "mesh", feature = "animation"))]
    let mut skin_ids_by_mesh: HashMap<usize, AssetId> = HashMap::new();
    #[cfg(not(all(feature = "mesh", feature = "animation")))]
    let skin_ids_by_mesh: HashMap<usize, AssetId> = HashMap::new();
    #[cfg(all(feature = "mesh", feature = "animation"))]
    let mut morph_ids_by_mesh: HashMap<usize, AssetId> = HashMap::new();
    #[cfg(not(all(feature = "mesh", feature = "animation")))]
    let morph_ids_by_mesh: HashMap<usize, AssetId> = HashMap::new();

    #[cfg(feature = "mesh")]
    {
        let lod_config = settings.lod.to_lod_gen_config();
        for (index, model_mesh) in doc.meshes.iter().enumerate() {
            let (asset_id, subasset) = if index == 0 {
                primary_written = true;
                (ctx.asset_id(), None)
            } else {
                let fragment = format!("mesh/{index}.acaciadata");
                (ctx.subasset_id(&fragment)?, Some(fragment))
            };

            let base = build_mesh(model_mesh);
            let levels = if lod_config.enabled {
                generate_lods(&base, &lod_config)
                    .map_err(|error| {
                        AssetRegistryError::Import(format!("invalid model LOD settings: {error}"))
                    })?
                    .levels
            } else {
                Vec::new()
            };
            let mut thresholds = Vec::with_capacity(levels.len());
            let mut lod_ids = Vec::with_capacity(levels.len());
            let mut lod_outputs = Vec::with_capacity(levels.len());
            for (level_index, level) in levels.iter().enumerate() {
                let registry_fragment = if index == 0 {
                    format!("lod/{level_index}.acaciadata")
                } else {
                    format!("mesh/{index}.acaciadata/lod/{level_index}.acaciadata")
                };
                let lod_id = ctx.subasset_id(&registry_fragment)?;
                lod_outputs.push(write_output(
                    ctx,
                    lod_id,
                    Some(registry_fragment),
                    Mesh::TYPE_NAME,
                    &encode_mesh(&level.mesh),
                    Vec::new(),
                )?);
                thresholds.push(level.screen_threshold);
                lod_ids.push(lod_id);
            }

            let encoded = if thresholds.is_empty() {
                encode_mesh(&base)
            } else {
                encode_mesh_with_lod_refs(&base, &thresholds)
            };
            let mut dependencies = if index == 0 {
                ctx.asset_dependencies()
                    .iter()
                    .map(ImportAssetDependency::asset_id)
                    .collect()
            } else {
                Vec::new()
            };
            dependencies.extend(lod_ids);
            outputs.push(write_output(
                ctx,
                asset_id,
                subasset,
                Mesh::TYPE_NAME,
                &encoded,
                dependencies,
            )?);
            outputs.extend(lod_outputs);
            mesh_ids.push(asset_id);
        }
    }

    #[cfg(feature = "animation")]
    let mut animation_binding = None;
    #[cfg(not(feature = "animation"))]
    let animation_binding = None::<crate::node_build::AnimationNodeBinding>;
    #[cfg(feature = "animation")]
    if let Some(model_skeleton) = &doc.skeleton {
        let skeleton_id = if primary_written {
            ctx.subasset_id("skeleton.acaciadata")?
        } else {
            ctx.asset_id()
        };
        let skeleton = build_skeleton(model_skeleton);
        let bone_count = skeleton.bone_count;
        let bytes = acacia_animation3d::asset_codec::encode(&skeleton)
            .map_err(|err| AssetRegistryError::Import(err.to_string()))?;
        let (asset_id, subasset) = if primary_written {
            (skeleton_id, Some("skeleton.acaciadata".to_string()))
        } else {
            primary_written = true;
            (ctx.asset_id(), None)
        };
        outputs.push(write_output(
            ctx,
            asset_id,
            subasset,
            Skeleton::TYPE_NAME,
            &bytes,
            Vec::new(),
        )?);

        let mut first_clip_id = None;
        for (index, animation) in doc.animations.iter().enumerate() {
            let fragment = format!("animation/{index}.acaciadata");
            let clip = build_clip(animation, skeleton_id);
            let bytes = acacia_animation3d::asset_codec::encode(&clip)
                .map_err(|err| AssetRegistryError::Import(err.to_string()))?;
            let clip_id = ctx.subasset_id(&fragment)?;
            if first_clip_id.is_none() {
                first_clip_id = Some(clip_id);
            }
            outputs.push(write_output(
                ctx,
                clip_id,
                Some(fragment),
                AnimationClip3D::TYPE_NAME,
                &bytes,
                vec![skeleton_id],
            )?);
        }

        if let Some(clip_id) = first_clip_id {
            let fragment = "animation/graph.acaciadata".to_string();
            let graph_id = ctx.subasset_id(&fragment)?;
            let bytes = encode_clip_graph_descriptor(skeleton_id, clip_id);
            outputs.push(write_output(
                ctx,
                graph_id,
                Some(fragment),
                AnimationGraph::TYPE_NAME,
                &bytes,
                vec![skeleton_id, clip_id],
            )?);
        }

        animation_binding = Some(AnimationNodeBinding {
            skeleton_id,
            bone_count,
        });

        #[cfg(feature = "mesh")]
        for (index, model_mesh) in doc.meshes.iter().enumerate() {
            let Some(skin_index) = model_mesh.skin else {
                continue;
            };
            let Some(model_skin) = doc.skins.get(skin_index) else {
                continue;
            };
            let Some(mesh_id) = mesh_ids.get(index).copied() else {
                continue;
            };
            let fragment = format!("skin/{index}.acaciadata");
            let skin_id = ctx.subasset_id(&fragment)?;
            let skin = Skin {
                skeleton_id,
                influences: model_skin
                    .influences
                    .iter()
                    .map(truncate_influence)
                    .collect(),
                bind_correction: model_skin.bind_correction.clone(),
            };
            let bytes = acacia_animation3d::asset_codec::encode(&skin)
                .map_err(|err| AssetRegistryError::Import(err.to_string()))?;
            skin_ids_by_mesh.insert(index, skin_id);
            outputs.push(write_output(
                ctx,
                skin_id,
                Some(fragment),
                Skin::TYPE_NAME,
                &bytes,
                vec![skeleton_id, mesh_id],
            )?);
        }
    }

    // Morph target names in emission order, one entry per morph-bearing mesh.
    // Filled from the same `targets` vector that goes into `MorphTargetData`,
    // so a binding descriptor cannot drift out of order with the morph set its
    // generated class indexes.
    #[cfg(all(feature = "mesh", feature = "animation"))]
    let mut morph_targets_by_mesh: Vec<(usize, Vec<String>)> = Vec::new();

    #[cfg(all(feature = "mesh", feature = "animation"))]
    for (index, model_mesh) in doc.meshes.iter().enumerate() {
        if model_mesh.morph_targets.is_empty() {
            continue;
        }
        let targets: Vec<MorphTarget> = model_mesh
            .morph_targets
            .iter()
            .filter_map(|morph_index| doc.morphs.get(*morph_index))
            .map(|morph| MorphTarget {
                name: morph.name.clone(),
                default_weight: morph.default_weight,
                position_deltas: morph.position_deltas.clone(),
                normal_deltas: morph.normal_deltas.clone(),
            })
            .collect();
        if targets.is_empty() {
            continue;
        }
        let Some(mesh_id) = mesh_ids.get(index).copied() else {
            continue;
        };
        let data = MorphTargetData {
            vertex_count: model_mesh.positions.len() as u32,
            targets,
        };
        morph_targets_by_mesh.push((
            index,
            data.targets
                .iter()
                .map(|target| target.name.clone())
                .collect(),
        ));
        let fragment = format!("morph/{index}.acaciadata");
        let morph_id = ctx.subasset_id(&fragment)?;
        let bytes = acacia_animation3d::asset_codec::encode(&data)
            .map_err(|err| AssetRegistryError::Import(err.to_string()))?;
        morph_ids_by_mesh.insert(index, morph_id);
        outputs.push(write_output(
            ctx,
            morph_id,
            Some(fragment),
            MorphTargetData::TYPE_NAME,
            &bytes,
            vec![mesh_id],
        )?);
    }

    #[cfg(all(feature = "mesh", feature = "animation"))]
    {
        let schemas = build_morph_binding_schemas(
            doc,
            &model_file_stem(ctx),
            &settings.morph_bindings,
            &morph_targets_by_mesh,
        )?;
        let model = model_source_reference(ctx);
        for schema in &schemas {
            let fragment = format!("morphbinding/{}.acaciadata", schema.mesh_index);
            let binding_id = ctx.subasset_id(&fragment)?;
            let descriptor = render_morph_binding_descriptor(&model, schema);
            outputs.push(write_output(
                ctx,
                binding_id,
                Some(fragment),
                MORPH_BINDING_TYPE_NAME,
                descriptor.as_bytes(),
                Vec::new(),
            )?);
        }
    }

    let mut material_ids: Vec<AssetId> = Vec::with_capacity(doc.materials.len());
    for (index, material) in doc.materials.iter().enumerate() {
        let rendered = write_material(material, &texture_ids)?;
        let fragment = format!("material/{index}.{}", rendered.extension);
        let (asset_id, subasset) = if primary_written {
            (ctx.subasset_id(&fragment)?, Some(fragment))
        } else {
            primary_written = true;
            (ctx.asset_id(), None)
        };
        material_ids.push(asset_id);
        outputs.push(write_output(
            ctx,
            asset_id,
            subasset,
            rendered.type_name,
            &rendered.bytes,
            rendered.dependencies,
        )?);
    }

    outputs.extend(texture_outputs);

    if !doc.diagnostics.is_empty() {
        let fragment = format!("diagnostics/{}.txt", doc.diagnostics_name);
        let diagnostics_id = ctx.subasset_id(&fragment)?;
        let text = doc.diagnostics.join("\n");
        outputs.push(write_output(
            ctx,
            diagnostics_id,
            Some(fragment),
            "acacia.loader.text",
            text.as_bytes(),
            Vec::new(),
        )?);
    }

    if settings.generate_node {
        let source_name = model_file_stem(ctx);
        if let Some(node_bytes) = build_node_file(
            ctx.asset_id(),
            doc,
            &source_name,
            &mesh_ids,
            &material_ids,
            &skin_ids_by_mesh,
            &morph_ids_by_mesh,
            animation_binding,
        )? {
            let node_id = if primary_written {
                ctx.subasset_id("node.acacia")?
            } else {
                ctx.asset_id()
            };
            let subasset = if node_id == ctx.asset_id() {
                None
            } else {
                Some("node.acacia".to_string())
            };
            let dependencies = node_dependencies(&node_bytes)?;
            outputs.push(write_output(
                ctx,
                node_id,
                subasset,
                acacia_node::NodeAsset::TYPE_NAME,
                &node_bytes,
                dependencies,
            )?);
        }
    }

    if outputs.is_empty() {
        return Err(AssetRegistryError::Import(
            "model document contained no importable mesh, skeleton, material, or animation data"
                .into(),
        ));
    }

    Ok(ImportResult { outputs })
}

/// The model's file stem, the prefix of every generated node and class name.
/// Falls back to `Model` for a source path without a usable stem.
fn model_file_stem(ctx: &ImportExecuteRequest) -> String {
    Path::new(ctx.source_path())
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("Model")
        .to_string()
}

/// The model's source path relative to the asset root.
///
/// Read off the source key rather than the on-disk path: the key is already
/// normalized and `/`-separated, and a symlinked asset root makes the two paths
/// disagree while the key stays the same string the whole pipeline is keyed on.
#[cfg(all(feature = "mesh", feature = "animation"))]
fn model_source_reference(ctx: &ImportExecuteRequest) -> String {
    let path = ctx.source_key().path_without_scheme();
    path.strip_prefix("assets/").unwrap_or(path).to_string()
}

fn write_output(
    ctx: &ImportExecuteRequest,
    asset_id: AssetId,
    subasset: Option<String>,
    type_name: &str,
    bytes: &[u8],
    dependencies: Vec<AssetId>,
) -> Result<ImportOutput, AssetRegistryError> {
    let output_path = ctx.output_path(asset_id);
    fs::write(&output_path, bytes)?;
    Ok(ImportOutput {
        asset_id,
        subasset,
        type_name: type_name.to_string(),
        output_path,
        dependencies,
    })
}

#[cfg(feature = "animation")]
fn build_skeleton(skeleton: &ModelSkeleton) -> Skeleton {
    Skeleton::new(
        skeleton.bone_names.clone(),
        skeleton.parent_indices.clone(),
        skeleton
            .rest_pose
            .iter()
            .map(|bone| BoneTransform {
                translation: bone.translation,
                rotation: bone.rotation,
                scale: bone.scale,
            })
            .collect(),
        skeleton.inverse_bind_matrices.clone(),
    )
}

#[cfg(feature = "animation")]
fn build_clip(animation: &ModelAnimation, skeleton_id: AssetId) -> AnimationClip3D {
    let mut clip = AnimationClip3D::new(skeleton_id, animation.duration, animation.sample_rate);
    clip.tracks = animation.bone_tracks.iter().map(build_bone_track).collect();
    clip.morph_tracks = animation
        .morph_tracks
        .iter()
        .map(build_morph_track)
        .collect();
    clip.loop_mode = if animation.looping {
        LoopMode::Loop
    } else {
        LoopMode::Once
    };
    clip
}

#[cfg(feature = "animation")]
fn build_bone_track(track: &ModelBoneTrack) -> BoneTrack {
    let interpolation = interpolation_mode(track.interpolation);
    BoneTrack {
        bone_index: track.bone_index,
        translations: AnimationCurve::new(keyframes(&track.translations), interpolation),
        rotations: AnimationCurve::new(keyframes(&track.rotations), interpolation),
        scales: AnimationCurve::new(keyframes(&track.scales), interpolation),
    }
}

#[cfg(feature = "animation")]
fn build_morph_track(track: &ModelMorphTrack) -> MorphTrack {
    MorphTrack {
        target_name: scoped_morph_target_name(track.target_bone_index, &track.target_name),
        weights: AnimationCurve::new(
            keyframes(&track.weights),
            interpolation_mode(track.interpolation),
        ),
    }
}

#[cfg(feature = "animation")]
fn keyframes<T: Copy + serde::Serialize>(source: &[ModelKeyframe<T>]) -> Vec<Keyframe<T>> {
    source
        .iter()
        .map(|keyframe| Keyframe {
            time: keyframe.time,
            value: keyframe.value,
        })
        .collect()
}

#[cfg(feature = "animation")]
fn interpolation_mode(mode: ModelInterpolation) -> InterpolationMode {
    match mode {
        ModelInterpolation::Step => InterpolationMode::Step,
        ModelInterpolation::Linear => InterpolationMode::Linear,
        ModelInterpolation::CubicSpline => InterpolationMode::CubicSpline,
    }
}

#[cfg(feature = "mesh")]
fn build_mesh(mesh: &ModelMesh) -> Mesh {
    let uvs = mesh.uv_sets.first().cloned().unwrap_or_default();
    let vertex_format = if !uvs.is_empty() {
        VertexFormat::PositionNormalUv
    } else if !mesh.normals.is_empty() {
        VertexFormat::PositionNormal
    } else {
        VertexFormat::Position
    };
    let mut tangents = mesh.tangents.clone();
    if tangents.is_empty() {
        tangents = generate_tangents(&mesh.positions, &mesh.normals, &uvs, &mesh.indices);
    }
    Mesh {
        positions: mesh.positions.clone(),
        normals: mesh.normals.clone(),
        uvs,
        uv_sets: mesh.uv_sets.clone(),
        colors: mesh.colors.clone(),
        tangents,
        indices: mesh.indices.clone(),
        bounds: compute_bounds(&mesh.positions),
        vertex_format,
        lods: Vec::new(),
    }
}

#[cfg(feature = "mesh")]
fn compute_bounds(positions: &[[f32; 3]]) -> BoundingBox {
    if positions.is_empty() {
        return BoundingBox {
            min: [0.0; 3],
            max: [0.0; 3],
        };
    }
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for position in positions {
        for axis in 0..3 {
            min[axis] = min[axis].min(position[axis]);
            max[axis] = max[axis].max(position[axis]);
        }
    }
    BoundingBox { min, max }
}

#[cfg(all(feature = "mesh", feature = "animation"))]
fn truncate_influence(influence: &ModelInfluence) -> SkinInfluence {
    let mut pairs: Vec<(u16, f32)> = influence
        .joints
        .iter()
        .copied()
        .zip(influence.weights.iter().copied())
        .collect();
    pairs.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut result = SkinInfluence::default();
    let total: f32 = pairs.iter().take(4).map(|(_, weight)| *weight).sum();
    if total > 0.0 {
        for (slot, (joint, weight)) in pairs.into_iter().take(4).enumerate() {
            result.joints[slot] = joint;
            result.weights[slot] = weight / total;
        }
    }
    result
}
