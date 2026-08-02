//! Node descriptors and codecs for the animation components.
//!
//! The four components whose authored keys are their own field list —
//! `SkeletonRef`, `SkinRef`, `MorphTargetRef` and `TransformAnimationTarget3D`
//! — are described by `#[derive(NodeComponent)]` on the component, and only the
//! one shape a field's type cannot carry stays here, as [`ImportScaleKey`].
//!
//! The other four still hand-write their descriptor, encoder and decoder,
//! because what they author is not what they store. `Animator3D` authors a
//! graph asset its decoder turns into a graph instance and a parameter layout;
//! `PoseOutput` and `SkinningData` author a bone count that is the length of the
//! buffer they hold, not a field of their own; and `MorphWeights` authors a
//! nested table keyed by morph target name.

use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_binary::Table;
use acacia_core::{AssetId, ComponentTypeId};
use acacia_loader::Handle;
use acacia_node::node_component::field_error;
use acacia_node::{
    DescriptorField, DescriptorFieldGroup, NodeComponentDescriptor, NodeComponentRegistry,
    NodeError,
};

use crate::components::{Animator3D, PoseOutput, SkeletonRef, SkinRef, TransformAnimationTarget3D};
use crate::graph::node::CompiledAnimationGraph;
use crate::graph::parameter::ParameterLayout;
use crate::morph::{MorphTargetRef, MorphWeights};
use crate::skinning::SkinningData;

macro_rules! animation_descriptor {
    ($name:expr, $display_name:expr, $classification:expr, $fields:expr $(,)?) => {{
        let name = $name;
        let mut descriptor = desc::component_descriptor!(
            desc::DescriptorKey::new(format!("acacia.animation.{name}")).unwrap(),
            name,
            $display_name,
            desc::ComponentCategory::Animation,
            $classification,
            desc::ComponentDimension::Requires3D,
        );
        descriptor.fields = $fields;
        descriptor
    }};
}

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

pub fn register_animation_node_descriptors(registry: &mut NodeComponentRegistry) {
    register_skeleton_ref_descriptor(registry);
    register_skin_ref_descriptor(registry);
    register_morph_target_ref_descriptor(registry);
    register_morph_weights_descriptor(registry);
    register_animator3d_descriptor(registry);
    register_pose_output_descriptor(registry);
    register_skinning_data_descriptor(registry);
    register_transform_animation_target_3d_descriptor(registry);
}

/// Register the node descriptor and codecs for `SkeletonRef`.
///
/// The four derived registrars only hand the registration to the registry;
/// `#[derive(NodeComponent)]` on the component builds it from the field list.
pub fn register_skeleton_ref_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(SkeletonRef::node_component_registration());
}

/// Register the node descriptor and codecs for `SkinRef`.
pub fn register_skin_ref_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(SkinRef::node_component_registration());
}

/// Register the node descriptor and codecs for `MorphTargetRef`.
pub fn register_morph_target_ref_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(MorphTargetRef::node_component_registration());
}

pub fn register_morph_weights_descriptor(registry: &mut NodeComponentRegistry) {
    let schema_name: &'static str = "MorphWeights";
    let type_id = ComponentTypeId::of::<MorphWeights>();

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let Some(component) = world.get_component::<MorphWeights>(entity) else {
            return Ok(None);
        };
        let mut weights = acacia_binary::Table::new();
        for (name, weight) in &component.weights {
            weights.insert(name.clone(), acacia_binary::Value::Float(*weight as f64));
        }
        let mut table = acacia_binary::Table::new();
        table.insert("Weights".to_string(), acacia_binary::Value::Table(weights));
        Ok(Some(acacia_binary::Value::Table(table)))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(move |world, entity, value| {
        let table = table_value(schema_name, value)?;
        let mut weights = Vec::new();
        if let Some(value) = table.get("Weights") {
            let Some(entries) = value.as_table() else {
                return Err(NodeError::ComponentDeserialize {
                    component: schema_name.to_string(),
                    message: "field 'Weights' must be a table".to_string(),
                });
            };
            for (name, value) in entries {
                let Some(weight) = value.as_float() else {
                    return Err(NodeError::ComponentDeserialize {
                        component: schema_name.to_string(),
                        message: format!("morph weight '{name}' must be a float"),
                    });
                };
                weights.push((name.clone(), weight as f32));
            }
        }
        world.add_component(entity, MorphWeights { weights });
        Ok(())
    });

    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        schema_name,
        animation_descriptor!(
            "MorphWeights",
            "Morph Weights",
            desc::ComponentClassification::hidden_serializable(),
            vec![],
        ),
        type_id,
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let descriptor = descriptor.with_authoring(
        serialize_fn,
        Some(Arc::new(|| {
            let mut table = acacia_binary::Table::new();
            table.insert(
                "Weights".to_string(),
                acacia_binary::Value::Table(acacia_binary::Table::new()),
            );
            Ok(acacia_binary::Value::Table(table))
        })),
    );
    registry.register_custom(descriptor);
}

