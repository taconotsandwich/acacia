use super::*;
use acacia_ecs::World;
use acacia_node::node_component::equivalence::{descriptor_report, value_report};
use acacia_node::NodeComponent;

/// The `DescriptorId` and every `FieldId` of the four derived components,
/// spelled out.
///
/// These UUIDs are a cross-process contract: baked node files, the model
/// importer and the managed side address these components and their fields by
/// them. They are the values the hand-written descriptors produced before the
/// derive replaced them, so a change to a descriptor key, a field name or the
/// field order that would silently re-seed them fails here instead.
const SKELETON_REF_DESCRIPTOR_PIN: &str = "\
component SkeletonRef
key acacia.animation.SkeletonRef
id dc631630-2952-5037-abf9-7a4bcaee093c
display Skeleton Ref
category Animation
classification ComponentClassification { authoring: true, runtime_only: false, hidden: false, serializable: true, script_visible: true }
dimension Requires3D
required 0
layout_hash None
field 0 Skeleton
  id e4633d69-195e-5535-b205-2e6cf12a9e11
  type AssetRef { asset_type: None }
  display Skeleton
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
";

const SKIN_REF_DESCRIPTOR_PIN: &str = "\
component SkinRef
key acacia.animation.SkinRef
id 9327eabc-e931-535d-88ea-5f674166172e
display Skin Ref
category Animation
classification ComponentClassification { authoring: true, runtime_only: false, hidden: false, serializable: true, script_visible: true }
dimension Requires3D
required 0
layout_hash None
field 0 Skin
  id 601c33f8-9b9c-5f74-a1bf-060ab706a9b4
  type AssetRef { asset_type: None }
  display Skin
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
";

const MORPH_TARGET_REF_DESCRIPTOR_PIN: &str = "\
component MorphTargetRef
key acacia.animation.MorphTargetRef
id 21995510-b407-59f2-9f27-7d16d9a57b8c
display Morph Target Ref
category Animation
classification ComponentClassification { authoring: true, runtime_only: false, hidden: false, serializable: true, script_visible: true }
dimension Requires3D
required 0
layout_hash None
field 0 Morphs
  id 724c68ea-1ac0-57ef-b4f0-c05c2943d486
  type AssetRef { asset_type: None }
  display Morphs
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
";

const TRANSFORM_TARGET_DESCRIPTOR_PIN: &str = "\
component TransformAnimationTarget3D
key acacia.animation.TransformAnimationTarget3D
id c63a6faf-28f8-5dd1-916e-263b00cdcea1
display Transform Animation Target 3D
category Animation
classification ComponentClassification { authoring: false, runtime_only: false, hidden: true, serializable: true, script_visible: false }
dimension Requires3D
required 0
layout_hash None
field 0 BoneIndex
  id 5fe8dc76-1bbf-564a-a9c9-2774bba1ffb8
  type U32
  display Bone Index
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
field 1 ImportScale
  id f9404183-fa8b-5b49-9e49-f3c65a679d63
  type F32
  display Import Scale
  default None
  attributes []
  visibility FieldVisibility { serializable: true, editor_visible: true, script_visible: true }
";

/// The authored tables a freshly added component of each kind starts from.
const SKELETON_REF_DEFAULT_VALUE_PIN: &str = "\
table
  Skeleton = string \"00000000-0000-0000-0000-000000000000\"
";

const SKIN_REF_DEFAULT_VALUE_PIN: &str = "\
table
  Skin = string \"00000000-0000-0000-0000-000000000000\"
";

const MORPH_TARGET_REF_DEFAULT_VALUE_PIN: &str = "\
table
  Morphs = string \"00000000-0000-0000-0000-000000000000\"
";

const TRANSFORM_TARGET_DEFAULT_VALUE_PIN: &str = "\
table
  BoneIndex = int 0
  ImportScale = float 1.0
";

#[test]
fn derived_descriptor_ids_are_unchanged() {
    assert_eq!(
        descriptor_report(&SkeletonRef::component_descriptor()),
        SKELETON_REF_DESCRIPTOR_PIN
    );
    assert_eq!(
        descriptor_report(&SkinRef::component_descriptor()),
        SKIN_REF_DESCRIPTOR_PIN
    );
    assert_eq!(
        descriptor_report(&MorphTargetRef::component_descriptor()),
        MORPH_TARGET_REF_DESCRIPTOR_PIN
    );
    assert_eq!(
        descriptor_report(&TransformAnimationTarget3D::component_descriptor()),
        TRANSFORM_TARGET_DESCRIPTOR_PIN
    );
}

#[test]
fn derived_authored_defaults_are_unchanged() {
    assert_eq!(
        value_report(&SkeletonRef::default_component_value()),
        SKELETON_REF_DEFAULT_VALUE_PIN
    );
    assert_eq!(
        value_report(&SkinRef::default_component_value()),
        SKIN_REF_DEFAULT_VALUE_PIN
    );
    assert_eq!(
        value_report(&MorphTargetRef::default_component_value()),
        MORPH_TARGET_REF_DEFAULT_VALUE_PIN
    );
    assert_eq!(
        value_report(&TransformAnimationTarget3D::default_component_value()),
        TRANSFORM_TARGET_DEFAULT_VALUE_PIN
    );
}

