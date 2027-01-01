//! Derived `.node` component descriptors and field-group adapters for the 2D
//! animation domain (`SpriteAnimator`, `Animator2D`, `SkeletonRenderer`,
//! `SkeletonShadowCaster`, `SocketAttachment2D`, `TransformAnimationTarget2D`,
//! `SkeletonCollider`, and `RagdollMapping2D`).

use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_binary::{Table, Value};
use acacia_core::{AssetId, ComponentTypeId, Vector2};
use acacia_loader::Handle;
use acacia_node::node_component::{field_error, with_entity_ref_rows, with_optional_entity_ref};
use acacia_node::{
    DescriptorField, DescriptorFieldGroup, NodeComponent, NodeComponentDescriptor, NodeComponentRegistry, NodeError,
};

use crate::animator::SpriteAnimator;
use crate::graph::AnimationGraph2D;
use crate::graph::eval::GraphInstance2D;
use crate::physics_sync::{RagdollBoneEntry2D, RagdollMapping2D, SkeletonCollider};
use crate::renderer::{SkeletonRenderer, SkeletonShadowCaster};
use crate::skeletal_animator::Animator2D;
use crate::sockets::SocketAttachment2D;
use crate::transform_target::TransformAnimationTarget2D;

#[cfg(feature = "authoring")]
fn field_descriptor(name: &str, display: &str, ty: desc::FieldType) -> desc::FieldDescriptor {
    desc::FieldDescriptor::new(name, ty).with_display_name(display)
}

#[cfg(not(feature = "authoring"))]
fn field_descriptor(name: &str, _: &str, ty: desc::FieldType) -> desc::FieldDescriptor {
    desc::FieldDescriptor::new(name, ty)
}

fn decode_finite_f32(component: &str, field: &str, table: &Table, default: f32) -> Result<f32, NodeError> {
    let Some(value) = table.get(field) else {
        return Ok(default);
    };
    let Some(number) = value.as_float().or_else(|| value.as_integer().map(|v| v as f64)) else {
        return Err(field_error(component, field, "must be a number"));
    };
    let result = number as f32;
    if !result.is_finite() {
        return Err(field_error(component, field, "must be finite"));
    }
    Ok(result)
}

fn decode_finite_vec2(component: &str, field: &str, table: &Table, default: Vector2) -> Result<Vector2, NodeError> {
    let Some(value) = table.get(field) else {
        return Ok(default);
    };
    let pair = <[f32; 2]>::decode_field(component, field, value)?;
    let vec = Vector2::new(pair[0], pair[1]);
    if !vec.is_finite() {
        return Err(field_error(component, field, "must contain finite coordinates"));
    }
    Ok(vec)
}

/// Single-key finite `f32` adapter defaulting to `1.0` (used by
/// [`TransformAnimationTarget2D::import_scale`]).
pub(crate) struct ImportScaleKey;

impl DescriptorFieldGroup for ImportScaleKey {
    type Value = f32;

    fn group_fields(field: &str, display: &str) -> Vec<desc::FieldDescriptor> {
        vec![field_descriptor(field, display, desc::FieldType::F32)]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        table.insert(field.to_string(), value.encode_field());
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        decode_finite_f32(component, field, table, 1.0)
    }
}

/// Single-key finite `f32` adapter defaulting to `0.0`.
pub(crate) struct FiniteF32ZeroKey;

impl DescriptorFieldGroup for FiniteF32ZeroKey {
    type Value = f32;

    fn group_fields(field: &str, display: &str) -> Vec<desc::FieldDescriptor> {
        vec![field_descriptor(field, display, desc::FieldType::F32)]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        table.insert(field.to_string(), value.encode_field());
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        decode_finite_f32(component, field, table, 0.0)
    }
}

/// Single-key non-negative finite `f32` adapter defaulting to `0.25` seconds
/// for [`RagdollMapping2D::blend_duration`].
pub(crate) struct BlendDurationKey;

impl DescriptorFieldGroup for BlendDurationKey {
    type Value = f32;

