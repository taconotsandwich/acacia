#[cfg(feature = "dimension-2d")]
use acacia_core::Vector2;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::engine::ToGlam;
use acacia_core::{AssetId, Entity};
#[cfg(feature = "dimension-3d")]
use acacia_core::{Quaternion, Vector3};
use acacia_ecs::World;
use acacia_node::{NodeComponentRegistry, NodeDimension, NodeFile, NodeLoadPolicy};
use acacia_node::{NodeInstanceSource, ensure_node_runtime, node_dimension, stable_component_payload};
use acacia_scripting_core::script_commands::{CoreCommand, DeferredWorldScope, flush_core_commands, push_command};
use acacia_scripting_core::{StatusCode, spawn::SpawnOptions};
use acacia_scripting_ffi::script_spawn::{enqueue_node, enqueue_node_file};
use std::panic::{AssertUnwindSafe, catch_unwind};
use uuid::Uuid;

fn file() -> NodeFile {
    let root = Uuid::from_u128(10);
    let nodes = [(root, None), (Uuid::from_u128(11), Some(root))]
        .into_iter()
        .map(|(id, parent)| acacia_node::NodeData {
            parent,
            ..acacia_node::NodeData::general(id, "Node")
        })
        .collect();
    NodeFile {
        header: acacia_node::NodeHeader {
            id: Uuid::from_u128(1),
            name: "Spawn fixture".into(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: Default::default(),
        },
        nodes,
    }
}

fn world() -> World {
    let mut world = World::new();
    ensure_node_runtime(&mut world);
    world
}

fn enqueue(world: &mut World, file: NodeFile, options: SpawnOptions) -> Entity {
    let mut scope = DeferredWorldScope::enter(world);
    let root = enqueue_node_file(scope.world(), AssetId::from_uuid(Uuid::from_u128(100)), file, options).unwrap();
    scope.commit();
    root
}

#[test]
fn spawn_reserves_identity_then_materializes_the_complete_asset() {
    let mut world = world();
    let root = enqueue(&mut world, file(), SpawnOptions::default());
    assert!(world.is_reserved_entity(root));
    assert_eq!(node_dimension(&world, root), Some(NodeDimension::General));
    assert!(world.get_component::<acacia_ecs::Name>(root).is_none());
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    assert_eq!(world.alive_count(), 2);
    assert!(!world.is_reserved_entity(root));
    assert!(acacia_node::is_node_entity(&world, root));
    let source = world.get_component::<NodeInstanceSource>(root).unwrap();
    assert_eq!(source.asset_id, Some(AssetId::from_uuid(Uuid::from_u128(100))));
    assert_eq!(source.instance_root, root);
    let children = world.get_component::<acacia_ecs::Children>(root).unwrap();
    assert_eq!(children.0.len(), 1);
    assert_eq!(
        world.get_component::<acacia_ecs::Parent>(children.0[0]).unwrap().0,
        root
    );
}

#[test]
fn callback_rollback_removes_reservations_and_pending_dimensions() {
    let mut world = world();
    let mut reserved = None;
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let mut scope = DeferredWorldScope::enter(&mut world);
            let root = enqueue_node_file(
                scope.world(),
                AssetId::from_uuid(Uuid::from_u128(100)),
                file(),
                SpawnOptions::default(),
            )
            .unwrap();
            reserved = Some(root);
            assert_eq!(node_dimension(scope.world(), root), Some(NodeDimension::General));
            panic!("callback failed");
        }))
        .is_err()
    );
    assert_eq!(world.alive_count(), 0);
    assert_eq!(node_dimension(&world, reserved.unwrap()), None);
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
}

/// Gives the node at `index` of `file` the role `role`.
fn with_role(mut file: NodeFile, index: usize, role: &str) -> NodeFile {
    let role = acacia_binary::Value::String(role.into());
    let (key, payload) = stable_component_payload("acacia.core.NodeRole", &[("role", role)]).unwrap();
    file.nodes[index].components.insert(key, payload);
    file
}

