//! Derived node descriptors and codecs for the animation components.
//!
//! All nine animation node components register through
//! `#[derive(NodeComponent)]`. Field-group adapters keep their authored shapes
//! intact where those shapes differ from runtime storage: graph instances,
//! finite scalar inputs, length-authored buffers, named morph-weight entries
//! and ragdoll bone rows, whose bodies `with_entity_ref_rows` resolves.

use acacia_api_desc as desc;
use acacia_binary::{Table, Value};
use acacia_core::engine::EntityBits;
use acacia_core::{AssetId, Entity};
use acacia_loader::Handle;
use acacia_node::node_component::{field_error, group_key, with_entity_ref_rows};
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeComponentRegistry, NodeError};

use crate::components::{Animator3D, PoseOutput, SkeletonRef, SkinRef, TransformAnimationTarget3D};
use crate::graph::eval::GraphInstance;
use crate::graph::node::AnimationGraph3D;
use crate::morph::{MorphTargetRef, MorphWeights};
use crate::ragdoll::{RagdollBoneBinding, RagdollMapping3D};
use crate::skeleton::BoneTransform;
use crate::skinning::SkinningData;

/// The import scale occupies a single key, but not with the conversion `f32`'s
/// own leaf gives it: the authored number has to be finite. It multiplies every
/// bone-driven translation, so an infinity or a NaN would reach the transform
/// of every instantiated copy of the model instead of failing the node file
/// that carries it. A group is what owns a key whose authored form the field's
/// type does not describe, so the scale gets one of those.
///
/// A table without the key decodes to one, the scale that leaves an imported
/// transform at its authored size.
pub struct ImportScaleKey;

