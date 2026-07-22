use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::{AssetId, ComponentTypeId};
use acacia_loader::Handle;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};

use crate::components::{Animator3D, PoseOutput, SkeletonRef, SkinRef, TransformAnimationTarget3D};
use crate::graph::node::CompiledAnimationGraph;
use crate::graph::parameter::ParameterLayout;
use crate::morph::{MorphTargetData, MorphTargetRef, MorphWeights};
use crate::skeleton::Skeleton;
use crate::skinning::{Skin, SkinningData};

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

pub fn register_skeleton_ref_descriptor(registry: &mut NodeComponentRegistry) {
    let schema_name: &'static str = "SkeletonRef";
    let type_id = ComponentTypeId::of::<SkeletonRef>();

    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let component = world.get_component::<SkeletonRef>(entity)?;
        Some(asset_table("Skeleton", component.skeleton.id()))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(move |world, entity, value| {
        let table = table_value(schema_name, value)?;
        let skeleton = parse_asset_id_field(schema_name, table, "Skeleton", AssetId::NIL)?;
        world.add_component(
            entity,
            SkeletonRef {
                skeleton: Handle::<Skeleton>::new(skeleton),
            },
        );
        Ok(())
    });

    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        schema_name,
        animation_descriptor(
            "SkeletonRef",
            "Skeleton Ref",
            desc::ComponentClassification::authoring(),
            vec![asset_ref_field("Skeleton", "Skeleton")],
        ),
        type_id,
        serialize_fn,
        deserialize_fn,
        Some(Arc::new(|| asset_table("Skeleton", AssetId::NIL))),
        Vec::new(),
    ));
}

pub fn register_skin_ref_descriptor(registry: &mut NodeComponentRegistry) {
    let schema_name: &'static str = "SkinRef";
    let type_id = ComponentTypeId::of::<SkinRef>();

    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let component = world.get_component::<SkinRef>(entity)?;
        Some(asset_table("Skin", component.skin.id()))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(move |world, entity, value| {
        let table = table_value(schema_name, value)?;
        let skin = parse_asset_id_field(schema_name, table, "Skin", AssetId::NIL)?;
        world.add_component(
            entity,
            SkinRef {
                skin: Handle::<Skin>::new(skin),
            },
        );
        Ok(())
    });

    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        schema_name,
        animation_descriptor(
            "SkinRef",
            "Skin Ref",
            desc::ComponentClassification::authoring(),
            vec![asset_ref_field("Skin", "Skin")],
        ),
        type_id,
        serialize_fn,
        deserialize_fn,
        Some(Arc::new(|| asset_table("Skin", AssetId::NIL))),
        Vec::new(),
    ));
}

pub fn register_morph_target_ref_descriptor(registry: &mut NodeComponentRegistry) {
    let schema_name: &'static str = "MorphTargetRef";
    let type_id = ComponentTypeId::of::<MorphTargetRef>();

    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let component = world.get_component::<MorphTargetRef>(entity)?;
        Some(asset_table("Morphs", component.morphs.id()))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(move |world, entity, value| {
        let table = table_value(schema_name, value)?;
        let morphs = parse_asset_id_field(schema_name, table, "Morphs", AssetId::NIL)?;
        world.add_component(
            entity,
            MorphTargetRef {
                morphs: Handle::<MorphTargetData>::new(morphs),
            },
        );
        Ok(())
    });

    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        schema_name,
        animation_descriptor(
            "MorphTargetRef",
            "Morph Target Ref",
            desc::ComponentClassification::authoring(),
            vec![asset_ref_field("Morphs", "Morphs")],
        ),
        type_id,
        serialize_fn,
        deserialize_fn,
        Some(Arc::new(|| asset_table("Morphs", AssetId::NIL))),
        Vec::new(),
    ));
}

pub fn register_morph_weights_descriptor(registry: &mut NodeComponentRegistry) {
    let schema_name: &'static str = "MorphWeights";
    let type_id = ComponentTypeId::of::<MorphWeights>();

    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let component = world.get_component::<MorphWeights>(entity)?;
        let mut weights = acacia_binary::Table::new();
        for (name, weight) in &component.weights {
            weights.insert(name.clone(), acacia_binary::Value::Float(*weight as f64));
        }
        let mut table = acacia_binary::Table::new();
        table.insert("Weights".to_string(), acacia_binary::Value::Table(weights));
        Some(acacia_binary::Value::Table(table))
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

    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        schema_name,
        animation_descriptor(
            "MorphWeights",
            "Morph Weights",
            desc::ComponentClassification::hidden_serializable(),
            vec![],
        ),
        type_id,
        serialize_fn,
        deserialize_fn,
        Some(Arc::new(|| {
            let mut table = acacia_binary::Table::new();
            table.insert(
                "Weights".to_string(),
                acacia_binary::Value::Table(acacia_binary::Table::new()),
            );
            acacia_binary::Value::Table(table)
        })),
        Vec::new(),
    ));
}

pub fn register_animator3d_descriptor(registry: &mut NodeComponentRegistry) {
    let schema_name: &'static str = "Animator3D";
    let type_id = ComponentTypeId::of::<Animator3D>();

    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let animator = world.get_component::<Animator3D>(entity)?;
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
        Some(acacia_binary::Value::Table(table))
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

    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        schema_name,
        animation_descriptor(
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
        serialize_fn,
        deserialize_fn,
        Some(Arc::new(default_animator_table)),
        Vec::new(),
    ));
}