#[test]
fn a_spawn_reserves_only_the_nodes_the_game_loads() {
    for (policy, loaded) in [(NodeLoadPolicy::for_client([]), 1), (NodeLoadPolicy::for_server([]), 2)] {
        let mut world = world();
        world.insert_resource(policy);
        let root = enqueue(&mut world, with_role(file(), 1, "server"), SpawnOptions::default());
        assert_eq!(world.alive_count(), loaded);
        assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
        assert_eq!(world.alive_count(), loaded);
        assert!(acacia_node::is_node_entity(&world, root));
    }
}

#[test]
fn a_file_the_game_does_not_load_is_refused_at_the_call() {
    let of_the_other_role = with_role(file(), 0, "server");
    let without_a_role = with_role(file(), 0, "both");
    for refused in [of_the_other_role, without_a_role] {
        let mut world = world();
        world.insert_resource(NodeLoadPolicy::for_client([]));
        let mut scope = DeferredWorldScope::enter(&mut world);
        let result = enqueue_node_file(scope.world(), AssetId::new(), refused, SpawnOptions::default());
        assert_eq!(result, Err(StatusCode::InvalidArgument));
        assert_eq!(scope.world().alive_count(), 0);
        scope.commit();
        assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    }
}

#[test]
fn queued_spawn_can_parent_a_later_spawn_in_the_same_callback() {
    let mut world = world();
    let parent = enqueue(&mut world, file(), SpawnOptions::default());
    let child = enqueue(
        &mut world,
        file(),
        SpawnOptions {
            parent: Some(parent),
            ..Default::default()
        },
    );
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    assert_eq!(world.get_component::<acacia_ecs::Parent>(child).unwrap().0, parent);
    assert_eq!(world.alive_count(), 4);
}

#[test]
fn delayed_destroy_of_a_pending_root_covers_the_spawned_children() {
    let mut world = world();
    let mut scope = DeferredWorldScope::enter(&mut world);
    let root = enqueue_node_file(
        scope.world(),
        AssetId::from_uuid(Uuid::from_u128(100)),
        file(),
        SpawnOptions::default(),
    )
    .unwrap();
    // Queued behind the spawn, so the subtree is collected after the spawn has
    // materialized the root's child.
    push_command(CoreCommand::DespawnRecursiveDelayed {
        entity: root,
        delay_secs: 0.5,
    });
    scope.commit();
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    let children = world.get_component::<acacia_ecs::Children>(root).unwrap();
    let child = children.0[0];
    drop(children);
    assert!(world.is_alive(root) && world.is_alive(child));
    world.tick_delayed_destroys(0.5);
    assert!(!world.is_alive(root));
    assert!(!world.is_alive(child));
}

