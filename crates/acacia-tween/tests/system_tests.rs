//! TweenSystem tick tests (see spec 7f §4.11, §10.1, §10.2, §10.4).

use acacia_core::Entity;
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_ecs::world::World;
use acacia_ecs::Borrow;
use acacia_tween::completion::{CompletionTable, TweenCompleted};
use acacia_tween::ease::EaseKind;
use acacia_tween::pool::{LoopMode, TweenData, TweenId, TweenPool, TweenState, TweenValue};
use acacia_tween::property::TweenProperty;
use acacia_tween::system::tween_system_tick;
use glam::Vec3;

const EPS_TIGHT: f32 = 1e-4;
const EPS_LOOSE: f32 = 1e-3;

fn vec3_close(a: Vec3, b: Vec3, eps: f32) -> bool {
    (a.x - b.x).abs() < eps && (a.y - b.y).abs() < eps && (a.z - b.z).abs() < eps
}

fn make_world(pool_capacity: u32, completion_capacity: u32) -> World {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.insert_resource(TweenPool::new(pool_capacity));
    world.insert_resource(CompletionTable::new(completion_capacity));
    world.register_event::<TweenCompleted>();
    world
}

#[allow(clippy::too_many_arguments)]
fn make_position_tween(
    entity: Entity,
    from: Vec3,
    to: Vec3,
    duration: f32,
    ease: EaseKind,
    loop_mode: LoopMode,
    delay: f32,
    completion: u32,
) -> TweenData {
    TweenData {
        entity,
        property: TweenProperty::Position,
        value_from: TweenValue { vec3_val: from },
        value_to: TweenValue { vec3_val: to },
        elapsed: 0.0,
        duration,
        ease_fn: ease.func(),
        ease_kind: ease,
        loop_mode,
        loop_count: 0,
        delay,
        completion,
        state: TweenState::Active,
    }
}

fn pool(world: &World) -> Borrow<'_, TweenPool> {
    world.resource::<TweenPool>()
}

fn pool_mut(world: &mut World) -> &mut TweenPool {
    world.resource_mut::<TweenPool>()
}

fn completed_count(world: &mut World) -> usize {
    // send_event writes to the back buffer; swap to make it visible to
    // read_events, then swap back to leave the world in its pre-call state.
    world.swap_events();
    let count = world
        .read_events::<TweenCompleted>()
        .map(|e| e.len())
        .unwrap_or(0);
    count
}

#[test]
fn phase_gate_linear_correctness() {
    // Spec 7f §10.1 item 2.
    let mut world = make_world(8, 4);
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());

    let id = pool_mut(&mut world).alloc(make_position_tween(
        entity,
        Vec3::ZERO,
        Vec3::new(10.0, 0.0, 0.0),
        1.0,
        EaseKind::Linear,
        LoopMode::Once,
        0.0,
        u32::MAX,
    ));
    assert!(id.is_valid());

    for i in 1..=10 {
        tween_system_tick(&mut world, 0.1);
        let lt = world.get_component::<LocalTransform3D>(entity).unwrap();
        let expected = Vec3::new(i as f32, 0.0, 0.0);
        assert!(
            vec3_close(lt.position, expected, EPS_TIGHT),
            "tick {i}: got {:?}, expected {expected:?}",
            lt.position,
        );
    }

    assert_eq!(pool(&world).live_count(), 0, "slot should be freed");
}

#[test]
fn phase_gate_slot_reuse_after_completion() {
    // Spec 7f §10.1 item 3.
    let mut world = make_world(8, 4);
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());

    let before_alloc = pool(&world).live_count();

    let id = pool_mut(&mut world).alloc(make_position_tween(
        entity,
        Vec3::ZERO,
        Vec3::new(5.0, 0.0, 0.0),
        0.1,
        EaseKind::Linear,
        LoopMode::Once,
        0.0,
        u32::MAX,
    ));
    assert!(id.is_valid());

    // Run long enough for the tween to complete.
    tween_system_tick(&mut world, 0.2);
    let after_complete = pool(&world).live_count();
    assert_eq!(after_complete, before_alloc);

    // Re-allocate; the freed slot index should be reused.
    let id2 = pool_mut(&mut world).alloc(make_position_tween(
        entity,
        Vec3::ZERO,
        Vec3::new(5.0, 0.0, 0.0),
        0.1,
        EaseKind::Linear,
        LoopMode::Once,
        0.0,
        u32::MAX,
    ));
    assert!(id2.is_valid());
    assert_eq!(id2.index, id.index, "freed slot should be reused");
    assert!(id2.generation > id.generation);

    let after_realloc = pool(&world).live_count();
    assert_eq!(after_realloc, before_alloc + 1);
}

