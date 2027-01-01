use super::*;
mod chain;
mod culling;
use std::sync::Arc;

use acacia_core::{AssetId, Quaternion, Vector2, Vector3};

use crate::effect::{Burst, SubEmitterEventDesc};
use crate::emitter::control::ParticleStopBehavior;
use crate::emitter::runtime::{ParticleSystemComponent, ParticleSystemExt};
use crate::events::{CollisionHit, CollisionMode, CollisionProvider};
use crate::test_support::components::{TestCpuSystem, TestGpuSystem};
use crate::test_support::events::{TestCollisionEvent, TestDeathEvent};
use crate::test_support::{rate_effect, step_colliding};
use crate::value::ParticleValue;

const STEP: f32 = 0.016;
const ORIGIN: Vector3 = Vector3::new(1.0, 2.0, 3.0);

/// A parent effect that releases exactly `count` particles at `t = 0` and holds
/// them still, so a firing's spawn site is exactly the emitter position.
fn parent_effect(count: u32, subs: Vec<SubEmitterDesc>) -> ParticleEffect {
    let mut effect = rate_effect(0.0, 5.0);
    effect.lifecycle.max_particles = 16;
    effect.emission.bursts = vec![Burst::once(0.0, count)];
    effect.sub_emitters = subs;
    effect
}

/// A child effect whose particles are motionless and long-lived, so a release
/// can be checked by position without modeling the child's own motion.
fn child_effect() -> ParticleEffect {
    let mut effect = rate_effect(0.0, 5.0);
    effect.lifecycle.max_particles = 64;
    effect
}

/// The compiled children a release step resolves, one per authored entry.
fn resolved(children: &[Option<&ParticleEffect>]) -> Vec<Option<Arc<CompiledEffect>>> {
    children
        .iter()
        .map(|child| child.map(|child| Arc::new(CompiledEffect::compile(child))))
        .collect()
}

/// Step `emitter` once at `ORIGIN`.
fn step(emitter: &mut TestCpuSystem, parent: &ParticleEffect) {
    emitter
        .simulate_step(parent, STEP, ORIGIN, Quaternion::IDENTITY)
        .unwrap();
}

/// Release and advance `emitter`'s sub-emitters once.
fn release_children(emitter: &mut TestCpuSystem, parent: &ParticleEffect, children: &[Option<&ParticleEffect>]) {
    emitter.simulate_sub_emitters(&CompiledEffect::compile(parent), &resolved(children), STEP, None);
}

fn sub(event: SubEmitterEventDesc, effect: AssetRef<ParticleEffect>, count: u32) -> SubEmitterDesc {
    SubEmitterDesc::new(event, effect, count)
}

fn child_ref() -> AssetRef<ParticleEffect> {
    AssetRef::new(AssetId::new())
}

/// Reports the same hit for every swept segment, so a collision firing can be
/// tested without a physics backend.
struct AlwaysHit {
    position: Vector3,
    normal: Vector3,
}

impl CollisionProvider for AlwaysHit {
    fn raycast(&self, _prev: Vector3, _curr: Vector3, _layers: u32) -> Option<CollisionHit> {
        Some(CollisionHit::new(self.position, self.normal, None))
    }
}

// ---------------------------------------------------------------------------
// Triggering
// ---------------------------------------------------------------------------

#[test]
fn birth_trigger_releases_child_particles_at_the_birth_site() {
    let child_id = child_ref();
    let parent = parent_effect(2, vec![sub(SubEmitterEventDesc::Birth, child_id, 3)]);
    let child = child_effect();
    let mut emitter = TestCpuSystem::from_ref(AssetRef::nil());

    step(&mut emitter, &parent);
    assert_eq!(emitter.particle_count(), 2, "parent burst spawned");
    assert_eq!(emitter.birth_points().len(), 2, "births were captured");
    assert_eq!(emitter.sub_emitter_particle_count(), 0, "not released yet");

    release_children(&mut emitter, &parent, &[Some(&child)]);

    // Two births x three particles per firing.
    assert_eq!(emitter.sub_emitter_particle_count(), 6);
    let released = emitter.sub_emitter_states()[0].particles();
    for position in released.positions() {
        assert!(
            (*position - ORIGIN).length() < 1.0e-5,
            "child spawned at the parent particle: {position:?}"
        );
    }
}