#[test]
fn dead_parent_rejects_at_flush_and_releases_the_entire_spawn() {
    let mut world = world();
    let parent = acacia_node::create_node(&mut world, NodeDimension::General);
    let root = enqueue(
        &mut world,
        file(),
        SpawnOptions {
            parent: Some(parent),
            ..Default::default()
        },
    );
    world.despawn(parent);
    assert_eq!(flush_core_commands(&mut world), StatusCode::EntityDead);
    assert!(!world.is_alive(root));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn materialization_failure_retires_the_instance_and_restores_the_registry() {
    let mut world = world();
    let mut file = file();
    file.nodes[1].components.insert(
        "missing://component".into(),
        acacia_binary::Value::Table(Default::default()),
    );
    let root = enqueue(&mut world, file, SpawnOptions::default());
    assert_eq!(flush_core_commands(&mut world), StatusCode::InvalidArgument);
    assert!(!world.is_alive(root));
    assert_eq!(world.alive_count(), 0);
    assert!(world.get_resource::<NodeComponentRegistry>().is_some());
}

#[test]
fn materialization_panic_retires_components_and_restores_the_registry() {
    let mut world = world();
    let mut file = file();
    let descriptor = acacia_node::registry::NodeComponentDescriptor::new(
        "Explodes",
        acacia_core::ComponentTypeId::of::<u32>(),
        std::sync::Arc::new(|_, _, _| panic!("component decoder failed")),
        Vec::new(),
    );
    let key = descriptor.descriptor.id.to_string();
    world
        .get_resource_mut::<NodeComponentRegistry>()
        .unwrap()
        .register_custom(descriptor);
    file.nodes[1].components.insert(
        key,
        acacia_binary::Value::Table(
            [("fields".into(), acacia_binary::Value::Table(Default::default()))]
                .into_iter()
                .collect(),
        ),
    );
    enqueue(&mut world, file, SpawnOptions::default());
    assert_eq!(flush_core_commands(&mut world), StatusCode::InternalError);
    assert_eq!(world.alive_count(), 0);
    assert!(world.get_resource::<NodeComponentRegistry>().is_some());
}

#[cfg(feature = "dimension-2d")]
#[test]
fn two_dimensional_world_placement_survives_parenting() {
    use acacia_core::NodePose2D;
    use acacia_ecs::transform2d::{Transform2D, WorldTransform2D};
    use acacia_scripting_core::spawn::SpawnPlacement;
    let mut world = world();
    let parent = acacia_node::create_node(&mut world, NodeDimension::D2);
    world.add_component(
        parent,
        Transform2D::identity()
            .with_local_position(Vector2::new(100.0, 50.0))
            .with_local_rotation(0.0)
            .with_local_scale(Vector2::splat(2.0)),
    );
    let mut file = file();
    for node in &mut file.nodes {
        node.dimension = Some("2d".into());
        node.transform_2d = Some(Default::default());
    }
    let root = enqueue(
        &mut world,
        file,
        SpawnOptions {
            parent: Some(parent),
            placement: Some(SpawnPlacement::D2(NodePose2D::new(
                Vector2::new(120.0, 70.0),
                0.0,
                Vector2::ONE,
            ))),
            ..Default::default()
        },
    );
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    let local = world.get_component::<Transform2D>(root).unwrap();
    assert_eq!(local.local_position(), Vector2::splat(10.0));
    assert_eq!(local.local_scale(), Vector2::splat(0.5));
    let global = world.get_component::<WorldTransform2D>(root).unwrap();
    assert_eq!(global.position(), Vector2::new(120.0, 70.0));
    assert_eq!(global.scale(), Vector2::ONE);
}

/// Under a parent flipped on y, the root's local carries the flip on its
/// own y axis, so the root keeps the world pose it was given rather than
/// an x flip and a half turn, whether a world placement gives the pose or
/// the spawn keeps the asset's own.
#[cfg(feature = "dimension-2d")]
#[test]
fn two_dimensional_world_pose_survives_a_parent_flipped_on_y() {
    use acacia_core::NodePose2D;
    use acacia_ecs::transform2d::{Transform2D, WorldTransform2D};
    use acacia_scripting_core::spawn::SpawnPlacement;
    use glam::Vec2;
    let pose = acacia_node::TransformData2D {
        position: [120.0, 70.0],
        rotation: 0.3,
        scale: [1.0, 1.0],
    };
    let placed = SpawnPlacement::D2(NodePose2D::new(
        Vector2::from_array(pose.position),
        pose.rotation,
        Vector2::from_array(pose.scale),
    ));
    for (placement, keep_world_pose) in [(Some(placed), false), (None, true)] {
        let mut world = world();
        let parent = acacia_node::create_node(&mut world, NodeDimension::D2);
        world.add_component(
            parent,
            Transform2D::identity()
                .with_local_position(Vector2::new(100.0, 50.0))
                .with_local_rotation(0.0)
                .with_local_scale(Vector2::new(2.0, -2.0)),
        );
        let mut file = file();
        for node in &mut file.nodes {
            node.dimension = Some("2d".into());
            node.transform_2d = Some(pose.clone());
        }
        let root = enqueue(
            &mut world,
            file,
            SpawnOptions {
                parent: Some(parent),
                placement,
                keep_world_pose,
            },
        );
        assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
        let local = *world.get_component::<Transform2D>(root).unwrap();
        assert!(
            local
                .local_position()
                .to_glam()
                .abs_diff_eq(Vec2::new(10.0, -10.0), 1e-4)
                && (local.local_rotation() + 0.3).abs() < 1e-5
                && local.local_scale().to_glam().abs_diff_eq(Vec2::new(0.5, -0.5), 1e-5),
            "{local:?}"
        );
        let global = *world.get_component::<WorldTransform2D>(root).unwrap();
        assert!(
            global.position().to_glam().abs_diff_eq(Vec2::new(120.0, 70.0), 1e-4)
                && (global.rotation() - 0.3).abs() < 1e-5
                && global.scale().to_glam().abs_diff_eq(Vec2::ONE, 1e-5),
            "{global:?}"
        );
    }
}

/// A general parent has no world pose, so a 2D root spawned under it is a
/// transform root: a world placement, or the asset's own pose when the spawn
/// keeps the world pose, becomes its local unchanged.
#[cfg(feature = "dimension-2d")]
#[test]
fn two_dimensional_spawn_under_a_general_parent_is_a_transform_root() {
    use acacia_core::NodePose2D;
    use acacia_ecs::transform2d::{Transform2D, WorldTransform2D};
    use acacia_scripting_core::spawn::SpawnPlacement;
    let pose = acacia_node::TransformData2D {
        position: [120.0, 70.0],
        rotation: 0.0,
        scale: [1.0, 1.0],
    };
    let placed = SpawnPlacement::D2(NodePose2D::new(
        Vector2::from_array(pose.position),
        pose.rotation,
        Vector2::from_array(pose.scale),
    ));
    for (placement, keep_world_pose) in [(Some(placed), false), (None, true)] {
        let mut world = world();
        let parent = acacia_node::create_node(&mut world, NodeDimension::General);
        let mut file = file();
        for node in &mut file.nodes {
            node.dimension = Some("2d".into());
            node.transform_2d = Some(pose.clone());
        }
        let root = enqueue(
            &mut world,
            file,
            SpawnOptions {
                parent: Some(parent),
                placement,
                keep_world_pose,
            },
        );
        assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
        assert_eq!(world.get_component::<acacia_ecs::Parent>(root).unwrap().0, parent);
        let local = world.get_component::<Transform2D>(root).unwrap();
        assert_eq!(local.local_position(), Vector2::new(120.0, 70.0));
        let global = world.get_component::<WorldTransform2D>(root).unwrap();
        assert_eq!(global.position(), Vector2::new(120.0, 70.0));
    }
}

#[cfg(feature = "dimension-3d")]
#[test]
fn invalid_3d_placement_is_rejected_before_reserving_entities() {
    use acacia_core::NodePose3D;
    use acacia_scripting_core::spawn::SpawnPlacement;
    for rotation in [[0.0; 4], [f32::MAX; 4], [f32::NAN; 4]] {
        let mut world = world();
        let mut file = file();
        for node in &mut file.nodes {
            node.dimension = Some("3d".into());
            node.transform_3d = Some(Default::default());
        }
        let mut scope = DeferredWorldScope::enter(&mut world);
        let result = enqueue_node_file(
            scope.world(),
            AssetId::new(),
            file,
            SpawnOptions {
                placement: Some(SpawnPlacement::D3(NodePose3D::new(
                    Vector3::ZERO,
                    Quaternion::from_array(rotation),
                    Vector3::ONE,
                ))),
                ..Default::default()
            },
        );
        assert_eq!(result, Err(StatusCode::InvalidArgument));
        assert_eq!(scope.world().alive_count(), 0);
    }
}

#[cfg(not(feature = "dimension-3d"))]
#[test]
fn three_dimensional_placement_requires_the_3d_package() {
    use acacia_core::NodePose3D;
    use acacia_scripting_core::error_buffer::peek_last_error;
    use acacia_scripting_core::spawn::SpawnPlacement;
    let mut world = world();
    let mut scope = DeferredWorldScope::enter(&mut world);
    let result = enqueue_node_file(
        scope.world(),
        AssetId::new(),
        file(),
        SpawnOptions {
            placement: Some(SpawnPlacement::D3(NodePose3D::IDENTITY)),
            ..Default::default()
        },
    );
    assert_eq!(result, Err(StatusCode::DimensionMismatch));
    assert_eq!(scope.world().alive_count(), 0);
    let error = peek_last_error();
    assert!(
        error.contains("requires the 3D engine package"),
        "the rejection must name the missing 3D package, got: {error}"
    );
}

#[cfg(feature = "dimension-3d")]
#[test]
fn three_dimensional_world_placement_survives_parenting() {
    use acacia_core::NodePose3D;
    use acacia_ecs::transform3d::{Transform3D, WorldTransform3D};
    use acacia_scripting_core::spawn::SpawnPlacement;
    let mut world = world();
    let parent = acacia_node::create_node(&mut world, NodeDimension::D3);
    world.add_component(
        parent,
        Transform3D::identity()
            .with_local_position(Vector3::splat(10.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::splat(2.0)),
    );
    let mut file = file();
    for node in &mut file.nodes {
        node.dimension = Some("3d".into());
        node.transform_3d = Some(Default::default());
    }
    let root = enqueue(
        &mut world,
        file,
        SpawnOptions {
            parent: Some(parent),
            placement: Some(SpawnPlacement::D3(NodePose3D::new(
                Vector3::splat(20.0),
                Quaternion::IDENTITY,
                Vector3::ONE,
            ))),
            ..Default::default()
        },
    );
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    let local = world.get_component::<Transform3D>(root).unwrap();
    assert_eq!(local.local_position(), Vector3::splat(5.0));
    let global = world.get_component::<WorldTransform3D>(root).unwrap();
    assert_eq!(global.position(), Vector3::splat(20.0));
    assert_eq!(global.scale(), Vector3::ONE);
}

#[test]
fn a_foreign_world_is_rejected_before_allocation() {
    let mut first = world();
    let second = world();
    let scope = DeferredWorldScope::enter(&mut first);
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            enqueue_node_file(&second, AssetId::new(), file(), SpawnOptions::default())
        }))
        .is_err()
    );
    drop(scope);
    assert_eq!(first.alive_count(), 0);
    assert_eq!(second.alive_count(), 0);
}

