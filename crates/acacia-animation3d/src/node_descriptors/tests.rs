use super::*;
use acacia_ecs::World;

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
