use acacia_app::{App, Plugin};
use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_scripting_core::ffi::{access, world_ptr};

use acacia_ecs::WorldAccess;

use super::{BehaviorInstance, BehaviorOwner, BehaviorPlugin, BehaviorRuntimeSet};
use crate::engine::TaskWorld;
use crate::{BehaviorGraph, BehaviorVm, ExitCause, LayerStatus, LeafResult, VmYield};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, acacia_ecs::Component)]
struct LeafSideEffect(u32);

fn begin_tick(entity: Entity, id: super::BehaviorInstanceId) -> VmYield {
    access::write_component::<BehaviorRuntimeSet, _>(entity, |set| {
        set.get(id)
            .expect("live behavior instance")
            .vm_mut()
            .begin_tick(0.016)
            .expect("VM tick")
    })
    .expect("world-bound behavior component")
}

fn condition_vm() -> BehaviorVm {
    leaf_vm(crate::BtNodeKind::Condition)
}

fn leaf_vm(kind: crate::BtNodeKind) -> BehaviorVm {
    BehaviorVm::new(BehaviorGraph::from_runtime_bytes(&leaf_graph(kind)).expect("leaf graph"))
}

#[test]
fn tick_phase_is_stable_for_an_owner_and_spreads_a_crowd() {
    let owner = |index, generation, attachment| BehaviorOwner::new(Entity::new(index, generation), 7, attachment);
    let phase = owner(12, 1, 3).tick_phase(8);
    assert_eq!(owner(12, 1, 3).tick_phase(8), phase);
    assert_eq!(
        owner(12, 2, 9).tick_phase(8),
        phase,
        "a respawned or reattached owner keeps its slot"
    );
    assert_eq!(owner(12, 1, 3).tick_phase(1), 0);
    assert_eq!(owner(12, 1, 3).tick_phase(0), 0);

    let mut crowd = [0_u32; 8];
    for index in 0..256 {
        crowd[owner(index * 4, 1, 0).tick_phase(8) as usize] += 1;
    }
    assert!(
        crowd.iter().all(|count| (16..=48).contains(count)),
        "evenly spaced entities must not share a phase: {crowd:?}"
    );
}

#[test]
fn leaf_can_mutate_ecs_between_suspended_vm_steps() {
    let mut app = App::new();
    BehaviorPlugin.build(&mut app);
    app.world.register_component::<LeafSideEffect>("LeafSideEffect");
    let entity = app.world.spawn();
    let mut runtimes = BehaviorRuntimeSet::default();
    let id = runtimes.insert(BehaviorInstance::new(BehaviorOwner::new(entity, 2, 3), condition_vm()));
    app.world.add_component(entity, runtimes);
    app.world.add_component(entity, LeafSideEffect::default());

    world_ptr::enter_world(&mut app.world, |_| {
        let request = begin_tick(entity, id);
        assert!(matches!(request, VmYield::Leaf(request) if request.index == 0));

        access::write_component::<LeafSideEffect, _>(entity, |effect| effect.0 += 1)
            .expect("leaf-side ECS mutation after VM yielded");

        let completed = access::write_component::<BehaviorRuntimeSet, _>(entity, |set| {
            set.get(id)
                .expect("same behavior instance")
                .vm_mut()
                .submit(LeafResult::Condition(true))
                .expect("condition result")
        })
        .expect("resume world access");

        assert_eq!(completed, VmYield::Complete(LayerStatus::Success));
        assert_eq!(
            access::read_component::<LeafSideEffect, _>(entity, |effect| *effect),
            Ok(LeafSideEffect(1))
        );
    })
    .expect("no world is bound");
}

#[test]
fn stale_instance_id_cannot_reach_reused_slot() {
    let owner = BehaviorOwner::new(Entity::new(4, 1), 5, 6);
    let mut runtimes = BehaviorRuntimeSet::default();
    let stale = runtimes.insert(BehaviorInstance::new(owner, condition_vm()));
    assert!(runtimes.remove(stale).is_some());
    let replacement = runtimes.insert(BehaviorInstance::new(owner, condition_vm()));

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
    let first = runtimes.insert(BehaviorInstance::new(first_owner, condition_vm()));
    let second = runtimes.insert(BehaviorInstance::new(first_owner, condition_vm()));
    let survivor = runtimes.insert(BehaviorInstance::new(second_owner, condition_vm()));

    let world = acacia_ecs::World::new();
    let tasks = TaskWorld::immediate(WorldAccess::from_shared(&world));
    assert_eq!(runtimes.remove_owner(first_owner, &tasks).instances, 2);
    assert!(runtimes.get(first).is_none());
    assert!(runtimes.get(second).is_none());
    assert!(runtimes.get(survivor).is_some());
    assert_eq!(runtimes.len(), 1);
}

