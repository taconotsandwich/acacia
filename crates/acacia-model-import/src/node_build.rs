//! Node-file generation.
//!
//! Walks [`ModelDocument::nodes`] and produces the canonical packed `NodeFile`,
//! synthesizing a root node and attaching render / animation / camera / light
//! components. Component payloads and node UUIDs are derived deterministically
//! so re-imports stay byte-stable. Hoisted from acacia-fbx's
//! `generate_node_asset` and re-parameterized over the IR.

use std::collections::HashMap;

use acacia_api_desc::{DescriptorKey, FieldId};
use acacia_asset::AssetRegistryError;
use acacia_core::AssetId;
#[cfg(feature = "lights")]
use acacia_light3d::luminous_power;
use acacia_node::{NodeData, NodeDimension, NodeFile, NodeHeader, NodeSettings, TransformData3D};
use uuid::Uuid;

use crate::document::{ModelCamera, ModelDocument, ModelLight, ModelTransform, NodeAttachment};

mod names;

/// The skeleton runtime wiring shared across every skinned mesh node.
#[derive(Clone, Copy)]
pub(crate) struct AnimationNodeBinding {
    pub(crate) skeleton_id: AssetId,
    pub(crate) bone_count: u16,
}

/// Build the node file for `doc`, or `None` when there is nothing renderable
/// to place (no meshes emitted and no camera/light attachments).
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_node_file(
    asset_id: AssetId,
    doc: &ModelDocument,
    source_name: &str,
    mesh_ids: &[AssetId],
    material_ids: &[AssetId],
    skin_ids_by_mesh: &HashMap<usize, AssetId>,
    morph_ids_by_mesh: &HashMap<usize, AssetId>,
    animation_binding: Option<AnimationNodeBinding>,
) -> Result<Option<Vec<u8>>, AssetRegistryError> {
    if mesh_ids.is_empty()
        && doc
            .nodes
            .iter()
            .all(|node| matches!(node.attachment, NodeAttachment::None))
        && animation_binding.is_none()
    {
        return Ok(None);
    }

    let root_id = stable_node_uuid(asset_id, "root");
    let mut root = NodeData {
        id: root_id,
        name: acacia_node::name::from_imported(source_name).into(),
        order: 0,
        parent: None,
        // The canonical node format requires `dimension` on every node;
        // imported model content is always 3D.
        dimension: Some(NodeDimension::D3.as_serialized_key().into()),
        transform_3d: Some(TransformData3D::default()),
        transform_2d: None,
        components: acacia_binary::Table::new(),
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    };
    if let Some(animation) = animation_binding {
        add_animation_controller_components(&mut root.components, animation)?;
    }
    let mut nodes = vec![root];

    let animation_targets: HashMap<usize, (u16, f32)> = if animation_binding.is_some() {
        doc.skeleton
            .as_ref()
            .into_iter()
            .flat_map(|skeleton| skeleton.model_node_indices.iter().enumerate())
            .filter_map(|(bone, node)| {
                let bone = u16::try_from(bone).ok()?;
                let import_scale = doc
                    .skeleton
                    .as_ref()
                    .and_then(|skeleton| skeleton.model_node_import_scales.get(bone as usize))
                    .copied()
                    .unwrap_or(1.0);
                node.map(|node| (node, (bone, import_scale)))
            })
            .collect()
    } else {
        HashMap::new()
    };

    let names = names::imported_node_names(doc);
    for (order, model) in doc.nodes.iter().enumerate() {
        let parent = model
            .parent
            .and_then(|index| doc.nodes.get(index))
            .map(|parent| stable_node_uuid(asset_id, &parent.stable_key))
            .unwrap_or(root_id);
        let mut node = NodeData {
            id: stable_node_uuid(asset_id, &model.stable_key),
            name: names[order].as_str().into(),
            order: order as i32,
            parent: Some(parent),
            dimension: Some(NodeDimension::D3.as_serialized_key().into()),
            transform_3d: Some(transform_data(model.transform)),
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        };
        match &model.attachment {
            NodeAttachment::Mesh { mesh } => {
                if let Some(mesh_id) = mesh_ids.get(*mesh).copied() {
                    let material_id = doc
                        .meshes
                        .get(*mesh)
                        .and_then(|mesh| mesh.material_slot)
                        .and_then(|slot| material_ids.get(slot).copied());
                    let default_morph_weights = default_morph_weights(doc, *mesh);
                    add_render_components(
                        &mut node.components,
                        mesh_id,
                        material_id,
                        skin_ids_by_mesh.get(mesh).copied(),
                        morph_ids_by_mesh.get(mesh).copied(),
                        &default_morph_weights,
                        animation_binding,
                    )?;
                }
            }
            NodeAttachment::Camera(camera) => add_camera_component(&mut node.components, camera)?,
            NodeAttachment::Light(light) => add_light_component(&mut node.components, light)?,
            NodeAttachment::None => {}
        }
        if let Some(&(bone_index, import_scale)) = animation_targets.get(&order) {
            add_transform_animation_target(&mut node.components, bone_index, import_scale)?;
        }
        nodes.push(node);
    }

    let file = NodeFile {
        header: NodeHeader {
            id: stable_node_uuid(asset_id, "file"),
            name: source_name.into(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes,
    };
    let bytes = acacia_node::binary::write_binary(&file).map_err(|err| {
        AssetRegistryError::Import(format!("node binary serialization failed: {err}"))
    })?;
    Ok(Some(bytes))
}

pub(crate) fn node_dependencies(bytes: &[u8]) -> Result<Vec<AssetId>, AssetRegistryError> {
    let file = acacia_node::binary::read_binary(bytes).map_err(|err| {
        AssetRegistryError::Import(format!("node binary dependency scan failed: {err}"))
    })?;
    let mut dependencies = Vec::new();
    for node in file.nodes {
        collect_asset_ids_from_table(&node.components, &mut dependencies);
    }
    dependencies.sort_by_key(|asset_id| asset_id.to_string());
    dependencies.dedup();
    Ok(dependencies)
}

fn collect_asset_ids_from_table(table: &acacia_binary::Table, dependencies: &mut Vec<AssetId>) {
    for value in table.values() {
        collect_asset_ids_from_value(value, dependencies);
    }
}

fn collect_asset_ids_from_value(value: &acacia_binary::Value, dependencies: &mut Vec<AssetId>) {
    match value {
        acacia_binary::Value::String(value) => {
            if let Ok(asset_id) = value.parse::<AssetId>()
                && asset_id != AssetId::NIL
            {
                dependencies.push(asset_id);
            }
        }
        acacia_binary::Value::Array(values) => {
            for value in values {
                collect_asset_ids_from_value(value, dependencies);
            }
        }
        acacia_binary::Value::Table(table) => collect_asset_ids_from_table(table, dependencies),
        _ => {}
    }
}

fn add_render_components(
    components: &mut acacia_binary::Table,
    mesh_id: AssetId,
    material_id: Option<AssetId>,
    skin_id: Option<AssetId>,
    morph_id: Option<AssetId>,
    default_morph_weights: &[(String, f32)],
    animation_binding: Option<AnimationNodeBinding>,
) -> Result<(), AssetRegistryError> {
    let (mesh_component, mesh_payload) = stable_component_payload(
        "acacia.render3d.MeshFilter3D",
        &[("Mesh", acacia_binary::Value::String(mesh_id.to_string()))],
    )?;
    components.insert(mesh_component, mesh_payload);

    let material_id = material_id.unwrap_or(AssetId::NIL);
    let (renderer_component, renderer_payload) = stable_component_payload(
        "acacia.render3d.MeshRenderer3D",
        &[
            (
                "Material",
                acacia_binary::Value::String(material_id.to_string()),
            ),
            ("SortLayer", acacia_binary::Value::Integer(0)),
            ("SortOrder", acacia_binary::Value::Integer(0)),
            ("CastsShadows", acacia_binary::Value::Boolean(true)),
        ],
    )?;
    components.insert(renderer_component, renderer_payload);

    if let (Some(skin_id), Some(animation)) = (skin_id, animation_binding) {
        add_skin_animation_components(components, skin_id, animation)?;
    }
    if let Some(morph_id) = morph_id {
        let (morph_component, morph_payload) = stable_component_payload(
            "acacia.animation.MorphTargetRef",
            &[("Morphs", acacia_binary::Value::String(morph_id.to_string()))],
        )?;
        components.insert(morph_component, morph_payload);
        let (weights_component, weights_payload) = stable_component_payload(
            "acacia.animation.MorphWeights",
            &[("Weights", morph_weights_value(default_morph_weights))],
        )?;
        components.insert(weights_component, weights_payload);
    }
    Ok(())
}

fn default_morph_weights(doc: &ModelDocument, mesh_index: usize) -> Vec<(String, f32)> {
    let Some(mesh) = doc.meshes.get(mesh_index) else {
        return Vec::new();
    };
    mesh.morph_targets
        .iter()
        .filter_map(|index| doc.morphs.get(*index))
        .filter(|morph| {
            morph.default_weight.is_finite() && morph.default_weight.abs() > f32::EPSILON
        })
        .map(|morph| (morph.name.clone(), morph.default_weight))
        .collect()
}

fn morph_weights_value(weights: &[(String, f32)]) -> acacia_binary::Value {
    acacia_binary::Value::Array(
        weights
            .iter()
            .map(|(name, weight)| {
                let mut entry = acacia_binary::Table::new();
                entry.insert(
                    "Name".to_string(),
                    acacia_binary::Value::String(name.clone()),
                );
                entry.insert(
                    "Weight".to_string(),
                    acacia_binary::Value::Float(*weight as f64),
                );
                acacia_binary::Value::Table(entry)
            })
            .collect(),
    )
}

fn add_camera_component(
    components: &mut acacia_binary::Table,
    camera: &ModelCamera,
) -> Result<(), AssetRegistryError> {
    let mut fields = vec![
        (
            "ProjectionType",
            acacia_binary::Value::String(camera.projection.as_str().to_string()),
        ),
        ("Aspect", acacia_binary::Value::Float(camera.aspect as f64)),
    ];
    match camera.projection {
        crate::document::CameraProjection::Perspective => {
            fields.push(("Fov", acacia_binary::Value::Float(camera.fov as f64)));
        }
        crate::document::CameraProjection::Orthographic => {
            fields.push((
                "OrthographicSize",
                acacia_binary::Value::Float(camera.orthographic_size as f64),
            ));
        }
    }
    fields.extend([
        ("Near", acacia_binary::Value::Float(camera.near as f64)),
        ("Far", acacia_binary::Value::Float(camera.far as f64)),
        ("Priority", acacia_binary::Value::Integer(0)),
        ("ClearMode", acacia_binary::Value::String("Sky".to_string())),
        (
            "RenderType",
            acacia_binary::Value::String("Base".to_string()),
        ),
        ("ClearColorR", acacia_binary::Value::Float(0.0)),
        ("ClearColorG", acacia_binary::Value::Float(0.0)),
        ("ClearColorB", acacia_binary::Value::Float(0.0)),
        ("ClearColorA", acacia_binary::Value::Float(1.0)),
        ("ViewportX", acacia_binary::Value::Float(0.0)),
        ("ViewportY", acacia_binary::Value::Float(0.0)),
        ("ViewportWidth", acacia_binary::Value::Float(1.0)),
        ("ViewportHeight", acacia_binary::Value::Float(1.0)),
        (
            "CullingMask",
            acacia_binary::Value::Integer(u32::MAX as i64),
        ),
        ("TargetTexture", acacia_binary::Value::Integer(0)),
    ]);
    let (camera_component, camera_payload) =
        stable_component_payload("acacia.render3d.Camera3D", &fields)?;
    components.insert(camera_component, camera_payload);
    Ok(())
}

fn add_light_component(
    components: &mut acacia_binary::Table,
    light: &ModelLight,
) -> Result<(), AssetRegistryError> {
    match light {
        ModelLight::Directional { color, intensity } => {
            let (component, payload) = stable_component_payload(
                "acacia.render3d.DirectionalLight3D",
                &[
                    ("color", vec3_value(*color)),
                    ("intensity", acacia_binary::Value::Float(*intensity as f64)),
                ],
            )?;
            components.insert(component, payload);
        }
        // glTF `KHR_lights_punctual` defines point and spot intensity in candela;
        // authored local-light intensity is luminous power in lumens.
        ModelLight::Point {
            color,
            intensity,
            range,
        } => {
            let (component, payload) = stable_component_payload(
                "acacia.render3d.PointLight3D",
                &[
                    ("color", vec3_value(*color)),
                    ("intensity", local_light_power(*intensity, -1.0)?),
                    ("range", acacia_binary::Value::Float(*range as f64)),
                ],
            )?;
            components.insert(component, payload);
        }
        ModelLight::Spot {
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
                    (
                        "intensity",
                        local_light_power(*intensity, outer_angle.cos())?,
                    ),
                    ("range", acacia_binary::Value::Float(*range as f64)),
                    (
                        "inner_angle",
                        acacia_binary::Value::Float(*inner_angle as f64),
                    ),
                    (
                        "outer_angle",
                        acacia_binary::Value::Float(*outer_angle as f64),
                    ),
                ],
            )?;
            components.insert(component, payload);
        }
    }
    Ok(())
}