/// The import scale keeps the guard its hand-written decoder had: a node file
/// naming an infinity or a NaN fails the component instead of scaling every
/// bone-driven translation by it.
#[test]
fn non_finite_import_scale_is_rejected() {
    let mut world = World::new();
    world.register_component::<TransformAnimationTarget3D>("TransformAnimationTarget3D");
    let mut registry = NodeComponentRegistry::new();
    register_transform_animation_target_3d_descriptor(&mut registry);

    let descriptor = registry.get_by_name("TransformAnimationTarget3D").unwrap();
    for scale in [f64::INFINITY, f64::NAN] {
        let entity = world.spawn();
        let mut table = acacia_binary::Table::new();
        table.insert(
            "ImportScale".to_string(),
            acacia_binary::Value::Float(scale),
        );

        let result =
            (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table));

        assert!(result.is_err(), "ImportScale {scale} must be rejected");
        assert!(world
            .get_component::<TransformAnimationTarget3D>(entity)
            .is_none());
    }
}

#[test]
fn absent_import_scale_decodes_to_one() {
    let mut world = World::new();
    world.register_component::<TransformAnimationTarget3D>("TransformAnimationTarget3D");
    let mut registry = NodeComponentRegistry::new();
    register_transform_animation_target_3d_descriptor(&mut registry);

    let entity = world.spawn();
    let descriptor = registry.get_by_name("TransformAnimationTarget3D").unwrap();
    (descriptor.deserialize_fn)(
        &mut world,
        entity,
        &acacia_binary::Value::Table(acacia_binary::Table::new()),
    )
    .unwrap();

    let target = world
        .get_component::<TransformAnimationTarget3D>(entity)
        .unwrap();
    assert_eq!(target.bone_index, 0);
    assert_eq!(target.import_scale, 1.0);
}

#[test]
fn animation_descriptors_write_runtime_components() {
    let mut world = World::new();
    world.register_component::<SkeletonRef>("SkeletonRef");
    world.register_component::<SkinRef>("SkinRef");
    world.register_component::<Animator3D>("Animator3D");
    world.register_component::<PoseOutput>("PoseOutput");
    world.register_component::<SkinningData>("SkinningData");
    world.register_component::<TransformAnimationTarget3D>("TransformAnimationTarget3D");

    let mut registry = NodeComponentRegistry::new();
    register_animation_node_descriptors(&mut registry);

    let skeleton = AssetId::new();
    let skin = AssetId::new();
    let graph = AssetId::new();
    let entity = world.spawn();

    let skeleton_descriptor = registry.get_by_name("SkeletonRef").unwrap();
    (skeleton_descriptor.deserialize_fn)(&mut world, entity, &asset_table("Skeleton", skeleton))
        .unwrap();

    let skin_descriptor = registry.get_by_name("SkinRef").unwrap();
    (skin_descriptor.deserialize_fn)(&mut world, entity, &asset_table("Skin", skin)).unwrap();

    let animator_descriptor = registry.get_by_name("Animator3D").unwrap();
    let mut animator_table = acacia_binary::Table::new();
    animator_table.insert(
        "Graph".to_string(),
        acacia_binary::Value::String(graph.to_string()),
    );
    animator_table.insert("Speed".to_string(), acacia_binary::Value::Float(0.5));
    animator_table.insert("Enabled".to_string(), acacia_binary::Value::Boolean(false));
    animator_table.insert("LodLevel".to_string(), acacia_binary::Value::Integer(2));
    (animator_descriptor.deserialize_fn)(
        &mut world,
        entity,
        &acacia_binary::Value::Table(animator_table),
    )
    .unwrap();

    let pose_descriptor = registry.get_by_name("PoseOutput").unwrap();
    (pose_descriptor.deserialize_fn)(&mut world, entity, &bone_count_table(3)).unwrap();

    let skinning_descriptor = registry.get_by_name("SkinningData").unwrap();
    (skinning_descriptor.deserialize_fn)(&mut world, entity, &bone_count_table(3)).unwrap();

    let target_descriptor = registry.get_by_name("TransformAnimationTarget3D").unwrap();
    let mut target_table = acacia_binary::Table::new();
    target_table.insert("BoneIndex".to_string(), acacia_binary::Value::Integer(2));
    target_table.insert("ImportScale".to_string(), acacia_binary::Value::Float(3.0));
    (target_descriptor.deserialize_fn)(
        &mut world,
        entity,
        &acacia_binary::Value::Table(target_table),
    )
    .unwrap();

    assert_eq!(
        world
            .get_component::<SkeletonRef>(entity)
            .unwrap()
            .skeleton
            .id(),
        skeleton
    );
    assert_eq!(
        world.get_component::<SkinRef>(entity).unwrap().skin.id(),
        skin
    );
    let animator = world.get_component::<Animator3D>(entity).unwrap();
    assert_eq!(animator.graph_instance.graph_id(), graph);
    assert_eq!(animator.speed, 0.5);
    assert!(!animator.enabled);
    assert_eq!(animator.lod_level, 2);
    assert_eq!(
        world
            .get_component::<PoseOutput>(entity)
            .unwrap()
            .local_transforms
            .len(),
        3
    );
    assert_eq!(
        world
            .get_component::<SkinningData>(entity)
            .unwrap()
            .matrices
            .len(),
        3
    );
    assert_eq!(
        world
            .get_component::<TransformAnimationTarget3D>(entity)
            .unwrap()
            .bone_index,
        2
    );
    assert_eq!(
        world
            .get_component::<TransformAnimationTarget3D>(entity)
            .unwrap()
            .import_scale,
        3.0
    );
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

mod derived_components;
