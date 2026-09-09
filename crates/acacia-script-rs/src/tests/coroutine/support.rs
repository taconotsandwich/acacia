use alloc::boxed::Box;

use acacia_ecs::{Component, ComponentTypeId, Entity, World};

use crate::coroutine::Coroutines;
use crate::{NativeScriptRegistry, TimeResource};

#[derive(Default, Clone)]
pub(crate) struct Owner {
    pub value: u32,
}

impl Component for Owner {
    fn name() -> &'static str {
        "coroutines::Owner"
    }
}

pub(crate) fn setup() -> (World, NativeScriptRegistry, Entity, ComponentTypeId) {
    use crate::__private::{deserialize_thunk, make_record, EMPTY_ACCESS, EMPTY_FIELDS};
    let record = make_record::<Owner>(
        Owner::name(),
        deserialize_thunk::<Owner>,
        [None; 11],
        [EMPTY_ACCESS; 5],
        EMPTY_FIELDS,
    );
    let mut registry = crate::test_support::registry_of(&[record]);
    let mut world = crate::test_support::world_with_columns(&mut registry);
    let cid = crate::test_support::cid_of(&registry, Owner::name());
    let entity = world.spawn();
    world
        .add_boxed_component_by_id(entity, cid, Box::new(Owner::default()))
        .unwrap();
    world.add_component(entity, Coroutines::default());
    crate::lifecycle::states_mut(&mut world).mark_started(entity, cid);
    world.insert_resource(TimeResource {
        delta_time: 0.25,
        ..TimeResource::default()
    });
    (world, registry, entity, cid)
}

pub(crate) fn value(world: &World, entity: Entity, cid: ComponentTypeId) -> u32 {
    crate::test_support::script::<Owner>(world, entity, cid).value
}