/// A point or spot light's luminous power in lumens, from its intensity in
/// candela.
#[cfg(feature = "lights")]
fn local_light_power(
    intensity_cd: f32,
    cos_outer: f32,
) -> Result<acacia_binary::Value, AssetRegistryError> {
    Ok(acacia_binary::Value::Float(
        luminous_power(intensity_cd, cos_outer) as f64,
    ))
}

#[cfg(not(feature = "lights"))]
fn local_light_power(
    _intensity_cd: f32,
    _cos_outer: f32,
) -> Result<acacia_binary::Value, AssetRegistryError> {
    Err(AssetRegistryError::Import(
        "point and spot lights need the acacia-model-import lights feature, which this build does not compile".to_string(),
    ))
}

fn vec3_value(value: [f32; 3]) -> acacia_binary::Value {
    acacia_binary::Value::Array(vec![
        acacia_binary::Value::Float(value[0] as f64),
        acacia_binary::Value::Float(value[1] as f64),
        acacia_binary::Value::Float(value[2] as f64),
    ])
}

fn add_animation_controller_components(
    components: &mut acacia_binary::Table,
    animation: AnimationNodeBinding,
) -> Result<(), AssetRegistryError> {
    let (skeleton_component, skeleton_payload) = stable_component_payload(
        "acacia.animation.SkeletonRef",
        &[(
            "Skeleton",
            acacia_binary::Value::String(animation.skeleton_id.to_string()),
        )],
    )?;
    components.insert(skeleton_component, skeleton_payload);

    let (animator_component, animator_payload) = stable_component_payload(
        "acacia.animation.Animator3D",
        &[
            (
                "Graph",
                acacia_binary::Value::String(AssetId::NIL.to_string()),
            ),
            ("Speed", acacia_binary::Value::Float(1.0)),
            ("LodLevel", acacia_binary::Value::Integer(0)),
        ],
    )?;
    components.insert(animator_component, animator_payload);

    let bone_count = acacia_binary::Value::Integer(animation.bone_count as i64);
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

    let (weights_component, weights_payload) =
        stable_component_payload("acacia.animation.MorphWeights", &[])?;
    components.insert(weights_component, weights_payload);

    Ok(())
}

