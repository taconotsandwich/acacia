use alloc::vec::Vec;

use acacia_core::{CloneBehavior, Entity};
use acacia_derive::Component;

use crate::borrow::Borrow;
use crate::query::mark_on_write::MutRef;
use crate::world::World;

/// Marker trait for types that can be stored as components in the ECS.
///
/// Implement via `#[derive(Component)]` which generates a `name()` method
/// returning the type's identifier as a string. `#[component(enableable)]`
/// declares the type enableable: it sets [`Component::ENABLEABLE`] and
/// implements [`EnableableComponent`]. `#[component(clone = ...)]` declares
/// [`Component::CLONE`]; see [`ComponentClone`].
pub trait Component: Sized + Send + Sync + 'static {
    /// Whether one instance can be disabled without removing its value. Typed
    /// registration gives an enableable type its enable track.
    const ENABLEABLE: bool = false;

    /// What cloning an entity does with this component. Every registration
    /// of the type reads it, so the type alone decides.
    const CLONE: ComponentClone<Self>;

    /// The human-readable name of this component type.
    fn name() -> &'static str;
}

/// The typed API's capability for components declared enableable. The typed
/// enable API also asserts [`Component::ENABLEABLE`], so a hand-written impl
/// cannot disagree with the declaration.
pub trait EnableableComponent: Component {}

/// What cloning an entity does with a component of type `T`.
///
/// - [`copy`](Self::copy): the copy gets `Clone::clone` of the value, the
///   default of `#[derive(Component)]`.
/// - [`copy_mapping_entities`](Self::copy_mapping_entities): as `copy`, then
///   every entity the value holds is redirected through the clone: a target
///   the clone copied becomes its copy, any other target stays.
/// - [`skip`](Self::skip): the copy does not get the component; the engine
///   rebuilds it or the copy starts without it.
/// - [`skip_entity`](Self::skip_entity): a clone of an ancestor leaves the
///   entity holding the component out, with its subtree; cloning that entity
///   itself is refused. For children a parent generates and regenerates.
/// - [`never`](Self::never): cloning a subtree that holds the component is
///   refused.
pub struct ComponentClone<T>(Declared<T>);

type CopyFn<T> = fn(&T) -> T;
type MapEntitiesFn<T> = fn(&mut T, &dyn Fn(Entity) -> Entity);

enum Declared<T> {
    Copy {
        copy: CopyFn<T>,
        map_entities: Option<MapEntitiesFn<T>>,
    },
    Skip,
    SkipEntity,
    Never,
}

impl<T: Clone> ComponentClone<T> {
    /// The copy gets `Clone::clone` of the value.
    pub const fn copy() -> Self {
        Self(Declared::Copy {
            copy: T::clone,
            map_entities: None,
        })
    }
}

impl<T: Clone + MapEntities> ComponentClone<T> {
    /// The copy gets `Clone::clone` of the value, then
    /// [`MapEntities::map_entities`] redirects the entities it holds.
    pub const fn copy_mapping_entities() -> Self {
        Self(Declared::Copy {
            copy: T::clone,
            map_entities: Some(T::map_entities),
        })
    }
}

impl<T> ComponentClone<T> {
    /// The copy does not get the component.
    pub const fn skip() -> Self {
        Self(Declared::Skip)
    }

    /// The copy leaves out the entity that holds the component, with its
    /// subtree.
    pub const fn skip_entity() -> Self {
        Self(Declared::SkipEntity)
    }

    /// Cloning a subtree that holds the component is refused.
    pub const fn never() -> Self {
        Self(Declared::Never)
    }

    pub(crate) const fn behavior(&self) -> CloneBehavior {
        match self.0 {
            Declared::Copy { .. } => CloneBehavior::Copy,
            Declared::Skip => CloneBehavior::Skip,
            Declared::SkipEntity => CloneBehavior::SkipEntity,
            Declared::Never => CloneBehavior::Never,
        }
    }

