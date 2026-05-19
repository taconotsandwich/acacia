use acacia_derive::Component;

use crate::world::World;

/// Marker trait for types that can be stored as components in the ECS.
///
/// Implement via `#[derive(Component)]` which generates a `name()` method
/// returning the type's identifier as a string.
pub trait Component: 'static {
    /// The human-readable name of this component type.
    fn name() -> &'static str;
}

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
    ($world:expr, $ty:ty) => {{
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

    /// Get a shared reference to a component, using the `Component` trait.
    pub fn get<T: Component>(&self, entity: acacia_core::Entity) -> Option<&T> {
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
pub struct Position {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Component)]
pub struct Velocity {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Component)]
pub struct Health {
    pub hp: u32,
}

/// A zero-sized marker component for testing ZST handling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Component)]
pub struct Tag;

/// Marker component placed on entities that have script instances attached
/// via `ScriptHost`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Component)]
pub struct ScriptBinding;

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn component_trait_name() {
        assert_eq!(Position::name(), "Position");
        assert_eq!(Velocity::name(), "Velocity");
        assert_eq!(Health::name(), "Health");
        assert_eq!(Tag::name(), "Tag");
        assert_eq!(ScriptBinding::name(), "ScriptBinding");
    }

    #[test]
    fn derive_component_generates_name() {
        #[derive(Component)]
        struct DerivedStruct {
            _value: u32,
        }

        #[derive(Component)]
        struct DerivedUnit;

        assert_eq!(DerivedStruct::name(), "DerivedStruct");
        assert_eq!(DerivedUnit::name(), "DerivedUnit");
    }

    #[test]
    fn insert_and_get_via_trait() {
        let mut world = World::new();
        let e = world.spawn();
        world.insert(
            e,
            Position {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
        );
        assert_eq!(
            world.get::<Position>(e),
            Some(&Position {
                x: 1.0,
                y: 2.0,
                z: 3.0
            })
        );
    }

    #[test]
    fn insert_multiple_components() {
        let mut world = World::new();
        let e = world.spawn();
        world.insert(
            e,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );
        world.insert(
            e,
            Velocity {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
        );
        world.insert(e, Health { hp: 100 });

        assert!(world.get::<Position>(e).is_some());
        assert!(world.get::<Velocity>(e).is_some());
        assert_eq!(world.get::<Health>(e), Some(&Health { hp: 100 }));
    }

    #[test]
    fn insert_zst_tag() {
        let mut world = World::new();
        let e = world.spawn();
        world.insert(e, Tag);
        assert_eq!(world.get::<Tag>(e), Some(&Tag));
    }

    #[test]
    fn remove_via_trait() {
        let mut world = World::new();
        let e = world.spawn();
        world.insert(e, Health { hp: 50 });
        assert!(world.remove::<Health>(e));
        assert!(world.get::<Health>(e).is_none());
    }

    #[test]
    fn get_mut_via_trait() {
        let mut world = World::new();
        let e = world.spawn();
        world.insert(e, Health { hp: 100 });

        if let Some(h) = world.get_mut::<Health>(e) {
            h.hp = 25;
        }

        assert_eq!(world.get::<Health>(e), Some(&Health { hp: 25 }));
    }

    #[test]
    fn script_binding_component() {
        let mut world = World::new();
        let e = world.spawn();
        world.insert(e, ScriptBinding);
        assert_eq!(world.get::<ScriptBinding>(e), Some(&ScriptBinding));
    }
}