#[test]
fn death_trigger_releases_children_without_publishing_death_events() {
    let child_id = child_ref();
    // Lifetime shorter than one step: both parent particles die the same step
    // they are born. `events.death` stays off, so the capture is driven purely
    // by the authored sub-emitter.
    let mut parent = parent_effect(2, vec![sub(SubEmitterEventDesc::Death, child_id, 1)]);
    parent.initial.lifetime = ParticleValue::constant(0.001);
    assert!(!parent.events.death, "death events stay opt-in");
    let child = child_effect();
    let mut emitter = TestCpuSystem::from_ref(AssetRef::nil());

    step(&mut emitter, &parent);
    assert_eq!(emitter.particle_count(), 0, "both parent particles expired");
    release_children(&mut emitter, &parent, &[Some(&child)]);

    assert_eq!(emitter.sub_emitter_particle_count(), 2);
    for position in emitter.sub_emitter_states()[0].particles().positions() {
        assert!((*position - ORIGIN).length() < 1.0e-5);
    }
}

#[test]
fn collision_trigger_releases_children_at_the_contact_point() {
    let child_id = child_ref();
    let mut parent = parent_effect(2, vec![sub(SubEmitterEventDesc::Collision, child_id, 2)]);
    // Moving particles give the swept query a segment to test.
    parent.initial.speed = ParticleValue::constant(1.0);
    parent.collision.mode = CollisionMode::World;
    assert!(!parent.events.collision, "collision events stay opt-in");
    let child = child_effect();
    let hit = AlwaysHit {
        position: Vector3::new(-4.0, 0.5, 7.0),
        normal: Vector3::UNIT_X,
    };
    let provider: &dyn CollisionProvider = &hit;
    let mut emitter = TestCpuSystem::from_ref(AssetRef::nil());

    step_colliding(
        &mut emitter,
        &parent,
        STEP,
        ORIGIN,
        None,
        true,
        None,
        None,
        Some(provider),
    );
    assert_eq!(emitter.core().collision_events.len(), 2);
    release_children(&mut emitter, &parent, &[Some(&child)]);

    // Two hits x two particles per firing, all at the contact point.
    assert_eq!(emitter.sub_emitter_particle_count(), 4);
    for position in emitter.sub_emitter_states()[0].particles().positions() {
        assert!((*position - hit.position).length() < 1.0e-5);
    }
}

#[test]
fn one_effect_can_author_several_children_on_different_events() {
    let birth_id = child_ref();
    let death_id = child_ref();
    let mut parent = parent_effect(
        2,
        vec![
            sub(SubEmitterEventDesc::Birth, birth_id, 1),
            sub(SubEmitterEventDesc::Death, death_id, 3),
        ],
    );
    parent.initial.lifetime = ParticleValue::constant(0.001);
    let child = child_effect();
    let mut emitter = TestCpuSystem::from_ref(AssetRef::nil());

    step(&mut emitter, &parent);
    release_children(&mut emitter, &parent, &[Some(&child), Some(&child)]);

    let states = emitter.sub_emitter_states();
    assert_eq!(states.len(), 2);
    assert_eq!(states[0].event(), SubEmitterEvent::Birth);
    assert_eq!(states[0].particles().count(), 2);
    assert_eq!(states[1].event(), SubEmitterEvent::Death);
    assert_eq!(states[1].particles().count(), 6);
}

#[test]
fn released_children_are_capped_by_the_child_effects_max_particles() {
    let child_id = child_ref();
    let parent = parent_effect(4, vec![sub(SubEmitterEventDesc::Birth, child_id, 10)]);
    let mut child = child_effect();
    child.lifecycle.max_particles = 7;
    let mut emitter = TestCpuSystem::from_ref(AssetRef::nil());

    step(&mut emitter, &parent);
    release_children(&mut emitter, &parent, &[Some(&child)]);

    // 4 births x 10 requested = 40, clamped to the child's own cap.
    assert_eq!(emitter.sub_emitter_particle_count(), 7);
}

#[test]
fn released_children_keep_simulating_after_the_parent_particle_is_gone() {
    let child_id = child_ref();
    let mut parent = parent_effect(1, vec![sub(SubEmitterEventDesc::Death, child_id, 1)]);
    parent.initial.lifetime = ParticleValue::constant(0.001);
    let mut child = child_effect();
    // A child that outlives one step but not two.
    child.initial.lifetime = ParticleValue::constant(0.02);
    child.initial.speed = ParticleValue::constant(2.0);
    let mut emitter = TestCpuSystem::from_ref(AssetRef::nil());

    step(&mut emitter, &parent);
    release_children(&mut emitter, &parent, &[Some(&child)]);
    assert_eq!(emitter.sub_emitter_particle_count(), 1);
    let after_release = emitter.sub_emitter_states()[0].particles().positions()[0];
    assert!(
        (after_release - ORIGIN).length() > 0.0,
        "the child integrated its own motion on the release step"
    );

    // Second step: no new parent particles (the burst is spent), and the child
    // ages past its lifetime and is collected.
    step(&mut emitter, &parent);
    release_children(&mut emitter, &parent, &[Some(&child)]);
    assert_eq!(emitter.sub_emitter_particle_count(), 0);
}