    fn group_fields(field: &str, display: &str) -> Vec<desc::FieldDescriptor> {
        vec![field_descriptor(field, display, desc::FieldType::F32)]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        table.insert(field.to_string(), value.encode_field());
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let value = decode_finite_f32(component, field, table, 0.25)?;
        if value < 0.0 {
            return Err(field_error(component, field, "must be finite and not negative"));
        }
        Ok(if value == 0.0 { 0.0 } else { value })
    }
}

/// Single-key finite `Vector2` adapter defaulting to `Vector2::ZERO`.
pub(crate) struct FiniteVec2ZeroKey;

impl DescriptorFieldGroup for FiniteVec2ZeroKey {
    type Value = Vector2;

    fn group_fields(field: &str, display: &str) -> Vec<desc::FieldDescriptor> {
        vec![field_descriptor(field, display, desc::FieldType::Vec2)]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        table.insert(field.to_string(), [value.x, value.y].encode_field());
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        decode_finite_vec2(component, field, table, Vector2::ZERO)
    }
}

/// Single-key finite `Vector2` adapter defaulting to `Vector2::ONE`.
pub(crate) struct FiniteVec2OneKey;

impl DescriptorFieldGroup for FiniteVec2OneKey {
    type Value = Vector2;

    fn group_fields(field: &str, display: &str) -> Vec<desc::FieldDescriptor> {
        vec![field_descriptor(field, display, desc::FieldType::Vec2)]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        table.insert(field.to_string(), [value.x, value.y].encode_field());
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        decode_finite_vec2(component, field, table, Vector2::ONE)
    }
}

/// Authored table rows for [`RagdollMapping2D::bones`].
///
/// Pure codec encoding writes `Body` blank and decoding leaves `body_entity` as
/// `None`; [`register_ragdoll_mapping_2d_descriptor`] wraps the registration
/// with [`with_entity_ref_rows`] to serialize and resolve node UUIDs.
pub(crate) struct RagdollBonesTable2D;

impl DescriptorFieldGroup for RagdollBonesTable2D {
    type Value = Vec<RagdollBoneEntry2D>;

