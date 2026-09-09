use alloc::vec;
use alloc::vec::Vec;

use acacia_ecs::{Component, WorldAccess};

use crate::coroutine::test_support::{setup, Owner};
use crate::coroutine::{pump_coroutines, CoroutinePhase, Coroutines};
use crate::ScriptCtx;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Payload(Vec<u32>);

impl Component for Payload {
    fn name() -> &'static str {
        "coroutines::Payload"
    }
}

#[test]
fn owned_get_and_set_match_the_direct_context_and_survive_other_world_operations() {
    let (mut world, registry, entity, cid) = setup();
    world.register_clonable_component::<Payload>(Payload::name());
    world.add_component(entity, Payload(vec![1, 2]));
    let control = world.spawn();
    world.add_component(control, Payload(vec![1, 2]));
    let seams = registry.seams();
    {
        let mut direct = ScriptCtx::new(
            control,
            0.25,
            0.02,
            0.0,
            WorldAccess::from_shared(&world),
            &seams,
        );
        let mut copied = direct.get::<Payload>().unwrap().clone();
        copied.0.push(3);
        *direct.get_mut::<Payload>().unwrap() = copied;
    }
    world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            let context = slot.context(entity);
            let mut copied = context.get::<Payload>(entity).await.unwrap();
            assert!(context.set(entity, Payload(vec![9])).await);
            copied.0.push(3);
            assert!(context.set(entity, copied).await);
            let own = context.get::<Payload>(entity).await;
            let expected = context.get::<Payload>(control).await;
            assert_eq!(own, expected);
            context
                .with_world(|world| world.get_mut::<Owner>().unwrap().value = 5)
                .await;
        });
    let report = pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert_eq!(report.completed, 1);
    assert!(report.failures.is_empty());
    assert_eq!(
        *world.get_component::<Payload>(entity).unwrap(),
        Payload(vec![1, 2, 3])
    );
}

#[test]
fn setting_a_missing_component_or_dead_entity_does_not_attach_or_revive_it() {
    let (mut world, registry, entity, cid) = setup();
    world.register_clonable_component::<Payload>(Payload::name());
    let dead = world.spawn();
    world.despawn(dead);
    world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            let context = slot.context(entity);
            assert!(!context.set(entity, Payload(vec![1])).await);
            assert!(context.get::<Payload>(entity).await.is_none());
            assert!(!context.set(dead, Payload(vec![2])).await);
            assert!(context.get::<Payload>(dead).await.is_none());
            assert!(context.instantiate(dead).await.is_err());
        });
    let report = pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert_eq!(report.completed, 1);
    assert!(report.failures.is_empty());
    assert!(world.get_component::<Payload>(entity).is_none());
    assert!(!world.is_alive(dead));
}

#[test]
fn instantiate_and_destroy_are_visible_to_the_next_awaited_operation() {
    let (mut world, registry, entity, cid) = setup();
    world.register_clonable_component::<Payload>(Payload::name());
    let prototype = world.spawn();
    world.add_component(prototype, Payload(vec![7]));
    world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            let context = slot.context(entity);
            let clone = context.instantiate(prototype).await.unwrap();
            assert_eq!(context.get::<Payload>(clone).await, Some(Payload(vec![7])));
            context.destroy(clone).await;
            assert!(context.get::<Payload>(clone).await.is_none());
            assert!(!context.with_world(move |world| world.is_alive(clone)).await);
        });
    let report = pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert_eq!(report.completed, 1);
    assert!(report.failures.is_empty());
    assert!(world.is_alive(prototype));
}