pub fn register_animator3d_descriptor(registry: &mut NodeComponentRegistry) {
    let schema_name: &'static str = "Animator3D";
    let type_id = ComponentTypeId::of::<Animator3D>();

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let Some(animator) = world.get_component::<Animator3D>(entity) else {
            return Ok(None);
        };
        let mut table = acacia_binary::Table::new();
        table.insert(
            "Graph".to_string(),
            acacia_binary::Value::String(animator.graph_instance.graph_id().to_string()),
        );
        table.insert(
            "Speed".to_string(),
            acacia_binary::Value::Float(animator.speed as f64),
        );
        table.insert(
            "Enabled".to_string(),
            acacia_binary::Value::Boolean(animator.enabled),
        );
        table.insert(
            "LodLevel".to_string(),
            acacia_binary::Value::Integer(animator.lod_level as i64),
        );
        Ok(Some(acacia_binary::Value::Table(table)))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(move |world, entity, value| {
        let table = table_value(schema_name, value)?;
        let graph = parse_asset_id_field(schema_name, table, "Graph", AssetId::NIL)?;
        let speed = f32_field(schema_name, table, "Speed", 1.0)?;
        let enabled = bool_field(schema_name, table, "Enabled", true)?;
        let lod_level = integer_field(schema_name, table, "LodLevel", 0, u8::MAX as i64)? as u8;
        let mut animator = Animator3D::new(graph, 0, &ParameterLayout::default());
        animator.set_graph_handle(Handle::<CompiledAnimationGraph>::new(graph));
        animator.speed = speed;
        animator.enabled = enabled;
        animator.lod_level = lod_level;
        world.add_component(entity, animator);
        Ok(())
    });

    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        schema_name,
        animation_descriptor!(
            "Animator3D",
            "Animator3D",
            desc::ComponentClassification::authoring(),
            vec![
                asset_ref_field("Graph", "Graph"),
                field("Speed", "Speed", desc::FieldType::F32),
                field("Enabled", "Enabled", desc::FieldType::Bool),
                field("LodLevel", "LOD Level", desc::FieldType::U32),
            ],
        ),
        type_id,
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let descriptor = descriptor.with_authoring(
        serialize_fn,
        Some(Arc::new(|| Ok(default_animator_table()))),
    );
    registry.register_custom(descriptor);
}

pub fn register_pose_output_descriptor(registry: &mut NodeComponentRegistry) {
    let schema_name: &'static str = "PoseOutput";
    let type_id = ComponentTypeId::of::<PoseOutput>();

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let Some(component) = world.get_component::<PoseOutput>(entity) else {
            return Ok(None);
        };
        Ok(Some(bone_count_table(component.local_transforms.len())))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(move |world, entity, value| {
        let table = table_value(schema_name, value)?;
        let bone_count = integer_field(schema_name, table, "BoneCount", 0, u16::MAX as i64)? as u16;
        world.add_component(entity, PoseOutput::new(bone_count));
        Ok(())
    });

    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        schema_name,
        animation_descriptor!(
            "PoseOutput",
            "Pose Output",
            desc::ComponentClassification::hidden_serializable(),
            vec![field("BoneCount", "Bone Count", desc::FieldType::U32)],
        ),
        type_id,
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let descriptor =
        descriptor.with_authoring(serialize_fn, Some(Arc::new(|| Ok(bone_count_table(0)))));
    registry.register_custom(descriptor);
}

pub fn register_skinning_data_descriptor(registry: &mut NodeComponentRegistry) {
    let schema_name: &'static str = "SkinningData";
    let type_id = ComponentTypeId::of::<SkinningData>();

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let Some(component) = world.get_component::<SkinningData>(entity) else {
            return Ok(None);
        };
        Ok(Some(bone_count_table(component.matrices.len())))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(move |world, entity, value| {
        let table = table_value(schema_name, value)?;
        let bone_count =
            integer_field(schema_name, table, "BoneCount", 0, u16::MAX as i64)? as usize;
        world.add_component(
            entity,
            SkinningData {
                matrices: vec![glam::Mat4::IDENTITY; bone_count],
            },
        );
        Ok(())
    });

    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        schema_name,
        animation_descriptor!(
            "SkinningData",
            "Skinning Data",
            desc::ComponentClassification::hidden_serializable(),
            vec![field("BoneCount", "Bone Count", desc::FieldType::U32)],
        ),
        type_id,
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let descriptor =
        descriptor.with_authoring(serialize_fn, Some(Arc::new(|| Ok(bone_count_table(0)))));
    registry.register_custom(descriptor);
}