#[test]
fn owner_teardown_releases_active_tasks_without_managed_code() {
    let owner = BehaviorOwner::new(Entity::new(9, 1), 10, 11);
    let mut runtimes = BehaviorRuntimeSet::default();

    let mut running = leaf_vm(crate::BtNodeKind::Task);
    let VmYield::Leaf(started) = running.begin_tick(0.1).expect("start task") else {
        panic!("task should yield a leaf");
    };
    assert_eq!(
        running
            .submit(LeafResult::Task(LayerStatus::Running))
            .expect("keep task running"),
        VmYield::Complete(LayerStatus::Running)
    );
    runtimes.insert(BehaviorInstance::new(owner, running));

    let mut suspended = leaf_vm(crate::BtNodeKind::Task);
    let VmYield::Leaf(in_flight) = suspended.begin_tick(0.1).expect("start task") else {
        panic!("task should yield a leaf");
    };
    runtimes.insert(BehaviorInstance::new(owner, suspended));
    runtimes.insert(BehaviorInstance::new(owner, leaf_vm(crate::BtNodeKind::Task)));

    let world = acacia_ecs::World::new();
    let released = runtimes.remove_owner(owner, &TaskWorld::immediate(WorldAccess::from_shared(&world)));

    assert_eq!(released.instances, 3);
    assert_eq!(
        released
            .exits
            .iter()
            .map(|exit| (Some(exit.execution), exit.status, exit.cause))
            .collect::<Vec<_>>(),
        vec![
            (started.execution, LayerStatus::Running, ExitCause::OwnerLost),
            (in_flight.execution, LayerStatus::Running, ExitCause::OwnerLost),
        ]
    );
    assert!(runtimes.is_empty());
}

#[test]
fn entity_clones_do_not_inherit_live_behavior_instances() {
    let mut app = App::new();
    app.add_plugin(BehaviorPlugin);
    let source = app.world.spawn();
    let mut runtimes = BehaviorRuntimeSet::default();
    runtimes.insert(BehaviorInstance::new(
        BehaviorOwner::new(source, 20, 21),
        condition_vm(),
    ));
    app.world.add_component(source, runtimes);

    let cloned = app.world.clone_entity_recursive(source, None).expect("cloned entity");

    assert_eq!(
        app.world
            .get_component::<BehaviorRuntimeSet>(source)
            .expect("source runtimes")
            .len(),
        1
    );
    assert!(app.world.get_component::<BehaviorRuntimeSet>(cloned).is_none());
}

fn leaf_graph(kind: crate::BtNodeKind) -> Vec<u8> {
    let mut bytes = b"ACBG".to_vec();
    bytes.extend_from_slice(&crate::BEHAVIOR_GRAPH_VERSION.to_le_bytes());
    bytes.extend_from_slice(&0_u16.to_le_bytes());
    bytes.push(0);
    write_string(&mut bytes, "Root");
    bytes.extend_from_slice(&1_u32.to_le_bytes());
    write_string(&mut bytes, "Root");
    bytes.push(1);
    bytes.push(kind as u8);
    bytes.push(1);
    write_string(&mut bytes, "Ready");
    bytes.push(crate::ParallelPolicy::RequireOne as u8);
    bytes.push(crate::AbortPolicy::None as u8);
    bytes.extend_from_slice(&(-1_i32).to_le_bytes());
    bytes.extend_from_slice(&0_f32.to_le_bytes());
    bytes.push(0);
    bytes.extend_from_slice(&0_u32.to_le_bytes());
    bytes
}

fn write_string(bytes: &mut Vec<u8>, value: &str) {
    bytes.extend_from_slice(&(value.len() as u32).to_le_bytes());
    bytes.extend_from_slice(value.as_bytes());
}
