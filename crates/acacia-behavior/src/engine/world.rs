//! The world as a native task sees it: shared reads through cell borrows, and
//! writes that apply at once or go to the host's command sink.

use acacia_core::Entity;
use acacia_ecs::{Borrow, Component, ComponentTypeId, Resource, World, WorldAccess};

/// A write a native task hands to its host's sink, applied to the world later.
pub type TaskCommand = Box<dyn FnOnce(&mut World) + Send + Sync>;

/// What native tasks read and write the world through while a host drives
/// them. Reads borrow single columns, so a task can read an animator while
/// the host holds the column of the brain that runs it.
///
/// A host that defers its world writes, as managed script calls are deferred
/// while scripts run, makes a deferred `TaskWorld`: each write becomes a
/// [`TaskCommand`] its sink receives in the order the tasks wrote.
pub struct TaskWorld<'w> {
    access: WorldAccess<'w>,
    sink: Option<&'w dyn Fn(TaskCommand)>,
}

impl<'w> TaskWorld<'w> {
    /// A world whose writes apply when a task makes them.
    pub fn immediate(access: WorldAccess<'w>) -> Self {
        Self { access, sink: None }
    }

    /// A world whose writes go to `sink`, one command per write.
    pub fn deferred(access: WorldAccess<'w>, sink: &'w dyn Fn(TaskCommand)) -> Self {
        Self {
            access,
            sink: Some(sink),
        }
    }

    /// Whether `entity` is alive, so a task can tell an entity that is gone
    /// from one that lacks a component.
    pub fn is_alive(&self, entity: Entity) -> bool {
        self.access.is_alive(entity)
    }

    /// `entity`'s `T`, or `None` when the entity is dead or has none.
    pub fn component<T: Component>(&self, entity: Entity) -> Option<Borrow<'w, T>> {
        self.access.get_component::<T>(entity)
    }

    /// The world's `R`, or `None` when it has none. A script that declares its
    /// access does not name the engine resources its brain's tasks read, such
    /// as the asset server, so this checks no declaration: only systems that
    /// hold the whole world write them.
    pub fn resource<R: Resource>(&self) -> Option<Borrow<'w, R>> {
        self.access.resources().borrow::<R>()
    }

    /// Runs `write` on `entity`'s `T`: now, or when the host applies the
    /// command. An entity that is dead or has no `T` by then is left alone.
    pub fn write<T: Component>(&self, entity: Entity, write: impl FnOnce(&mut T) + Send + Sync + 'static) {
        match self.sink {
            Some(sink) => sink(Box::new(move |world: &mut World| {
                if let Some(mut component) = world.get_component_mut::<T>(entity) {
                    write(&mut component);
                }
            })),
            None => {
                let mut row = self.access.component_row_mut_by_id(entity, ComponentTypeId::of::<T>());
                if let Some(component) = row.as_mut().and_then(|row| row.typed_mut::<T>()) {
                    write(component);
                }
            }
        }
    }
}