fn add_skin_animation_components(
    components: &mut acacia_binary::Table,
    skin_id: AssetId,
    animation: AnimationNodeBinding,
) -> Result<(), AssetRegistryError> {
    let bone_count = acacia_binary::Value::Integer(animation.bone_count as i64);
    let (skinning_component, skinning_payload) = stable_component_payload(
        "acacia.animation.SkinningData",
        &[("BoneCount", bone_count)],
    )?;
    components.insert(skinning_component, skinning_payload);

    let (skin_ref_component, skin_ref_payload) = stable_component_payload(
        "acacia.animation.SkinRef",
        &[("Skin", acacia_binary::Value::String(skin_id.to_string()))],
    )?;
    components.insert(skin_ref_component, skin_ref_payload);

    let (skinned_renderer_component, skinned_renderer_payload) =
        stable_component_payload("acacia.render3d.SkinnedMeshRenderer3D", &[])?;
    components.insert(skinned_renderer_component, skinned_renderer_payload);
    Ok(())
}

fn add_transform_animation_target(
    components: &mut acacia_binary::Table,
    bone_index: u16,
    import_scale: f32,
) -> Result<(), AssetRegistryError> {
    let (component, payload) = stable_component_payload(
        "acacia.animation.TransformAnimationTarget3D",
        &[
            (
                "BoneIndex",
                acacia_binary::Value::Integer(bone_index as i64),
            ),
            (
                "ImportScale",
                acacia_binary::Value::Float(import_scale as f64),
            ),
        ],
    )?;
    components.insert(component, payload);
    Ok(())
}