// ---------------------------------------------------------------------------
// Gating
// ---------------------------------------------------------------------------

#[test]
fn an_unresolved_child_effect_releases_nothing() {
    let child_id = child_ref();
    let parent = parent_effect(2, vec![sub(SubEmitterEventDesc::Birth, child_id, 3)]);
    let mut emitter = TestCpuSystem::from_ref(AssetRef::nil());

    step(&mut emitter, &parent);
    // Still loading: one authored entry, no resolved effect.
    release_children(&mut emitter, &parent, &[None]);
    assert_eq!(emitter.sub_emitter_particle_count(), 0);
    // A caller that resolved nothing at all is the same case.
    release_children(&mut emitter, &parent, &[]);
    assert_eq!(emitter.sub_emitter_particle_count(), 0);
    assert_eq!(emitter.sub_emitter_states().len(), 1, "state still tracked");
}

#[test]
fn a_gpu_system_releases_nothing_on_the_cpu() {
    let child_id = child_ref();
    let parent = parent_effect(2, vec![sub(SubEmitterEventDesc::Birth, child_id, 3)]);
    let child = child_effect();
    let mut emitter = TestGpuSystem::from_ref(AssetRef::nil());

    emitter
        .simulate_step(&parent, STEP, ORIGIN, Quaternion::IDENTITY)
        .unwrap();
    emitter.simulate_sub_emitters(
        &CompiledEffect::compile(&parent),
        &resolved(&[Some(&child)]),
        STEP,
        None,
    );

    assert_eq!(emitter.sub_emitter_particle_count(), 0);
    assert_eq!(emitter.take_gpu_plan().children.len(), 1, "recorded for the device");
}

#[test]
fn stopping_the_emitter_clears_released_children() {
    let child_id = child_ref();
    let parent = parent_effect(2, vec![sub(SubEmitterEventDesc::Birth, child_id, 3)]);
    let child = child_effect();
    let mut emitter = TestCpuSystem::from_ref(AssetRef::nil());

    step(&mut emitter, &parent);
    release_children(&mut emitter, &parent, &[Some(&child)]);
    assert_eq!(emitter.sub_emitter_particle_count(), 6);

    emitter.stop_with(ParticleStopBehavior::StopEmittingAndClear);
    assert_eq!(emitter.sub_emitter_particle_count(), 0);
    assert_eq!(emitter.birth_points().len(), 0);
}

#[test]
fn an_effect_without_sub_emitters_captures_nothing() {
    let parent = parent_effect(2, Vec::new());
    let mut emitter = TestCpuSystem::from_ref(AssetRef::nil());

    step(&mut emitter, &parent);

    assert_eq!(emitter.particle_count(), 2);
    assert!(emitter.birth_points().is_empty());
    assert!(emitter.core().death_events.is_empty());
    assert!(emitter.core().collision_events.is_empty());
    release_children(&mut emitter, &parent, &[]);
    assert!(emitter.sub_emitter_states().is_empty());
}

// ---------------------------------------------------------------------------
// Chain limit
// ---------------------------------------------------------------------------

#[test]
fn a_childs_own_sub_emitters_are_not_released() {
    assert_eq!(SUB_EMITTER_CHAIN_LIMIT, 1);
    let child_id = child_ref();
    let grandchild_id = child_ref();
    let parent = parent_effect(1, vec![sub(SubEmitterEventDesc::Birth, child_id, 2)]);
    let mut child = child_effect();
    // The child authors children of its own; the chain stops before them.
    child.sub_emitters = vec![sub(SubEmitterEventDesc::Birth, grandchild_id, 5)];
    let mut emitter = TestCpuSystem::from_ref(AssetRef::nil());

    step(&mut emitter, &parent);
    release_children(&mut emitter, &parent, &[Some(&child)]);
    // Exactly the released children: one firing x two, and no grandchildren.
    assert_eq!(emitter.sub_emitter_states().len(), 1);
    assert_eq!(emitter.sub_emitter_particle_count(), 2);

    // Repeated steps never grow a second level either.
    for _ in 0..4 {
        step(&mut emitter, &parent);
        release_children(&mut emitter, &parent, &[Some(&child)]);
    }
    assert_eq!(emitter.sub_emitter_states().len(), 1);
    assert_eq!(emitter.sub_emitter_particle_count(), 2);
}

