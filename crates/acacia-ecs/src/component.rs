use acacia_derive::Component;

use crate::borrow::Borrow;
use crate::world::World;

/// Marker trait for types that can be stored as components in the ECS.
///
/// Implement via `#[derive(Component)]` which generates a `name()` method
/// returning the type's identifier as a string. `#[component(enableable)]`
/// declares the type enableable: it sets [`Component::ENABLEABLE`] and
/// implements [`EnableableComponent`].
pub trait Component: Send + Sync + 'static {
    /// Whether one instance can be disabled without removing its value. Typed
    /// registration gives an enableable type its enable track.
    const ENABLEABLE: bool = false;

    /// The human-readable name of this component type.
    fn name() -> &'static str;
}

/// The typed API's capability for components declared enableable. The typed
/// enable API also asserts [`Component::ENABLEABLE`], so a hand-written impl
/// cannot disagree with the declaration.
pub trait EnableableComponent: Component {}

/// Implement Component for one or more types.
/// Usage: impl_component!(Position, Velocity, Health);
#[macro_export]
macro_rules! impl_component {
    ($($ty:ty),+ $(,)?) => {
        $(
            impl $crate::component::Component for $ty {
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
/// This expands to an impl of `Component` for the type and a call to
/// `world.register_component::<T>(name)`.
#[macro_export]
macro_rules! register_component {
    ($world:expr_2021, $ty:ty) => {{
        impl $crate::component::Component for $ty {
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

    /// Get an exclusive reference to a component, using the `Component` trait.
    pub fn get_mut<T: Component>(&mut self, entity: acacia_core::Entity) -> Option<&mut T> {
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