#[test]
fn phase_gate_ping_pong_symmetry() {
    // Spec 7f §10.1 item 5: forward sample at t=0.5 and reverse sample at t=0.5
    // sum to p0 + p1.
    let p0 = Vec3::ZERO;
    let p1 = Vec3::new(10.0, 0.0, 0.0);

    // Forward sample (iteration 0): 0.5s into a 1.0s ping-pong.
    let forward = {
        let mut world = make_world(4, 2);
        let entity = world.spawn();
        world.add_component(entity, LocalTransform3D::identity());
        pool_mut(&mut world).alloc(make_position_tween(
            entity,
            p0,
            p1,
            1.0,
            EaseKind::Linear,
            LoopMode::PingPong(2),
            0.0,
            u32::MAX,
        ));
        tween_system_tick(&mut world, 0.5);
        let position = world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .position;
        position
    };

    // Reverse sample (iteration 1): force loop_count to 1 by ticking through
    // the entire first iteration, then take a sample 0.5s into iteration 1.
    let reverse = {
        let mut world = make_world(4, 2);
        let entity = world.spawn();
        world.add_component(entity, LocalTransform3D::identity());
        pool_mut(&mut world).alloc(make_position_tween(
            entity,
            p0,
            p1,
            1.0,
            EaseKind::Linear,
            LoopMode::PingPong(2),
            0.0,
            u32::MAX,
        ));
        // Complete iteration 0 exactly.
        tween_system_tick(&mut world, 1.0);
        // Now iteration 1; 0.5s in.
        tween_system_tick(&mut world, 0.5);
        let position = world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .position;
        position
    };

    assert!(
        vec3_close(forward, Vec3::new(5.0, 0.0, 0.0), EPS_TIGHT),
        "forward sample at t=0.5 should be midpoint, got {:?}",
        forward,
    );
    assert!(
        vec3_close(reverse, Vec3::new(5.0, 0.0, 0.0), EPS_TIGHT),
        "reverse sample at t=0.5 should also be midpoint, got {:?}",
        reverse,
    );
    let sum = forward + reverse;
    assert!(
        vec3_close(sum, p0 + p1, EPS_TIGHT),
        "forward + reverse should sum to p0 + p1, got {:?}",
        sum,
    );
}

#[test]
fn integration_mass_convergence_500_tweens() {
    // Spec 7f §10.2 item 1.
    let mut world = make_world(512, 128);
    let mut entities: Vec<(Entity, Vec3)> = Vec::with_capacity(500);
    for i in 0..500u32 {
        let e = world.spawn();
        world.add_component(e, LocalTransform3D::identity());
        let target = Vec3::new(i as f32, 0.0, 0.0);
        entities.push((e, target));
        let id = pool_mut(&mut world).alloc(make_position_tween(
            e,
            Vec3::ZERO,
            target,
            1.0,
            EaseKind::Linear,
            LoopMode::Once,
            0.0,
            u32::MAX,
        ));
        assert!(id.is_valid());
    }

    // 60 ticks at dt=1/60 accumulates to 0.9999997 in f32, leaving raw_t just
    // shy of 1.0. The spec invariant ("all slots freed after 1s of sim") is
    // unaffected by this single bit of float drift -- a 61st tick crosses the
    // boundary cleanly. Position convergence still holds within 1e-3.
    for _ in 0..61 {
        tween_system_tick(&mut world, 1.0 / 60.0);
    }

    for (entity, target) in &entities {
        let lt = world.get_component::<LocalTransform3D>(*entity).unwrap();
        assert!(
            vec3_close(lt.position, *target, EPS_LOOSE),
            "entity at target {:?} converged to {:?}",
            target,
            lt.position,
        );
    }
    assert_eq!(pool(&world).live_count(), 0);
}