fn create(
    world: &mut World,
    name: Option<&str>,
    dimension: NodeDimension,
    options: SpawnOptions,
) -> Result<Entity, StatusCode> {
    let mut scope = DeferredWorldScope::enter(world);
    let node = enqueue_node(
        scope.world(),
        name,
        acacia_node::engine::node_dimension_as_u8(dimension),
        options,
    );
    scope.commit();
    node
}

#[test]
fn a_created_node_is_pending_then_materializes_with_its_name() {
    let mut world = world();
    let node = create(
        &mut world,
        Some("Hero"),
        NodeDimension::General,
        SpawnOptions::default(),
    )
    .unwrap();
    assert!(world.is_reserved_entity(node));
    assert_eq!(node_dimension(&world, node), Some(NodeDimension::General));
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    assert!(acacia_node::is_node_entity(&world, node));
    assert_eq!(node_dimension(&world, node), Some(NodeDimension::General));
    assert_eq!(
        world
            .get_component::<acacia_ecs::Name>(node)
            .map(|name| name.0.to_string()),
        Some("Hero".to_string())
    );
}

#[test]
fn a_created_node_without_a_name_has_none() {
    let mut world = world();
    let node = create(&mut world, None, NodeDimension::General, SpawnOptions::default()).unwrap();
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    assert!(world.get_component::<acacia_ecs::Name>(node).is_none());
}

