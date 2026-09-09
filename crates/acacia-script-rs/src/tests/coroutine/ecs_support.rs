use super::*;

use crate::__private::{
    access_list, access_name, deserialize_thunk, make_record, EMPTY_ACCESS, EMPTY_FIELDS,
};
use crate::access::{resolve_script_access, ResourceAccessRegistry};

#[derive(Clone, Default)]
pub(super) struct Left {
    pub value: u32,
}
impl Component for Left {
    fn name() -> &'static str {
        "coroutine_ecs::Left"
    }
}

#[derive(Clone, Default)]
pub(super) struct Right {
    pub value: u32,
}
impl Component for Right {
    fn name() -> &'static str {
        "coroutine_ecs::Right"
    }
}

#[derive(Default)]
pub(super) struct Counter {
    pub value: u32,
    pub order: Vec<u32>,
}
impl acacia_ecs::Resource for Counter {}

pub(super) struct Secret(pub u32);
impl Component for Secret {
    fn name() -> &'static str {
        "coroutine_ecs::Secret"
    }
}

pub(super) fn setup(
    conflicting: bool,
) -> (
    World,
    Arc<NativeScriptRegistry>,
    [Entity; 2],
    [ComponentTypeId; 2],
) {
    static TIME: [crate::registry::records::AccessName; 1] = [access_name("TimeResource")];
    static COUNTER: [crate::registry::records::AccessName; 1] = [access_name("Counter")];
    let access = [
        EMPTY_ACCESS,
        EMPTY_ACCESS,
        access_list(&TIME),
        if conflicting {
            access_list(&COUNTER)
        } else {
            EMPTY_ACCESS
        },
        EMPTY_ACCESS,
    ];
    let mut left = make_record::<Left>(
        Left::name(),
        deserialize_thunk::<Left>,
        [None; 11],
        access,
        EMPTY_FIELDS,
    );
    left.execution_order = -10;
    let right = make_record::<Right>(
        Right::name(),
        deserialize_thunk::<Right>,
        [None; 11],
        access,
        EMPTY_FIELDS,
    );
    let mut registry = crate::test_support::registry_of(&[right, left]);
    let mut world = crate::test_support::world_with_columns(&mut registry);
    world.register_component::<Secret>(Secret::name());
    world.insert_resource(TimeResource {
        delta_time: 0.25,
        ..TimeResource::default()
    });
    world.insert_resource(Counter::default());
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<TimeResource>();
    resources.register::<Counter>();
    registry.set_resource_access(resources);
    resolve_script_access(&world, &mut registry).unwrap();
    let entities = [world.spawn(), world.spawn()];
    let columns = [
        crate::test_support::cid_of(&registry, Left::name()),
        crate::test_support::cid_of(&registry, Right::name()),
    ];
    world
        .add_boxed_component_by_id(entities[0], columns[0], Box::new(Left::default()))
        .unwrap();
    world
        .add_boxed_component_by_id(entities[1], columns[1], Box::new(Right::default()))
        .unwrap();
    for i in 0..2 {
        crate::lifecycle::states_mut(&mut world).seed_attached(entities[i], columns[i], true);
    }
    (world, Arc::new(registry), entities, columns)
}

pub(super) fn schedule(registry: Arc<NativeScriptRegistry>) -> Schedule {
    let mut schedule = Schedule::new();
    install_coroutine_systems(&mut schedule, registry.clone());
    install_coroutine_systems(&mut schedule, registry);
    schedule
}