    pub(crate) const fn copy_fn(&self) -> Option<CopyFn<T>> {
        match self.0 {
            Declared::Copy { copy, .. } => Some(copy),
            _ => None,
        }
    }

    pub(crate) const fn map_entities_fn(&self) -> Option<MapEntitiesFn<T>> {
        match self.0 {
            Declared::Copy { map_entities, .. } => map_entities,
            _ => None,
        }
    }
}

/// A value that holds entities a clone redirects.
///
/// `#[derive(Component)]` maps every field marked `#[entities]` through this
/// trait, so a field's type implements it: `Entity`, `Option`, `Vec` and any
/// nested type that holds an entity. A hand-written component implements it
/// for itself and declares [`ComponentClone::copy_mapping_entities`].
pub trait MapEntities {
    /// Replace every entity this value holds with `map` of it.
    fn map_entities(&mut self, map: &dyn Fn(Entity) -> Entity);
}

impl MapEntities for Entity {
    fn map_entities(&mut self, map: &dyn Fn(Entity) -> Entity) {
        *self = map(*self);
    }
}

impl<T: MapEntities> MapEntities for Option<T> {
    fn map_entities(&mut self, map: &dyn Fn(Entity) -> Entity) {
        if let Some(value) = self {
            value.map_entities(map);
        }
    }
}

impl<T: MapEntities> MapEntities for Vec<T> {
    fn map_entities(&mut self, map: &dyn Fn(Entity) -> Entity) {
        for value in self {
            value.map_entities(map);
        }
    }
}

/// Implement Component for one or more `Clone` types, each copied by a clone.
/// Usage: impl_component!(Position, Velocity, Health);
#[macro_export]
macro_rules! impl_component {
    ($($ty:ty),+ $(,)?) => {
        $(
            impl $crate::component::Component for $ty {
                const CLONE: $crate::component::ComponentClone<Self> = $crate::component::ComponentClone::copy();

                fn name() -> &'static str { stringify!($ty) }
            }
        )+
    };
}

/// Register a component type with a `World` and implement the `Component`
/// trait in one step.
///
/// # Usage
///
/// ```ignore
/// register_component!(Position);
/// ```
///
/// This expands to an impl of `Component` for the type, copied by a clone,
/// and a call to `world.register_component::<T>(name)`.
#[macro_export]
macro_rules! register_component {
    ($world:expr, $ty:ty) => {{
        impl $crate::component::Component for $ty {
            const CLONE: $crate::component::ComponentClone<Self> = $crate::component::ComponentClone::copy();

            fn name() -> &'static str {
                stringify!($ty)
            }
        }
        $world.register_component::<$ty>(stringify!($ty))
    }};
}

/// Extension methods on `World` that use the `Component` trait.
impl World {
    /// Add a component to an entity, using the `Component` trait for
    /// auto-registration.
    pub fn insert<T: Component>(&mut self, entity: acacia_core::Entity, value: T) {
        self.register_component::<T>(T::name());
        self.add_component(entity, value);
    }

    /// Remove a component from an entity, using the `Component` trait.
    pub fn remove<T: Component>(&mut self, entity: acacia_core::Entity) -> bool {
        self.remove_component::<T>(entity)
    }

    /// Get a shared component guard, using the `Component` trait.
    pub fn get<T: Component>(&self, entity: acacia_core::Entity) -> Option<Borrow<'_, T>> {
        self.get_component::<T>(entity)
    }

    /// Get a component for writing, using the `Component` trait. The row is
    /// marked changed on its first write.
    pub fn get_mut<T: Component>(&mut self, entity: acacia_core::Entity) -> Option<MutRef<'_, T>> {
        self.get_component_mut::<T>(entity)
    }
}

// ---------------------------------------------------------------------------
// Engine test component types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Component)]
#[component(enableable)]
pub struct Position {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Component)]
#[component(enableable)]
pub struct Velocity {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Component)]
#[component(enableable)]
pub struct Health {
    pub hp: u32,
}

/// A zero-sized marker component for testing ZST handling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Component)]
pub struct Tag;

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/component/mod.rs"]
mod tests;