// ---------------------------------------------------------------------------
// 2D
// ---------------------------------------------------------------------------

#[test]
fn a_2d_emitter_releases_children_the_same_way() {
    use crate::test_support::components::TestCpuSystem2D;

    let child_id = child_ref();
    let parent = parent_effect(3, vec![sub(SubEmitterEventDesc::Birth, child_id, 2)]);
    let child = child_effect();
    let mut emitter = TestCpuSystem2D::from_ref(AssetRef::nil());
    let origin = Vector2::new(4.0, -1.0);

    emitter.simulate_step(&parent, STEP, origin, 0.0).unwrap();
    emitter.simulate_sub_emitters(
        &CompiledEffect::compile(&parent),
        &resolved(&[Some(&child)]),
        STEP,
        None,
    );

    assert_eq!(emitter.sub_emitter_particle_count(), 6);
    for position in emitter.sub_emitter_states()[0].particles().positions() {
        assert!((*position - origin).length() < 1.0e-5);
    }
}

// ---------------------------------------------------------------------------
// Pure helpers
// ---------------------------------------------------------------------------

#[test]
fn authored_events_reports_only_the_events_in_use() {
    assert_eq!(authored_events(&[]), AuthoredEvents::default());
    let fires = authored_events(&[
        sub(SubEmitterEventDesc::Birth, child_ref(), 1),
        sub(SubEmitterEventDesc::Collision, child_ref(), 1),
    ]);
    assert!(fires.birth);
    assert!(!fires.death);
    assert!(fires.collision);
}

#[test]
fn sync_states_rebuilds_only_when_the_authored_list_changes() {
    let first = child_ref();
    let second = child_ref();
    let descs = vec![sub(SubEmitterEventDesc::Death, first, 1)];
    let mut states: Vec<SubEmitterState<Vector3>> = Vec::new();

    sync_states(&mut states, &descs);
    assert_eq!(states.len(), 1);
    assert_eq!(states[0].effect(), first);
    assert_eq!(states[0].event(), SubEmitterEvent::Death);

    // A live child particle survives a no-change sync...
    *states[0].particles_mut() = ParticleBuffer::with_capacity(1);
    states[0].particles_mut().push(Vector3::ZERO, Vector3::ZERO, 1.0);
    sync_states(&mut states, &descs);
    assert_eq!(states[0].particles().count(), 1);

    // ...and does not survive a re-pointed child.
    sync_states(&mut states, &[sub(SubEmitterEventDesc::Death, second, 1)]);
    assert_eq!(states.len(), 1);
    assert_eq!(states[0].effect(), second);
    assert_eq!(states[0].particles().count(), 0);

    // A changed event also rebuilds, and an emptied list drops everything.
    sync_states(&mut states, &[sub(SubEmitterEventDesc::Birth, second, 1)]);
    assert_eq!(states[0].event(), SubEmitterEvent::Birth);
    sync_states(&mut states, &[]);
    assert!(states.is_empty());
}

#[test]
fn trigger_sources_project_events_onto_the_emitter_dimension() {
    let births = [TriggerPoint {
        position: Vector3::UNIT_X,
        velocity: Vector3::UNIT_Y,
        seed: 5,
    }];
    let deaths = [TestDeathEvent::new(
        Vector3::new(1.0, 2.0, 3.0),
        Vector3::new(4.0, 5.0, 6.0),
        1.0,
    )];
    let collisions = [TestCollisionEvent::new(
        Vector3::new(7.0, 8.0, 9.0),
        -Vector3::UNIT_Z,
        None,
    )];
    let sources = TriggerSources::<Vector3, crate::test_support::events::TestEvents> {
        births: &births,
        deaths: &deaths,
        death_seeds: &[7],
        collisions: &collisions,
        collision_seeds: &[9],
    };

    assert_eq!(sources.len(SubEmitterEvent::Birth), 1);
    assert!(!sources.is_empty(SubEmitterEvent::Death));
    assert_eq!(
        sources.get(SubEmitterEvent::Death, 0).map(|p| p.position),
        Some(Vector3::new(1.0, 2.0, 3.0))
    );
    // A collision hands the child the surface normal, not the incoming velocity.
    assert_eq!(
        sources.get(SubEmitterEvent::Collision, 0).map(|p| p.velocity),
        Some(-Vector3::UNIT_Z)
    );
    assert!(sources.get(SubEmitterEvent::Birth, 1).is_none());
    // Each trigger carries the seed of the particle behind it.
    let seeds = [
        SubEmitterEvent::Birth,
        SubEmitterEvent::Death,
        SubEmitterEvent::Collision,
    ]
    .map(|event| sources.get(event, 0).map(|point| point.seed));
    assert_eq!(seeds, [Some(5), Some(7), Some(9)]);

    let empty = TriggerSources::<Vector3, crate::test_support::events::TestEvents> {
        births: &[],
        deaths: &[],
        death_seeds: &[],
        collisions: &[],
        collision_seeds: &[],
    };
    assert!(empty.is_empty(SubEmitterEvent::Collision));
}

