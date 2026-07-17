use acacia_app::{App, Plugin};
use acacia_core::Entity;
use acacia_scripting_core::ffi::{access, world_ptr};

use super::{BehaviorInstance, BehaviorOwner, BehaviorPlugin, BehaviorRuntimeSet};
use crate::{BehaviorVm, LayerStatus, LeafResult, VmYield};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct LeafSideEffect(u32);

fn step(entity: Entity, id: super::BehaviorInstanceId) -> VmYield {
    access::write_component::<BehaviorRuntimeSet, _>(entity, |set| {
        set.get_mut(id)
            .expect("live behavior instance")
            .vm_mut()
            .step()
            .expect("VM step")
    })
    .expect("world-bound behavior component")
}

#[test]
fn leaf_can_mutate_ecs_between_suspended_vm_steps() {
    let mut app = App::new();
    BehaviorPlugin.build(&mut app);
    app.world
        .register_clonable_component::<LeafSideEffect>("LeafSideEffect");
    let entity = app.world.spawn();
    let mut runtimes = BehaviorRuntimeSet::default();
    let id = runtimes.insert(BehaviorInstance::new(
        BehaviorOwner::new(entity, 2, 3),
        BehaviorVm::probe_condition(7),
    ));
    app.world.add_component(entity, runtimes);
    app.world.add_component(entity, LeafSideEffect::default());

    let _world = world_ptr::enter_world_ptr(&mut app.world as *mut _).expect("world context");

    let request = step(entity, id);
    assert!(matches!(request, VmYield::Leaf(request) if request.index == 7));

    access::write_component::<LeafSideEffect, _>(entity, |effect| effect.0 += 1)
        .expect("leaf-side ECS mutation after VM yielded");

    access::write_component::<BehaviorRuntimeSet, _>(entity, |set| {
        set.get_mut(id)
            .expect("same behavior instance")
            .vm_mut()
            .submit(LeafResult::Condition(true))
            .expect("condition result")
    })
    .expect("resume world access");

    assert_eq!(step(entity, id), VmYield::Complete(LayerStatus::Success));
    assert_eq!(
        access::read_component::<LeafSideEffect, _>(entity, |effect| *effect),
        Ok(LeafSideEffect(1))
    );
}

#[test]
fn stale_instance_id_cannot_reach_reused_slot() {
    let owner = BehaviorOwner::new(Entity::new(4, 1), 5, 6);
    let mut runtimes = BehaviorRuntimeSet::default();
    let stale = runtimes.insert(BehaviorInstance::new(owner, BehaviorVm::dormant()));
    assert!(runtimes.remove(stale).is_some());
    let replacement = runtimes.insert(BehaviorInstance::new(owner, BehaviorVm::dormant()));

    assert_ne!(stale, replacement);
    assert!(runtimes.get(stale).is_none());
    assert!(runtimes.get(replacement).is_some());
}

#[test]
fn owner_teardown_removes_only_matching_instances() {
    let entity = Entity::new(8, 1);
    let first_owner = BehaviorOwner::new(entity, 10, 11);
    let second_owner = BehaviorOwner::new(entity, 10, 12);
    let mut runtimes = BehaviorRuntimeSet::default();
    let first = runtimes.insert(BehaviorInstance::new(first_owner, BehaviorVm::dormant()));
    let second = runtimes.insert(BehaviorInstance::new(first_owner, BehaviorVm::dormant()));
    let survivor = runtimes.insert(BehaviorInstance::new(second_owner, BehaviorVm::dormant()));

    assert_eq!(runtimes.remove_owner(first_owner), 2);
    assert!(runtimes.get(first).is_none());
    assert!(runtimes.get(second).is_none());
    assert!(runtimes.get(survivor).is_some());
    assert_eq!(runtimes.len(), 1);
}

#[test]
fn entity_clones_do_not_inherit_live_behavior_instances() {
    let mut app = App::new();
    app.add_plugin(BehaviorPlugin);
    let source = app.world.spawn();
    let mut runtimes = BehaviorRuntimeSet::default();
    runtimes.insert(BehaviorInstance::new(
        BehaviorOwner::new(source, 20, 21),
        BehaviorVm::dormant(),
    ));
    app.world.add_component(source, runtimes);

    let cloned = app
        .world
        .clone_entity_recursive(source, None, None)
        .expect("cloned entity");

    assert_eq!(
        app.world
            .get_component::<BehaviorRuntimeSet>(source)
            .expect("source runtimes")
            .len(),
        1
    );
    assert!(app
        .world
        .get_component::<BehaviorRuntimeSet>(cloned)
        .is_none());
}