impl DescriptorFieldGroup for ImportScaleKey {
    type Value = f32;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![desc::field_descriptor!(
            field.to_string(),
            _display.to_string(),
            desc::FieldType::F32,
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        table.insert(field.to_string(), value.encode_field());
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let Some(value) = table.get(field) else {
            return Ok(1.0);
        };
        let Some(scale) = value
            .as_float()
            .or_else(|| value.as_integer().map(|value| value as f64))
        else {
            return Err(field_error(component, field, "must be a number"));
        };
        if !scale.is_finite() {
            return Err(field_error(component, field, "must be finite"));
        }
        Ok(scale as f32)
    }
}

pub(crate) struct FiniteF32Key;

impl DescriptorFieldGroup for FiniteF32Key {
    type Value = f32;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![desc::field_descriptor!(
            field.to_string(),
            _display.to_string(),
            desc::FieldType::F32,
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        table.insert(field.to_string(), value.encode_field());
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let Some(value) = table.get(field) else {
            return Ok(1.0);
        };
        let Some(number) = value
            .as_float()
            .or_else(|| value.as_integer().map(|value| value as f64))
        else {
            return Err(field_error(component, field, "must be a number"));
        };
        if !number.is_finite() {
            return Err(field_error(component, field, "must be finite"));
        }
        Ok(number as f32)
    }
}

pub(crate) struct AnimatorGraphKey;

impl DescriptorFieldGroup for AnimatorGraphKey {
    type Value = GraphInstance;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![field_descriptor(
            field,
            _display,
            desc::FieldType::AssetRef { asset_type: None },
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        table.insert(field.to_string(), value.graph_id().encode_field());
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let graph_id = group_key(component, field, table, AssetId::NIL)?;
        let mut graph_instance = GraphInstance::new(graph_id, 0);
        graph_instance.set_graph(Handle::<AnimationGraph3D>::new(graph_id));
        Ok(graph_instance)
    }
}

pub(crate) struct PoseBoneCountKey;

impl DescriptorFieldGroup for PoseBoneCountKey {
    type Value = Vec<BoneTransform>;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![field_descriptor(field, _display, desc::FieldType::U16)]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        table.insert(field.to_string(), Value::Integer(value.len() as i64));
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let bone_count = group_key::<u16>(component, field, table, 0)?;
        Ok(vec![BoneTransform::IDENTITY; bone_count as usize])
    }
}

pub(crate) struct SkinningBoneCountKey;

impl DescriptorFieldGroup for SkinningBoneCountKey {
    type Value = Vec<glam::Mat4>;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![field_descriptor(field, _display, desc::FieldType::U16)]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        table.insert(field.to_string(), Value::Integer(value.len() as i64));
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let bone_count = group_key::<u16>(component, field, table, 0)?;
        Ok(vec![glam::Mat4::IDENTITY; bone_count as usize])
    }
}

pub(crate) struct MorphWeightsTable;

impl DescriptorFieldGroup for MorphWeightsTable {
    type Value = Vec<(String, f32)>;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![desc::field_descriptor!(
            field.to_string(),
            _display.to_string(),
            desc::FieldType::Array {
                element: Box::new(desc::FieldType::Table {
                    fields: vec![
                        desc::field_descriptor!("Name".to_string(), "Name".to_string(), desc::FieldType::String,),
                        desc::field_descriptor!("Weight".to_string(), "Weight".to_string(), desc::FieldType::F32,),
                    ],
                }),
            },
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        let mut weights = Vec::with_capacity(value.len());
        for (name, weight) in value {
            let mut entry = Table::new();
            entry.insert("Name".to_string(), Value::String(name.clone()));
            entry.insert("Weight".to_string(), acacia_binary::f32_to_value(*weight));
            weights.push(Value::Table(entry));
        }
        table.insert(field.to_string(), Value::Array(weights));
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let Some(value) = table.get(field) else {
            return Ok(Vec::new());
        };
        let entries = value
            .as_array()
            .ok_or_else(|| field_error(component, field, "must be an array"))?;
        let mut weights = Vec::with_capacity(entries.len());
        for (index, value) in entries.iter().enumerate() {
            let entry_path = format!("{field}[{index}]");
            let entry = value
                .as_table()
                .ok_or_else(|| field_error(component, &entry_path, "must be a table"))?;
            let name_path = format!("{entry_path}.Name");
            let name = entry
                .get("Name")
                .and_then(Value::as_str)
                .ok_or_else(|| field_error(component, &name_path, "must be a string"))?;
            let weight_path = format!("{entry_path}.Weight");
            let weight = entry
                .get("Weight")
                .and_then(Value::as_float)
                .ok_or_else(|| field_error(component, &weight_path, "must be a float"))?;
            weights.push((name.to_string(), weight as f32));
        }
        Ok(weights)
    }
}

/// A ragdoll's bone rows: per row the skeleton bone, the rigid body it drives
/// and the share of the simulated pose it takes. The codec writes `Body` blank
/// and loads it as unassigned; [`register_ragdoll_mapping_3d_descriptor`] saves
/// and resolves it as the node it names.
pub(crate) struct RagdollBonesTable;

impl DescriptorFieldGroup for RagdollBonesTable {
    type Value = Vec<RagdollBoneBinding>;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        #[cfg(feature = "authoring")]
        let physics_weight = {
            let mut field = field_descriptor("PhysicsWeight", "Physics Weight", desc::FieldType::F32);
            field.default_value = Some(desc::DescriptorValue::new(1.0_f64));
            field
        };
        #[cfg(not(feature = "authoring"))]
        let physics_weight = field_descriptor("PhysicsWeight", "Physics Weight", desc::FieldType::F32);
        vec![desc::field_descriptor!(
            field.to_string(),
            _display.to_string(),
            desc::FieldType::Array {
                element: Box::new(desc::FieldType::Table {
                    fields: vec![
                        field_descriptor("BoneIndex", "Bone", desc::FieldType::U16),
                        field_descriptor("Body", "Body", desc::FieldType::EntityRef),
                        physics_weight,
                    ],
                }),
            },
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        let rows = value
            .iter()
            .map(|binding| {
                let mut row = Table::new();
                row.insert("BoneIndex".to_string(), binding.bone_index.encode_field());
                row.insert("Body".to_string(), Value::String(String::new()));
                row.insert("PhysicsWeight".to_string(), binding.physics_weight.encode_field());
                Value::Table(row)
            })
            .collect();
        table.insert(field.to_string(), Value::Array(rows));
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let Some(value) = table.get(field) else {
            return Ok(Vec::new());
        };
        let rows = value
            .as_array()
            .ok_or_else(|| field_error(component, field, "must be an array of tables"))?;
        rows.iter()
            .enumerate()
            .map(|(index, row)| {
                let row_path = format!("{field}[{index}]");
                let row = row
                    .as_table()
                    .ok_or_else(|| field_error(component, &row_path, "must be a table"))?;
                Ok(RagdollBoneBinding {
                    bone_index: row_key(component, &row_path, "BoneIndex", row, 0)?,
                    body: Entity::PLACEHOLDER,
                    physics_weight: row_key(component, &row_path, "PhysicsWeight", row, 1.0)?,
                })
            })
            .collect()
    }
}

/// One key of a table row, decoded with `{row_path}.{key}` as the path its
/// errors quote, or `default` when the row leaves the key out.
fn row_key<T: DescriptorField>(
    component: &str,
    row_path: &str,
    key: &str,
    row: &Table,
    default: T,
) -> Result<T, NodeError> {
    match row.get(key) {
        Some(value) => T::decode_field(component, &format!("{row_path}.{key}"), value),
        None => Ok(default),
    }
}

pub fn register_animation_node_descriptors(registry: &mut NodeComponentRegistry) {
    register_skeleton_ref_descriptor(registry);
    register_skin_ref_descriptor(registry);
    register_morph_target_ref_descriptor(registry);
    register_morph_weights_descriptor(registry);
    register_animator_3d_descriptor(registry);
    register_pose_output_descriptor(registry);
    register_skinning_data_descriptor(registry);
    register_transform_animation_target_3d_descriptor(registry);
    register_ragdoll_mapping_3d_descriptor(registry);
}

pub fn register_skeleton_ref_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(SkeletonRef::node_component_registration());
}

pub fn register_skin_ref_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(SkinRef::node_component_registration());
}

pub fn register_morph_target_ref_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(MorphTargetRef::node_component_registration());
}

pub fn register_morph_weights_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(MorphWeights::node_component_registration());
}

pub fn register_animator_3d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(Animator3D::node_component_registration());
}

pub fn register_pose_output_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(PoseOutput::node_component_registration());
}

pub fn register_skinning_data_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(SkinningData::node_component_registration());
}

pub fn register_transform_animation_target_3d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(TransformAnimationTarget3D::node_component_registration());
}

/// The ragdoll's registration, with each bone row's `Body` saved as the node
/// id of its rigid body and resolved to that node's entity on load.
pub fn register_ragdoll_mapping_3d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(with_entity_ref_rows::<RagdollMapping3D>(
        RagdollMapping3D::node_component_registration(),
        "Bones",
        "Body",
        |mapping, row| {
            mapping
                .bones()
                .get(row)
                .map(|binding| binding.body)
                .filter(|body| *body != Entity::PLACEHOLDER)
        },
        RagdollMapping3D::set_bone_body,
    ));
}

fn field_descriptor(name: &str, _display_name: &str, ty: desc::FieldType) -> desc::FieldDescriptor {
    desc::field_descriptor!(name.to_string(), _display_name.to_string(), ty)
}

#[cfg(test)]
#[path = "tests/node_descriptors/mod.rs"]
mod tests;
