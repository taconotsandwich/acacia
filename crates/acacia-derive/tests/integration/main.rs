extern crate self as acacia_ecs;

use acacia_derive::Component;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entity(u32);

pub mod component {
    use core::marker::PhantomData;

    use super::Entity;

    pub trait Component: Sized {
        const ENABLEABLE: bool = false;
        const CLONE: ComponentClone<Self>;
        fn name() -> &'static str;
    }

    pub trait EnableableComponent: Component {}

    /// Records which constructor declared it, and requires the bounds the
    /// engine's constructors do.
    pub struct ComponentClone<T>(pub &'static str, PhantomData<fn() -> T>);

    impl<T: Clone> ComponentClone<T> {
        pub const fn copy() -> Self {
            Self("copy", PhantomData)
        }
    }

    impl<T: Clone + MapEntities> ComponentClone<T> {
        pub const fn copy_mapping_entities() -> Self {
            Self("copy_mapping_entities", PhantomData)
        }
    }

    impl<T> ComponentClone<T> {
        pub const fn skip() -> Self {
            Self("skip", PhantomData)
        }

        pub const fn skip_entity() -> Self {
            Self("skip_entity", PhantomData)
        }

        pub const fn never() -> Self {
            Self("never", PhantomData)
        }
    }

    pub trait MapEntities {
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
}

use component::{Component, MapEntities};

#[derive(Clone, Component)]
struct GenericComponent<T>
where
    T: Send + Sync + 'static,
{
    value: T,
}

#[test]
fn component_derive_preserves_the_type_name_and_generic_constraints() {
    let component = GenericComponent { value: 7_u32 };

    assert_eq!(<GenericComponent<u32> as Component>::name(), "GenericComponent");
    assert_eq!(<GenericComponent<u32> as Component>::CLONE.0, "copy");
    assert_eq!(component.value, 7);
}

/// A nested type that holds an entity, mapped by hand.
#[derive(Clone, Debug, PartialEq)]
struct Bone {
    body: Entity,
    mass: f32,
}

impl MapEntities for Bone {
    fn map_entities(&mut self, map: &dyn Fn(Entity) -> Entity) {
        self.body.map_entities(map);
    }
}

#[derive(Clone, Debug, PartialEq, Component)]
#[component(enableable)]
struct Rig {
    #[entities]
    root: Entity,
    #[entities]
    anchor: Option<Entity>,
    #[entities]
    bones: Vec<Bone>,
    label: &'static str,
}

#[test]
fn marked_fields_are_mapped_and_the_rest_kept() {
    let mut rig = Rig {
        root: Entity(1),
        anchor: Some(Entity(2)),
        bones: vec![Bone {
            body: Entity(3),
            mass: 0.5,
        }],
        label: "rig",
    };

    rig.map_entities(&|entity| Entity(entity.0 + 10));

    assert_eq!(
        rig,
        Rig {
            root: Entity(11),
            anchor: Some(Entity(12)),
            bones: vec![Bone {
                body: Entity(13),
                mass: 0.5
            }],
            label: "rig",
        }
    );
    assert_eq!(<Rig as Component>::CLONE.0, "copy_mapping_entities");
    assert!(enableable::<Rig>());
}

fn enableable<T: Component>() -> bool {
    T::ENABLEABLE
}

#[derive(Component)]
#[component(clone = skip_entity, name = "GeneratedChild")]
struct Generated {
    _owner: Entity,
}

#[test]
fn a_declared_behaviour_needs_neither_clone_nor_marks() {
    assert_eq!(<Generated as Component>::CLONE.0, "skip_entity");
    assert_eq!(<Generated as Component>::name(), "GeneratedChild");
}
