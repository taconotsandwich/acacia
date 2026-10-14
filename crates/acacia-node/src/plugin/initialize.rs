use super::runtime::register_node_runtime_components;
use super::{NodeDimension, NodeMarker};
use acacia_core::Entity;
use acacia_ecs::{RenderLayers, Tags, World};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NodeInitializationError {
    #[error("node entity is not alive")]
    EntityDead,
    #[error("node dimension {0:?} is not enabled in this runtime")]
    UnavailableDimension(NodeDimension),
    #[error("existing node dimension or transforms conflict with {0:?}")]
    DimensionConflict(NodeDimension),
}

pub fn validate_node_initialization(
    world: &World,
    entity: Option<Entity>,
    dimension: NodeDimension,
) -> Result<(), NodeInitializationError> {
    match dimension {
        NodeDimension::D2 if !cfg!(feature = "dimension-2d") => {
            return Err(NodeInitializationError::UnavailableDimension(dimension))
        }
        NodeDimension::D3 if !cfg!(feature = "dimension-3d") => {
            return Err(NodeInitializationError::UnavailableDimension(dimension))
        }
        _ => {}
    }
    let Some(entity) = entity else {
        return Ok(());
    };
    if !world.is_alive(entity) {
        return Err(NodeInitializationError::EntityDead);
    }
    let existing = world
        .get_component::<NodeDimension>(entity)
        .map(|value| *value);
    if existing.is_some_and(|existing| existing != dimension)
        || (existing.is_none() && world.get_component::<NodeMarker>(entity).is_some())
    {
        return Err(NodeInitializationError::DimensionConflict(dimension));
    }
    #[cfg(feature = "dimension-2d")]
    if dimension != NodeDimension::D2
        && (world
            .get_component::<acacia_ecs::transform2d::LocalTransform2D>(entity)
            .is_some()
            || world
                .get_component::<acacia_ecs::transform2d::GlobalTransform2D>(entity)
                .is_some())
    {
        return Err(NodeInitializationError::DimensionConflict(dimension));
    }
    #[cfg(feature = "dimension-3d")]
    if dimension != NodeDimension::D3
        && (world
            .get_component::<acacia_ecs::transform3d::LocalTransform3D>(entity)
            .is_some()
            || world
                .get_component::<acacia_ecs::transform3d::GlobalTransform3D>(entity)
                .is_some())
    {
        return Err(NodeInitializationError::DimensionConflict(dimension));
    }
    Ok(())
}

/// Materialize a node on a reserved entity without replacing its identity or transforms.
pub fn initialize_node(
    world: &mut World,
    entity: Entity,
    dimension: NodeDimension,
) -> Result<(), NodeInitializationError> {
    validate_node_initialization(world, Some(entity), dimension)?;
    register_node_runtime_components(world);
    world.add_component(entity, NodeMarker);
    world.add_component(entity, dimension);
    match dimension {
        NodeDimension::General => {}
        NodeDimension::D2 => {
            #[cfg(feature = "dimension-2d")]
            {
                use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
                if world.get_component::<LocalTransform2D>(entity).is_none() {
                    world.add_component(entity, LocalTransform2D::identity());
                }
                if world.get_component::<GlobalTransform2D>(entity).is_none() {
                    world.add_component(entity, GlobalTransform2D::identity());
                }
            }
        }
        NodeDimension::D3 => {
            #[cfg(feature = "dimension-3d")]
            {
                use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
                if world.get_component::<LocalTransform3D>(entity).is_none() {
                    world.add_component(entity, LocalTransform3D::identity());
                }
                if world.get_component::<GlobalTransform3D>(entity).is_none() {
                    world.add_component(entity, GlobalTransform3D::identity());
                }
            }
        }
    }
    if world.get_component::<RenderLayers>(entity).is_none() {
        world.add_component(entity, RenderLayers::default());
    }
    if world.get_component::<Tags>(entity).is_none() {
        world.add_component(entity, Tags::default());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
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
}