/// Register the node descriptor and codecs for `TransformAnimationTarget3D`.
pub fn register_transform_animation_target_3d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(TransformAnimationTarget3D::node_component_registration());
}

fn field(
    name: &'static str,
    _display_name: &'static str,
    ty: desc::FieldType,
) -> desc::FieldDescriptor {
    desc::field_descriptor!(name, _display_name, ty)
}

fn asset_ref_field(name: &'static str, display_name: &'static str) -> desc::FieldDescriptor {
    field(
        name,
        display_name,
        desc::FieldType::AssetRef { asset_type: None },
    )
}

fn table_value<'a>(
    component: &'static str,
    value: &'a acacia_binary::Value,
) -> Result<&'a acacia_binary::Table, NodeError> {
    value
        .as_table()
        .ok_or_else(|| NodeError::ComponentDeserialize {
            component: component.to_string(),
            message: "expected value table".to_string(),
        })
}

fn parse_asset_id_field(
    component: &'static str,
    table: &acacia_binary::Table,
    name: &str,
    default: AssetId,
) -> Result<AssetId, NodeError> {
    let Some(value) = table.get(name) else {
        return Ok(default);
    };
    let Some(text) = value.as_str() else {
        return Err(NodeError::ComponentDeserialize {
            component: component.to_string(),
            message: format!("field '{name}' must be an asset id string"),
        });
    };
    text.parse::<AssetId>()
        .map_err(|err| NodeError::ComponentDeserialize {
            component: component.to_string(),
            message: format!("field '{name}' must be a valid asset id: {err}"),
        })
}

fn bool_field(
    component: &'static str,
    table: &acacia_binary::Table,
    name: &str,
    default: bool,
) -> Result<bool, NodeError> {
    match table.get(name) {
        Some(acacia_binary::Value::Boolean(value)) => Ok(*value),
        Some(_) => Err(NodeError::ComponentDeserialize {
            component: component.to_string(),
            message: format!("field '{name}' must be a boolean"),
        }),
        None => Ok(default),
    }
}

fn f32_field(
    component: &'static str,
    table: &acacia_binary::Table,
    name: &str,
    default: f32,
) -> Result<f32, NodeError> {
    let Some(value) = table.get(name) else {
        return Ok(default);
    };
    let Some(value) = value
        .as_float()
        .or_else(|| value.as_integer().map(|value| value as f64))
    else {
        return Err(NodeError::ComponentDeserialize {
            component: component.to_string(),
            message: format!("field '{name}' must be a number"),
        });
    };
    if !value.is_finite() {
        return Err(NodeError::ComponentDeserialize {
            component: component.to_string(),
            message: format!("field '{name}' must be finite"),
        });
    }
    Ok(value as f32)
}

fn integer_field(
    component: &'static str,
    table: &acacia_binary::Table,
    name: &str,
    default: i64,
    max: i64,
) -> Result<i64, NodeError> {
    let Some(value) = table.get(name) else {
        return Ok(default);
    };
    let Some(value) = value.as_integer() else {
        return Err(NodeError::ComponentDeserialize {
            component: component.to_string(),
            message: format!("field '{name}' must be an integer"),
        });
    };
    if !(0..=max).contains(&value) {
        return Err(NodeError::ComponentDeserialize {
            component: component.to_string(),
            message: format!("field '{name}' must be between 0 and {max}"),
        });
    }
    Ok(value)
}

#[cfg(any(feature = "authoring", test))]
fn bone_count_table(bone_count: usize) -> acacia_binary::Value {
    let mut table = acacia_binary::Table::new();
    table.insert(
        "BoneCount".to_string(),
        acacia_binary::Value::Integer(bone_count as i64),
    );
    acacia_binary::Value::Table(table)
}

#[cfg(any(feature = "authoring", test))]
fn default_animator_table() -> acacia_binary::Value {
    let mut table = acacia_binary::Table::new();
    table.insert(
        "Graph".to_string(),
        acacia_binary::Value::String(AssetId::NIL.to_string()),
    );
    table.insert("Speed".to_string(), acacia_binary::Value::Float(1.0));
    table.insert("Enabled".to_string(), acacia_binary::Value::Boolean(true));
    table.insert("LodLevel".to_string(), acacia_binary::Value::Integer(0));
    acacia_binary::Value::Table(table)
}

#[cfg(test)]
mod tests;