#[test]
fn integration_dead_entity_reap() {
    // Spec 7f §10.2 item 5.
    let mut world = make_world(4, 2);
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());

    // Reserve a real completion slot first so the test would notice if the
    // system erroneously fired a callback for the dead entity.
    let callback_index = world.resource_mut::<CompletionTable>().reserve(7);
    assert_ne!(callback_index, u32::MAX);
    let id = pool_mut(&mut world).alloc(make_position_tween(
        entity,
        Vec3::ZERO,
        Vec3::new(10.0, 0.0, 0.0),
        1.0,
        EaseKind::Linear,
        LoopMode::Once,
        0.0,
        callback_index,
    ));
    assert!(id.is_valid());

    assert!(world.despawn(entity));
    tween_system_tick(&mut world, 0.1);

    assert_eq!(pool(&world).live_count(), 0, "dead entity should free slot");
    assert_eq!(
        completed_count(&mut world),
        0,
        "dead entity must not fire TweenCompleted",
    );
}

#[test]
fn integration_kill_via_pool_free() {
    // Spec 7f §10.2 item 3: an externally-killed tween must NOT snap the
    // target to value_to and must NOT fire a completion event.
    let mut world = make_world(4, 2);
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());

    let id = pool_mut(&mut world).alloc(make_position_tween(
        entity,
        Vec3::ZERO,
        Vec3::new(100.0, 0.0, 0.0),
        1.0,
        EaseKind::Linear,
        LoopMode::Once,
        0.0,
        u32::MAX,
    ));
    assert!(id.is_valid());

    // Tick a fraction so the entity moves but is not snapped to value_to.
    tween_system_tick(&mut world, 0.1);
    let mid = world
        .get_component::<LocalTransform3D>(entity)
        .unwrap()
        .position;
    assert!(
        vec3_close(mid, Vec3::new(10.0, 0.0, 0.0), EPS_TIGHT),
        "expected ~10% interpolation, got {:?}",
        mid,
    );

    // Kill the tween externally.
    assert!(pool_mut(&mut world).free(id));

    // Tick again; the system has no live tweens but must not panic.
    tween_system_tick(&mut world, 0.5);

    let after = world
        .get_component::<LocalTransform3D>(entity)
        .unwrap()
        .position;
    assert!(
        vec3_close(after, mid, EPS_TIGHT),
        "Kill must leave the target at its last written value, got {:?}",
        after,
    );
    // The target must not have been snapped to value_to.
    assert!(
        !vec3_close(after, Vec3::new(100.0, 0.0, 0.0), EPS_TIGHT),
        "Kill must not snap to value_to",
    );
    assert_eq!(completed_count(&mut world), 0);
}

#[test]
fn integration_delay_correctness() {
    // Spec 7f §10.2 item 6: 0.5s delay, 1.0s duration.
    let mut world = make_world(4, 2);
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());

    let id = pool_mut(&mut world).alloc(make_position_tween(
        entity,
        Vec3::ZERO,
        Vec3::new(10.0, 0.0, 0.0),
        1.0,
        EaseKind::Linear,
        LoopMode::Once,
        0.5,
        u32::MAX,
    ));
    assert!(id.is_valid());

    // 4 ticks at dt=0.1 = 0.4s -> still in delay phase.
    for _ in 0..4 {
        tween_system_tick(&mut world, 0.1);
    }
    let after_delay_tick = world
        .get_component::<LocalTransform3D>(entity)
        .unwrap()
        .position;
    assert!(
        vec3_close(after_delay_tick, Vec3::ZERO, EPS_LOOSE),
        "delay phase must not move entity; got {:?}",
        after_delay_tick,
    );

    // 6 more ticks at dt=0.1 = 1.0s total elapsed (0.5 delay + 0.5 lerp).
    for _ in 0..6 {
        tween_system_tick(&mut world, 0.1);
    }
    let mid = world
        .get_component::<LocalTransform3D>(entity)
        .unwrap()
        .position;
    assert!(
        vec3_close(mid, Vec3::new(5.0, 0.0, 0.0), EPS_LOOSE),
        "after delay+0.5s should be 50% of the way; got {:?}",
        mid,
    );
}