    fn group_fields(field: &str, display: &str) -> Vec<desc::FieldDescriptor> {
        vec![field_descriptor(
            field,
            display,
            desc::FieldType::Array {
                element: Box::new(desc::FieldType::Table {
                    fields: vec![
                        field_descriptor("BoneName", "Bone Name", desc::FieldType::String),
                        field_descriptor("Body", "Body", desc::FieldType::EntityRef),
                        field_descriptor("PhysicsWeight", "Physics Weight", desc::FieldType::F32),
                    ],
                }),
            },
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        let rows = value
            .iter()
            .map(|entry| {
                let mut row = Table::new();
                row.insert("BoneName".to_string(), entry.bone_name.encode_field());
                row.insert("Body".to_string(), Value::String(String::new()));
                row.insert("PhysicsWeight".to_string(), entry.physics_weight.encode_field());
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
                let bone_name = match row.get("BoneName") {
                    Some(v) => String::decode_field(component, &format!("{row_path}.BoneName"), v)?,
                    None => String::new(),
                };
                let weight_path = format!("{row_path}.PhysicsWeight");
                let physics_weight = match row.get("PhysicsWeight") {
                    Some(v) => f32::decode_field(component, &weight_path, v)?,
                    None => 1.0,
                };
                if !physics_weight.is_finite() || !(0.0..=1.0).contains(&physics_weight) {
                    return Err(field_error(
                        component,
                        &weight_path,
                        "must be finite and between 0 and 1",
                    ));
                }
                Ok(RagdollBoneEntry2D {
                    bone_name,
                    body_entity: None,
                    physics_weight,
                })
            })
            .collect()
    }
}

/// Single-key `.node` adapter for [`Animator2D::graph_instance`], defaulting to
/// an unbound nil handle when `"Graph"` is omitted.
pub(crate) struct Animator2DGraphKey;

impl DescriptorFieldGroup for Animator2DGraphKey {
    type Value = GraphInstance2D;

    fn group_fields(field: &str, display: &str) -> Vec<desc::FieldDescriptor> {
        let asset_type = desc::DescriptorKey::new(<AnimationGraph2D as acacia_core::Asset>::TYPE_NAME)
            .ok()
            .map(desc::DescriptorRef::new);
        vec![field_descriptor(
            field,
            display,
            desc::FieldType::AssetRef { asset_type },
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        table.insert(field.to_string(), value.graph.encode_field());
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let Some(value) = table.get(field) else {
            return Ok(GraphInstance2D::new(AssetId::NIL, 0));
        };
        let handle = Handle::<AnimationGraph2D>::decode_field(component, field, value)?;
        Ok(GraphInstance2D::from_handle(handle, 0))
    }
}

/// Registers every node component descriptor owned by `acacia-animation2d`.
pub fn register_animation_2d_node_descriptors(registry: &mut NodeComponentRegistry) {
    register_sprite_animator_descriptor(registry);
    register_animator_2d_descriptor(registry);
    register_skeleton_renderer_descriptor(registry);
    register_skeleton_shadow_caster_descriptor(registry);
    register_socket_attachment_2d_descriptor(registry);
    register_transform_animation_target_2d_descriptor(registry);
    register_skeleton_collider_descriptor(registry);
    register_ragdoll_mapping_2d_descriptor(registry);
}

/// Register the node descriptor and codecs for [`SpriteAnimator`].
pub fn register_sprite_animator_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(SpriteAnimator::node_component_registration());
}

/// Register the node descriptor and codecs for [`Animator2D`].
pub fn register_animator_2d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(Animator2D::node_component_registration());
}

/// Register the node descriptor and validated codecs for [`SkeletonRenderer`].
pub fn register_skeleton_renderer_descriptor(registry: &mut NodeComponentRegistry) {
    let deserialize = Arc::new(|world: &mut acacia_ecs::World, entity, value: &acacia_binary::Value| {
        let renderer = crate::renderer::component::decode_validated_skeleton_renderer(value)?;
        world.add_component(entity, renderer);
        Ok(())
    });
    let registration = NodeComponentDescriptor::with_component_descriptor(
        SkeletonRenderer::COMPONENT_NAME,
        SkeletonRenderer::component_descriptor(),
        ComponentTypeId::of::<SkeletonRenderer>(),
        deserialize,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let registration = acacia_node::node_component::with_authoring_codecs::<SkeletonRenderer>(registration);
    registry.register_custom(registration);
}

/// Register the node descriptor and codecs for [`SkeletonShadowCaster`].
pub fn register_skeleton_shadow_caster_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(SkeletonShadowCaster::node_component_registration());
}

/// Register the node descriptor and codecs for [`SocketAttachment2D`],
/// resolving and serializing `Source` against `World`'s persistent UUID table.
pub fn register_socket_attachment_2d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(with_optional_entity_ref::<SocketAttachment2D>(
        SocketAttachment2D::node_component_registration(),
        "Source",
        SocketAttachment2D::source,
        SocketAttachment2D::set_source,
    ));
}

/// Register the node descriptor and codecs for [`TransformAnimationTarget2D`].
pub fn register_transform_animation_target_2d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(TransformAnimationTarget2D::node_component_registration());
}

/// Register the node descriptor and codecs for [`SkeletonCollider`],
/// resolving and serializing `Source` against `World`'s persistent UUID table.
pub fn register_skeleton_collider_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(with_optional_entity_ref::<SkeletonCollider>(
        SkeletonCollider::node_component_registration(),
        "Source",
        SkeletonCollider::source,
        SkeletonCollider::set_source,
    ));
}

/// Register the node descriptor and codecs for [`RagdollMapping2D`],
/// resolving and serializing each `Bones[i].Body` entry via `with_entity_ref_rows`.
pub fn register_ragdoll_mapping_2d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(with_entity_ref_rows::<RagdollMapping2D>(
        RagdollMapping2D::node_component_registration(),
        "Bones",
        "Body",
        |mapping, row| mapping.bones().get(row).and_then(|entry| entry.body_entity),
        RagdollMapping2D::set_bone_body,
    ));
}

#[cfg(test)]
#[path = "tests/node_descriptors/mod.rs"]
mod tests;
