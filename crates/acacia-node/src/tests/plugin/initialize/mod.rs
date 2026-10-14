use super::*;

#[test]
fn reserved_entity_becomes_a_node_without_changing_identity() {
    let mut world = World::new();
    let entity = world.spawn();
    let id = world.assign_id(entity);
    initialize_node(&mut world, entity, NodeDimension::General).unwrap();
    assert!(world.get_component::<Tags>(entity).is_some());
    let registry = acacia_ecs::TagRegistry::new(["Actor.Enemy"]).unwrap();
    let tags = Tags::from_names(&registry, ["Actor.Enemy"]).unwrap();
    world.add_component(entity, tags.clone());
    world.add_component(entity, RenderLayers(0b1010));
    initialize_node(&mut world, entity, NodeDimension::General).unwrap();
    assert_eq!(world.get_component::<Tags>(entity).as_deref(), Some(&tags));
    assert_eq!(
        world.get_component::<RenderLayers>(entity).unwrap().0,
        0b1010
    );
    assert_eq!(world.alive_count(), 1);
    assert_eq!(world.get_entity_id(entity), Some(id));
    assert!(world.get_component::<NodeMarker>(entity).is_some());
    assert!(world.get_component::<RenderLayers>(entity).is_some());
}

#[cfg(feature = "dimension-2d")]
#[test]
fn hydration_preserves_transform_and_rejects_dimension_changes() {
    use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
    let mut world = World::new();
    register_node_runtime_components(&mut world);
    let entity = world.spawn();
    let transform = LocalTransform2D {
        position: glam::Vec2::new(13.0, 21.0),
        ..LocalTransform2D::identity()
    };
    world.add_component(entity, transform);
    assert_eq!(
        initialize_node(&mut world, entity, NodeDimension::General),
        Err(NodeInitializationError::DimensionConflict(
            NodeDimension::General
        ))
    );
    assert!(world.get_component::<NodeMarker>(entity).is_none());
    initialize_node(&mut world, entity, NodeDimension::D2).unwrap();
    assert_eq!(
        *world.get_component::<LocalTransform2D>(entity).unwrap(),
        transform
    );
    assert!(world.get_component::<GlobalTransform2D>(entity).is_some());
    assert_eq!(
        initialize_node(&mut world, entity, NodeDimension::General),
        Err(NodeInitializationError::DimensionConflict(
            NodeDimension::General
        ))
    );
    assert_eq!(
        *world.get_component::<NodeDimension>(entity).unwrap(),
        NodeDimension::D2
    );
}

#[cfg(not(feature = "dimension-3d"))]
#[test]
fn unsupported_dimension_does_not_mutate_reserved_entity() {
    let mut world = World::new();
    let entity = world.spawn();
    assert_eq!(
        initialize_node(&mut world, entity, NodeDimension::D3),
        Err(NodeInitializationError::UnavailableDimension(
            NodeDimension::D3
        ))
    );
    assert!(world.get_component::<NodeMarker>(entity).is_none());
}
