use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use acacia_core::Entity;
use acacia_ecs::World;

use crate::status::StatusCode;

pub struct WorldCommand {
    command: Box<dyn FnOnce(&mut World) -> StatusCode + Send + Sync>,
    entities: Vec<Entity>,
    node_dimensions: Vec<(Entity, u8)>,
}

impl core::fmt::Debug for WorldCommand {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter
            .debug_struct("WorldCommand")
            .field("entities", &self.entities)
            .finish_non_exhaustive()
    }
}

impl WorldCommand {
    pub fn new(
        entities: Vec<Entity>,
        command: impl FnOnce(&mut World) -> StatusCode + Send + Sync + 'static,
    ) -> Self {
        Self {
            command: Box::new(command),
            entities,
            node_dimensions: Vec::new(),
        }
    }

    pub fn with_node_dimension(mut self, entity: Entity, dimension: u8) -> Self {
        assert!(self.entities.contains(&entity));
        self.node_dimensions.push((entity, dimension));
        self
    }

    pub(super) fn node_dimension(&self, entity: Entity) -> Option<u8> {
        self.node_dimensions
            .iter()
            .find_map(|(node, dimension)| (*node == entity).then_some(*dimension))
    }

    pub(super) fn reserved_entities(&self) -> &[Entity] {
        &self.entities
    }

    pub(super) fn apply(self, world: &mut World) -> StatusCode {
        let Self {
            command, entities, ..
        } = self;
        let cleanup = ReservationCleanup { world, entities };
        if let Some(entity) = cleanup
            .entities
            .iter()
            .find(|entity| !cleanup.world.is_reserved_entity(**entity))
        {
            let status = if cleanup.world.is_alive(*entity) {
                StatusCode::InvalidArgument
            } else {
                StatusCode::EntityDead
            };
            super::record_command_failure(
                status,
                String::from("deferred world mutation lost an unused entity reservation"),
            );
            return status;
        }
        command(&mut *cleanup.world)
    }
}

struct ReservationCleanup<'w> {
    world: &'w mut World,
    entities: Vec<Entity>,
}

impl Drop for ReservationCleanup<'_> {
    fn drop(&mut self) {
        for &entity in &self.entities {
            self.world.release_reserved_entity(entity);
        }
    }
}

#[cfg(all(test, feature = "std"))]
#[path = "../tests/script_commands/reservations.rs"]
mod tests;