pub fn register_pose_output_descriptor(registry: &mut NodeComponentRegistry) {
    let schema_name: &'static str = "PoseOutput";
    let type_id = ComponentTypeId::of::<PoseOutput>();

    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let component = world.get_component::<PoseOutput>(entity)?;
        Some(bone_count_table(component.local_transforms.len()))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(move |world, entity, value| {
        let table = table_value(schema_name, value)?;
        let bone_count = integer_field(schema_name, table, "BoneCount", 0, u16::MAX as i64)? as u16;
        world.add_component(entity, PoseOutput::new(bone_count));
        Ok(())
    });

    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        schema_name,
        animation_descriptor(
            "PoseOutput",
            "Pose Output",
            desc::ComponentClassification::hidden_serializable(),
            vec![field("BoneCount", "Bone Count", desc::FieldType::U32)],
        ),
        type_id,
        serialize_fn,
        deserialize_fn,
        Some(Arc::new(|| bone_count_table(0))),
        Vec::new(),
    ));
}

pub fn register_skinning_data_descriptor(registry: &mut NodeComponentRegistry) {
    let schema_name: &'static str = "SkinningData";
    let type_id = ComponentTypeId::of::<SkinningData>();

    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let component = world.get_component::<SkinningData>(entity)?;
        Some(bone_count_table(component.matrices.len()))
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

    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        schema_name,
        animation_descriptor(
            "SkinningData",
            "Skinning Data",
            desc::ComponentClassification::hidden_serializable(),
            vec![field("BoneCount", "Bone Count", desc::FieldType::U32)],
        ),
        type_id,
        serialize_fn,
        deserialize_fn,
        Some(Arc::new(|| bone_count_table(0))),
        Vec::new(),
    ));
}

pub fn register_transform_animation_target_3d_descriptor(registry: &mut NodeComponentRegistry) {
    let schema_name: &'static str = "TransformAnimationTarget3D";
    let type_id = ComponentTypeId::of::<TransformAnimationTarget3D>();

    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let component = world.get_component::<TransformAnimationTarget3D>(entity)?;
        let mut table = acacia_binary::Table::new();
        table.insert(
            "BoneIndex".to_string(),
            acacia_binary::Value::Integer(component.bone_index as i64),
        );
        table.insert(
            "ImportScale".to_string(),
            acacia_binary::Value::Float(component.import_scale as f64),
        );
        Some(acacia_binary::Value::Table(table))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(move |world, entity, value| {
        let table = table_value(schema_name, value)?;
        let bone_index = integer_field(schema_name, table, "BoneIndex", 0, u16::MAX as i64)? as u16;
        let import_scale = f32_field(schema_name, table, "ImportScale", 1.0)?;
        world.add_component(
            entity,
            TransformAnimationTarget3D {
                bone_index,
                import_scale,
            },
        );
        Ok(())
    });

    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        schema_name,
        animation_descriptor(
            "TransformAnimationTarget3D",
            "Transform Animation Target 3D",
            desc::ComponentClassification::hidden_serializable(),
            vec![
                field("BoneIndex", "Bone Index", desc::FieldType::U32),
                field("ImportScale", "Import Scale", desc::FieldType::F32),
            ],
        ),
        type_id,
        serialize_fn,
        deserialize_fn,
        Some(Arc::new(|| {
            let mut table = acacia_binary::Table::new();
            table.insert("BoneIndex".to_string(), acacia_binary::Value::Integer(0));
            table.insert("ImportScale".to_string(), acacia_binary::Value::Float(1.0));
            acacia_binary::Value::Table(table)
        })),
        Vec::new(),
    ));
}

fn animation_descriptor(
    name: &'static str,
    display_name: &'static str,
    classification: desc::ComponentClassification,
    fields: Vec<desc::FieldDescriptor>,
) -> desc::ComponentDescriptor {
    let mut descriptor = desc::ComponentDescriptor::new(
        desc::DescriptorKey::new(format!("acacia.animation.{name}")).unwrap(),
        name,
        display_name,
        desc::ComponentCategory::Animation,
        classification,
        // These components drive or consume 3D transforms and render data.
        desc::ComponentDimension::Requires3D,
    );
    descriptor.fields = fields;
    descriptor
}

fn field(
    name: &'static str,
    display_name: &'static str,
    ty: desc::FieldType,
) -> desc::FieldDescriptor {
    desc::FieldDescriptor::new(name, display_name, ty)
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

fn asset_table(field: &'static str, asset: AssetId) -> acacia_binary::Value {
    let mut table = acacia_binary::Table::new();
    table.insert(
        field.to_string(),
        acacia_binary::Value::String(asset.to_string()),
    );
    acacia_binary::Value::Table(table)
}

fn bone_count_table(bone_count: usize) -> acacia_binary::Value {
    let mut table = acacia_binary::Table::new();
    table.insert(
        "BoneCount".to_string(),
        acacia_binary::Value::Integer(bone_count as i64),
    );
    acacia_binary::Value::Table(table)
}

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