#[test]
fn a_created_node_goes_under_its_parent() {
    let mut world = world();
    let parent = acacia_node::create_node(&mut world, NodeDimension::General);
    let node = create(
        &mut world,
        None,
        NodeDimension::General,
        SpawnOptions {
            parent: Some(parent),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    assert_eq!(
        world.get_component::<acacia_ecs::Parent>(node).map(|p| p.0),
        Some(parent)
    );
}

#[test]
fn node_creation_refuses_an_unknown_dimension_and_placement_on_a_general_node() {
    let mut world = world();
    let mut scope = DeferredWorldScope::enter(&mut world);
    assert_eq!(
        enqueue_node(scope.world(), None, 9, SpawnOptions::default()),
        Err(StatusCode::InvalidArgument)
    );
    let placed = SpawnOptions {
        placement: Some(acacia_scripting_core::spawn::SpawnPlacement::D2(
            acacia_core::NodePose2D::IDENTITY,
        )),
        ..Default::default()
    };
    assert_eq!(
        enqueue_node(
            scope.world(),
            None,
            acacia_node::engine::node_dimension_as_u8(NodeDimension::General),
            placed,
        ),
        Err(StatusCode::DimensionMismatch)
    );
    scope.commit();
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn a_created_node_under_a_dead_parent_is_released_at_the_flush() {
    let mut world = world();
    let parent = acacia_node::create_node(&mut world, NodeDimension::General);
    let node = create(
        &mut world,
        None,
        NodeDimension::General,
        SpawnOptions {
            parent: Some(parent),
            ..Default::default()
        },
    )
    .unwrap();
    world.despawn(parent);
    assert_eq!(flush_core_commands(&mut world), StatusCode::EntityDead);
    assert!(!world.is_alive(node));
    assert!(!world.is_reserved_entity(node));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn node_creation_outside_a_deferred_scope_is_refused() {
    let world = world();
    assert_eq!(
        enqueue_node(
            &world,
            None,
            acacia_node::engine::node_dimension_as_u8(NodeDimension::General),
            SpawnOptions::default()
        ),
        Err(StatusCode::InvalidArgument)
    );
}

#[cfg(feature = "dimension-3d")]
#[test]
fn a_placed_three_dimensional_node_keeps_its_world_pose_under_its_parent() {
    use acacia_core::NodePose3D;
    use acacia_ecs::transform3d::{Transform3D, WorldTransform3D};
    use acacia_scripting_core::spawn::SpawnPlacement;
    let mut world = world();
    let parent = acacia_node::create_node(&mut world, NodeDimension::D3);
    world.add_component(
        parent,
        Transform3D::identity()
            .with_local_position(Vector3::splat(10.0))
            .with_local_scale(Vector3::splat(2.0)),
    );
    let node = create(
        &mut world,
        None,
        NodeDimension::D3,
        SpawnOptions {
            parent: Some(parent),
            placement: Some(SpawnPlacement::D3(NodePose3D::new(
                Vector3::splat(20.0),
                Quaternion::IDENTITY,
                Vector3::ONE,
            ))),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    let local = world.get_component::<Transform3D>(node).unwrap();
    assert!((local.local_position().to_glam() - glam::Vec3::splat(5.0)).length() < 1e-5);
    let global = world.get_component::<WorldTransform3D>(node).unwrap();
    assert!((global.position().to_glam() - glam::Vec3::splat(20.0)).length() < 1e-5);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn a_three_dimensional_node_under_a_two_dimensional_placement_is_refused() {
    let mut world = world();
    let placed = SpawnOptions {
        placement: Some(acacia_scripting_core::spawn::SpawnPlacement::D2(
            acacia_core::NodePose2D::IDENTITY,
        )),
        ..Default::default()
    };
    assert_eq!(
        create(&mut world, None, NodeDimension::D3, placed),
        Err(StatusCode::DimensionMismatch)
    );
}