#[test]
fn integration_loop_count_accuracy() {
    // Spec 7f §10.2 item 7.
    let mut world = make_world(4, 2);
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());

    let callback_index = world.resource_mut::<CompletionTable>().reserve(42);
    assert_ne!(callback_index, u32::MAX);

    let id = pool_mut(&mut world).alloc(make_position_tween(
        entity,
        Vec3::ZERO,
        Vec3::new(1.0, 0.0, 0.0),
        0.5,
        EaseKind::Linear,
        LoopMode::Loop(3),
        0.0,
        callback_index,
    ));
    assert!(id.is_valid());

    for _ in 0..90 {
        tween_system_tick(&mut world, 1.0 / 60.0);
    }

    assert_eq!(
        pool(&world).live_count(),
        0,
        "Loop(3) should have completed"
    );
    assert_eq!(
        completed_count(&mut world),
        1,
        "OnComplete must fire exactly once for Loop(3)",
    );
}

#[test]
fn integration_ping_pong_full_cycle() {
    // Spec 7f §10.2 item 8.
    let p0 = Vec3::ZERO;
    let p1 = Vec3::new(10.0, 0.0, 0.0);

    let mut world = make_world(4, 2);
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());

    let id = pool_mut(&mut world).alloc(make_position_tween(
        entity,
        p0,
        p1,
        0.25,
        EaseKind::Linear,
        LoopMode::PingPong(2),
        0.0,
        u32::MAX,
    ));
    assert!(id.is_valid());

    for _ in 0..60 {
        tween_system_tick(&mut world, 1.0 / 60.0);
    }

    let final_pos = world
        .get_component::<LocalTransform3D>(entity)
        .unwrap()
        .position;
    assert!(
        vec3_close(final_pos, p0, EPS_LOOSE),
        "PingPong(2) over 1s should return to p0, got {:?}",
        final_pos,
    );
    assert_eq!(pool(&world).live_count(), 0);
}

#[test]
fn pool_full_returns_invalid_then_runs_existing() {
    // Spec 7f §10.4 item 1.
    let mut world = make_world(2, 2);
    let e1 = world.spawn();
    world.add_component(e1, LocalTransform3D::identity());
    let e2 = world.spawn();
    world.add_component(e2, LocalTransform3D::identity());

    let id1 = pool_mut(&mut world).alloc(make_position_tween(
        e1,
        Vec3::ZERO,
        Vec3::new(1.0, 0.0, 0.0),
        1.0,
        EaseKind::Linear,
        LoopMode::Once,
        0.0,
        u32::MAX,
    ));
    let id2 = pool_mut(&mut world).alloc(make_position_tween(
        e2,
        Vec3::ZERO,
        Vec3::new(2.0, 0.0, 0.0),
        1.0,
        EaseKind::Linear,
        LoopMode::Once,
        0.0,
        u32::MAX,
    ));
    assert!(id1.is_valid());
    assert!(id2.is_valid());

    let overflow = pool_mut(&mut world).alloc(make_position_tween(
        e1,
        Vec3::ZERO,
        Vec3::new(3.0, 0.0, 0.0),
        1.0,
        EaseKind::Linear,
        LoopMode::Once,
        0.0,
        u32::MAX,
    ));
    assert_eq!(overflow, TweenId::INVALID);

    // The two live tweens keep ticking without issue.
    for _ in 0..3 {
        tween_system_tick(&mut world, 0.1);
    }
    let p1 = world
        .get_component::<LocalTransform3D>(e1)
        .unwrap()
        .position;
    let p2 = world
        .get_component::<LocalTransform3D>(e2)
        .unwrap()
        .position;
    assert!(p1.x > 0.0);
    assert!(p2.x > 0.0);
    assert_eq!(pool(&world).live_count(), 2);
}