fn stable_component_payload(
    component_key: &str,
    fields: &[(&str, acacia_binary::Value)],
) -> Result<(String, acacia_binary::Value), AssetRegistryError> {
    let key = DescriptorKey::new(component_key)
        .map_err(|err| AssetRegistryError::Import(format!("invalid component key: {err}")))?;
    let mut encoded_fields = acacia_binary::Table::new();
    for (field_path, value) in fields {
        encoded_fields.insert(
            FieldId::from_component_field(&key, field_path).to_string(),
            value.clone(),
        );
    }
    let mut payload = acacia_binary::Table::new();
    payload.insert(
        acacia_node::file::COMPONENT_FIELDS_FIELD.to_string(),
        acacia_binary::Value::Table(encoded_fields),
    );
    Ok((
        key.descriptor_id().to_string(),
        acacia_binary::Value::Table(payload),
    ))
}

fn transform_data(transform: ModelTransform) -> TransformData3D {
    TransformData3D {
        position: transform.position,
        rotation: transform.rotation,
        scale: transform.scale,
    }
}

fn stable_node_uuid(asset_id: AssetId, fragment: &str) -> Uuid {
    Uuid::new_v5(
        &Uuid::NAMESPACE_URL,
        format!("acacia://node/{asset_id}#{fragment}").as_bytes(),
    )
}

#[cfg(test)]
#[path = "tests/node_build/mod.rs"]
mod tests;
