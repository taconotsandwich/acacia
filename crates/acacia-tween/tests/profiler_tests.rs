//! Smoke tests for the `profiler` feature: ensure the system still ticks
//! correctly when the feature is enabled. Profiler span content is the
//! profiler's responsibility; we only verify the tween system tolerates the
//! scope wrappers without behavior change.

#![cfg(feature = "profiler")]

use std::time::Instant;

use acacia_core::Entity;
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_ecs::world::World;
use acacia_tween::completion::{CompletionTable, TweenCompleted};
use acacia_tween::ease::EaseKind;
use acacia_tween::pool::{LoopMode, TweenData, TweenPool, TweenState, TweenValue};
use acacia_tween::property::TweenProperty;
use acacia_tween::system::tween_system_tick;
use glam::Vec3;

const EPS_TIGHT: f32 = 1e-4;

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

/// Drain any spans left over from previous tests on this thread so each
/// test sees a fresh buffer. The profiler stores spans in thread-locals,
/// and Cargo may share a worker thread across tests.
fn reset_profiler() {
    let _ = acacia_profiler::scope::take_spans();
    acacia_profiler::scope::set_frame_origin(Instant::now());
}

#[test]
fn tick_with_profiler_does_not_panic_with_zero_tweens() {
    reset_profiler();
    let mut world = make_world(8, 4);
    tween_system_tick(&mut world, 0.016);
}

#[test]
fn tick_with_profiler_runs_a_tween_to_completion() {
    reset_profiler();
    let mut world = make_world(8, 4);
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());

    let id = world.resource_mut::<TweenPool>().alloc(make_position_tween(
        entity,
        Vec3::ZERO,
        Vec3::new(10.0, 0.0, 0.0),
        0.1,
        EaseKind::Linear,
        LoopMode::Once,
        0.0,
        u32::MAX,
    ));
    assert!(id.is_valid());

    // One tick of dt=0.1 takes the tween to completion.
    tween_system_tick(&mut world, 0.1);

    let lt = world.get_component::<LocalTransform3D>(entity).unwrap();
    assert!(
        vec3_close(lt.position, Vec3::new(10.0, 0.0, 0.0), EPS_TIGHT),
        "completed tween should lerp to value_to, got {:?}",
        lt.position,
    );
    assert_eq!(
        world.resource::<TweenPool>().live_count(),
        0,
        "completed slot should be freed",
    );
}

#[test]
fn profiler_spans_recorded_for_tick() {
    reset_profiler();
    let mut world = make_world(8, 4);
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());

    let id = world.resource_mut::<TweenPool>().alloc(make_position_tween(
        entity,
        Vec3::ZERO,
        Vec3::new(1.0, 0.0, 0.0),
        1.0,
        EaseKind::Linear,
        LoopMode::Once,
        0.0,
        u32::MAX,
    ));
    assert!(id.is_valid());

    tween_system_tick(&mut world, 0.1);

    let spans = acacia_profiler::scope::take_spans();
    assert!(
        spans.iter().any(|s| s.name == "tween_system"),
        "expected a `tween_system` span, got {:?}",
        spans.iter().map(|s| &s.name).collect::<Vec<_>>(),
    );
    assert!(
        spans.iter().any(|s| s.name.starts_with("tween_count=")),
        "expected a span starting with `tween_count=`, got {:?}",
        spans.iter().map(|s| &s.name).collect::<Vec<_>>(),
    );
    assert!(
        spans
            .iter()
            .any(|s| s.name.starts_with("tween_completions=")),
        "expected a span starting with `tween_completions=`, got {:?}",
        spans.iter().map(|s| &s.name).collect::<Vec<_>>(),
    );
}