#[test]
fn rotation_from_dir_3d_carries_local_y_onto_the_direction() {
    let rotation = Vector3::rotation_from_dir(Vector3::new(3.0, 0.0, 0.0));
    let mapped = Vector3::UNIT_Y.transform_by_quaternion(rotation);
    assert!((mapped - Vector3::UNIT_X).length() < 1.0e-5, "{mapped:?}");

    // A motionless parent particle keeps the child's authored orientation.
    assert_eq!(Vector3::rotation_from_dir(Vector3::ZERO), Quaternion::IDENTITY);
    assert_eq!(
        Vector3::rotation_from_dir(Vector3::new(f32::NAN, 0.0, 0.0)),
        Quaternion::IDENTITY
    );
}

#[test]
fn rotation_from_dir_2d_carries_local_y_onto_the_direction() {
    let turn = |dir: Vector2| Vector2::rotate(Vector2::rotation_from_dir(dir), Vector2::UNIT_Y);
    let mapped = turn(Vector2::new(2.0, 0.0));
    assert!((mapped - Vector2::UNIT_X).length() < 1.0e-5, "{mapped:?}");
    let mapped = turn(-Vector2::UNIT_Y);
    assert!((mapped - -Vector2::UNIT_Y).length() < 1.0e-5, "{mapped:?}");

    assert_eq!(Vector2::rotation_from_dir(Vector2::ZERO), 0.0);
    assert_eq!(Vector2::rotation_from_dir(Vector2::new(0.0, f32::INFINITY)), 0.0);
}

#[test]
fn advancing_a_child_ignores_a_non_finite_delta() {
    let mut state = SubEmitterState::<Vector3>::new(child_ref(), SubEmitterEvent::Death);
    *state.particles_mut() = ParticleBuffer::with_capacity(1);
    state
        .particles_mut()
        .push(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0), 10.0);

    let child = CompiledEffect::compile(&child_effect());
    advance::<_, crate::test_support::events::TestEvents>(&mut state, &child, f32::NAN);
    assert_eq!(state.elapsed(), 0.0);
    assert_eq!(state.particles().positions()[0], Vector3::ZERO);

    advance::<_, crate::test_support::events::TestEvents>(&mut state, &child, 0.5);
    assert_eq!(state.elapsed(), 0.5);
    assert_eq!(state.particles().positions()[0], Vector3::new(0.5, 0.0, 0.0));
}

#[test]
fn empty_sub_emitter_reports_no_live_particles_and_finishes() {
    let child_id = child_ref();
    let mut parent = parent_effect(1, vec![sub(SubEmitterEventDesc::Death, child_id, 1)]);
    parent.lifecycle.duration = Some(0.01);
    parent.lifecycle.looping = false;
    parent.initial.lifetime = ParticleValue::constant(0.001);
    let mut child = child_effect();
    child.initial.lifetime = ParticleValue::constant(0.02);

    let mut emitter = TestCpuSystem::from_ref(AssetRef::nil());
    step(&mut emitter, &parent);
    release_children(&mut emitter, &parent, &[Some(&child)]);
    assert_eq!(emitter.particle_count(), 0);
    assert_eq!(emitter.sub_emitter_particle_count(), 1);
    assert!(emitter.core().has_live_particles());

    step(&mut emitter, &parent);
    release_children(&mut emitter, &parent, &[Some(&child)]);
    assert_eq!(emitter.sub_emitter_particle_count(), 0);
    assert!(!emitter.core().sub_emitters.is_empty());
    assert!(!emitter.core().has_live_particles());
    assert_eq!(emitter.state(), crate::ParticleSystemState::Finishing);

    step(&mut emitter, &parent);
    assert_eq!(emitter.state(), crate::ParticleSystemState::Stopped);
    assert!(emitter.is_stopped());
    assert!(emitter.take_finished());
}
