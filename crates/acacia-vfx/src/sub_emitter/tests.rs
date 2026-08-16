use super::*;
use acacia_core::AssetId;

use crate::effect::{Burst, EmitterShapeDesc, SubEmitterEventDesc};
use crate::emitter::{ParticleBackend, ParticleSystem3D};
use crate::events::CollisionProvider;

const STEP: f32 = 0.016;
const ORIGIN: Vec3 = Vec3::new(1.0, 2.0, 3.0);

/// A parent effect that releases exactly `count` particles at `t = 0` and holds
/// them still, so a firing's spawn site is exactly the emitter position.
fn parent_effect(count: u32, subs: Vec<SubEmitterDesc>) -> ParticleEffect {
    ParticleEffect {
        spawn_rate: 0.0,
        speed_range: (0.0, 0.0),
        lifetime_range: (5.0, 5.0),
        max_particles: 16,
        shape: EmitterShapeDesc::Point,
        bursts: vec![Burst {
            time: 0.0,
            count,
            cycles: 0,
            interval: 0.0,
        }],
        sub_emitters: subs,
        ..Default::default()
    }
}

/// A child effect whose particles are motionless and long-lived, so a release
/// can be checked by position without modeling the child's own motion.
fn child_effect() -> ParticleEffect {
    ParticleEffect {
        spawn_rate: 0.0,
        speed_range: (0.0, 0.0),
        lifetime_range: (5.0, 5.0),
        max_particles: 64,
        shape: EmitterShapeDesc::Point,
        ..Default::default()
    }
}

fn sub(event: SubEmitterEventDesc, effect: AssetRef<ParticleEffect>, count: u32) -> SubEmitterDesc {
    SubEmitterDesc {
        event,
        effect,
        count,
    }
}

fn child_ref() -> AssetRef<ParticleEffect> {
    AssetRef::new(AssetId::new())
}

/// Reports the same hit for every swept segment, so a collision firing can be
/// tested without a physics backend.
struct AlwaysHit {
    position: Vec3,
    normal: Vec3,
}

impl CollisionProvider for AlwaysHit {
    fn raycast(&self, _prev: Vec3, _curr: Vec3, _layers: u32) -> Option<ParticleCollisionEvent> {
        Some(ParticleCollisionEvent {
            position: self.position,
            normal: self.normal,
            collided: None,
        })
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
    let mut emitter = ParticleSystem3D::from_ref(AssetRef::nil());

    emitter.simulate_step(&parent, STEP, ORIGIN, |v| v);
    assert_eq!(emitter.particle_count(), 2, "parent burst spawned");
    assert_eq!(emitter.birth_points().len(), 2, "births were captured");
    assert_eq!(emitter.sub_emitter_particle_count(), 0, "not released yet");

    emitter.simulate_sub_emitters(&parent, &[Some(&child)], STEP);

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
    parent.lifetime_range = (0.001, 0.001);
    assert!(!parent.events.death, "death events stay opt-in");
    let child = child_effect();
    let mut emitter = ParticleSystem3D::from_ref(AssetRef::nil());

    emitter.simulate_step(&parent, STEP, ORIGIN, |v| v);
    assert_eq!(emitter.particle_count(), 0, "both parent particles expired");
    emitter.simulate_sub_emitters(&parent, &[Some(&child)], STEP);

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
    parent.speed_range = (1.0, 1.0);
    assert!(!parent.events.collision, "collision events stay opt-in");
    let child = child_effect();
    let hit = AlwaysHit {
        position: Vec3::new(-4.0, 0.5, 7.0),
        normal: Vec3::X,
    };
    let provider: &dyn CollisionProvider = &hit;
    let mut emitter = ParticleSystem3D::from_ref(AssetRef::nil());

    emitter.simulate_step_with_collision(
        &parent,
        STEP,
        ORIGIN,
        |v| v,
        None,
        true,
        None,
        None,
        Some(provider),
    );
    assert_eq!(emitter.collision_events().len(), 2);
    emitter.simulate_sub_emitters(&parent, &[Some(&child)], STEP);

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
    parent.lifetime_range = (0.001, 0.001);
    let child = child_effect();
    let mut emitter = ParticleSystem3D::from_ref(AssetRef::nil());

    emitter.simulate_step(&parent, STEP, ORIGIN, |v| v);
    emitter.simulate_sub_emitters(&parent, &[Some(&child), Some(&child)], STEP);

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
    child.max_particles = 7;
    let mut emitter = ParticleSystem3D::from_ref(AssetRef::nil());

    emitter.simulate_step(&parent, STEP, ORIGIN, |v| v);
    emitter.simulate_sub_emitters(&parent, &[Some(&child)], STEP);

    // 4 births x 10 requested = 40, clamped to the child's own cap.
    assert_eq!(emitter.sub_emitter_particle_count(), 7);
}

#[test]
fn released_children_keep_simulating_after_the_parent_particle_is_gone() {
    let child_id = child_ref();
    let mut parent = parent_effect(1, vec![sub(SubEmitterEventDesc::Death, child_id, 1)]);
    parent.lifetime_range = (0.001, 0.001);
    let mut child = child_effect();
    // A child that outlives one step but not two.
    child.lifetime_range = (0.02, 0.02);
    child.speed_range = (2.0, 2.0);
    let mut emitter = ParticleSystem3D::from_ref(AssetRef::nil());

    emitter.simulate_step(&parent, STEP, ORIGIN, |v| v);
    emitter.simulate_sub_emitters(&parent, &[Some(&child)], STEP);
    assert_eq!(emitter.sub_emitter_particle_count(), 1);
    let after_release = emitter.sub_emitter_states()[0].particles().positions()[0];
    assert!(
        (after_release - ORIGIN).length() > 0.0,
        "the child integrated its own motion on the release step"
    );

    // Second step: no new parent particles (the burst is spent), and the child
    // ages past its lifetime and is collected.
    emitter.simulate_step(&parent, STEP, ORIGIN, |v| v);
    emitter.simulate_sub_emitters(&parent, &[Some(&child)], STEP);
    assert_eq!(emitter.sub_emitter_particle_count(), 0);
}

// ---------------------------------------------------------------------------
// Gating
// ---------------------------------------------------------------------------

#[test]
fn an_unresolved_child_effect_releases_nothing() {
    let child_id = child_ref();
    let parent = parent_effect(2, vec![sub(SubEmitterEventDesc::Birth, child_id, 3)]);
    let mut emitter = ParticleSystem3D::from_ref(AssetRef::nil());

    emitter.simulate_step(&parent, STEP, ORIGIN, |v| v);
    // Still loading: one authored entry, no resolved effect.
    emitter.simulate_sub_emitters(&parent, &[None], STEP);
    assert_eq!(emitter.sub_emitter_particle_count(), 0);
    // A caller that resolved nothing at all is the same case.
    emitter.simulate_sub_emitters(&parent, &[], STEP);
    assert_eq!(emitter.sub_emitter_particle_count(), 0);
    assert_eq!(emitter.sub_emitter_states().len(), 1, "state still tracked");
}

#[test]
fn a_gpu_backed_emitter_releases_nothing_on_the_cpu() {
    let child_id = child_ref();
    let parent = parent_effect(2, vec![sub(SubEmitterEventDesc::Birth, child_id, 3)]);
    let child = child_effect();
    let mut emitter = ParticleSystem3D::from_ref(AssetRef::nil());

    // Capture births on the CPU, then hand the emitter to the GPU backend.
    emitter.simulate_step(&parent, STEP, ORIGIN, |v| v);
    emitter.backend = ParticleBackend::Gpu;
    emitter.simulate_sub_emitters(&parent, &[Some(&child)], STEP);

    assert_eq!(emitter.sub_emitter_particle_count(), 0);
}

#[test]
fn stopping_the_emitter_clears_released_children() {
    let child_id = child_ref();
    let parent = parent_effect(2, vec![sub(SubEmitterEventDesc::Birth, child_id, 3)]);
    let child = child_effect();
    let mut emitter = ParticleSystem3D::from_ref(AssetRef::nil());

    emitter.simulate_step(&parent, STEP, ORIGIN, |v| v);
    emitter.simulate_sub_emitters(&parent, &[Some(&child)], STEP);
    assert_eq!(emitter.sub_emitter_particle_count(), 6);

    emitter.stop();
    assert_eq!(emitter.sub_emitter_particle_count(), 0);
    assert_eq!(emitter.birth_points().len(), 0);
}

#[test]
fn an_effect_without_sub_emitters_captures_nothing() {
    let parent = parent_effect(2, Vec::new());
    let mut emitter = ParticleSystem3D::from_ref(AssetRef::nil());

    emitter.simulate_step(&parent, STEP, ORIGIN, |v| v);

    assert_eq!(emitter.particle_count(), 2);
    assert!(emitter.birth_points().is_empty());
    assert!(emitter.death_events().is_empty());
    assert!(emitter.collision_events().is_empty());
    emitter.simulate_sub_emitters(&parent, &[], STEP);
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
    let mut emitter = ParticleSystem3D::from_ref(AssetRef::nil());

    emitter.simulate_step(&parent, STEP, ORIGIN, |v| v);
    emitter.simulate_sub_emitters(&parent, &[Some(&child)], STEP);
    // Exactly the released children: one firing x two, and no grandchildren.
    assert_eq!(emitter.sub_emitter_states().len(), 1);
    assert_eq!(emitter.sub_emitter_particle_count(), 2);

    // Repeated steps never grow a second level either.
    for _ in 0..4 {
        emitter.simulate_step(&parent, STEP, ORIGIN, |v| v);
        emitter.simulate_sub_emitters(&parent, &[Some(&child)], STEP);
    }
    assert_eq!(emitter.sub_emitter_states().len(), 1);
    assert_eq!(emitter.sub_emitter_particle_count(), 2);
}

// ---------------------------------------------------------------------------
// 2D
// ---------------------------------------------------------------------------

#[cfg(feature = "particles2d")]
#[test]
fn a_2d_emitter_releases_children_the_same_way() {
    use crate::emitter::ParticleSystem2D;
    use glam::Vec2;

    let child_id = child_ref();
    let parent = parent_effect(3, vec![sub(SubEmitterEventDesc::Birth, child_id, 2)]);
    let child = child_effect();
    let mut emitter = ParticleSystem2D::from_ref(AssetRef::nil());
    let origin = Vec2::new(4.0, -1.0);

    emitter.simulate_step(&parent, STEP, origin, |v| v);
    emitter.simulate_sub_emitters(&parent, &[Some(&child)], STEP);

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
    let mut states: Vec<SubEmitterState<Vec3>> = Vec::new();

    sync_states(&mut states, &descs);
    assert_eq!(states.len(), 1);
    assert_eq!(states[0].effect(), first);
    assert_eq!(states[0].event(), SubEmitterEvent::Death);

    // A live child particle survives a no-change sync...
    *states[0].particles_mut() = ParticleBuffer::with_capacity(1);
    states[0].particles_mut().push(Vec3::ZERO, Vec3::ZERO, 1.0);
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
        position: Vec3::X,
        velocity: Vec3::Y,
    }];
    let deaths = [ParticleDeathEvent {
        position: Vec3::new(1.0, 2.0, 3.0),
        velocity: Vec3::new(4.0, 5.0, 6.0),
        lifetime: 1.0,
    }];
    let collisions = [ParticleCollisionEvent {
        position: Vec3::new(7.0, 8.0, 9.0),
        normal: Vec3::NEG_Z,
        collided: None,
    }];
    let sources = TriggerSources::<Vec3> {
        births: &births,
        deaths: &deaths,
        collisions: &collisions,
    };

    assert_eq!(sources.len(SubEmitterEvent::Birth), 1);
    assert!(!sources.is_empty(SubEmitterEvent::Death));
    assert_eq!(
        sources.get(SubEmitterEvent::Death, 0).map(|p| p.position),
        Some(Vec3::new(1.0, 2.0, 3.0))
    );
    // A collision hands the child the surface normal, not the incoming velocity.
    assert_eq!(
        sources
            .get(SubEmitterEvent::Collision, 0)
            .map(|p| p.velocity),
        Some(Vec3::NEG_Z)
    );
    assert!(sources.get(SubEmitterEvent::Birth, 1).is_none());

    let empty = TriggerSources::<Vec3> {
        births: &[],
        deaths: &[],
        collisions: &[],
    };
    assert!(empty.is_empty(SubEmitterEvent::Collision));
}

#[test]
fn rotate_from_dir_3d_carries_local_y_onto_the_direction() {
    let rotate = rotate_from_dir_3d(Vec3::new(3.0, 0.0, 0.0));
    let mapped = rotate(Vec3::Y);
    assert!((mapped - Vec3::X).length() < 1.0e-5, "{mapped:?}");

    // A motionless parent particle keeps the child's authored orientation.
    let identity = rotate_from_dir_3d(Vec3::ZERO);
    assert_eq!(identity(Vec3::Y), Vec3::Y);
    let non_finite = rotate_from_dir_3d(Vec3::new(f32::NAN, 0.0, 0.0));
    assert_eq!(non_finite(Vec3::Y), Vec3::Y);
}

#[test]
fn rotate_from_dir_2d_carries_local_y_onto_the_direction() {
    let rotate = rotate_from_dir_2d(Vec2::new(2.0, 0.0));
    let mapped = rotate(Vec2::Y);
    assert!((mapped - Vec2::X).length() < 1.0e-5, "{mapped:?}");

    let back = rotate_from_dir_2d(Vec2::NEG_Y);
    let mapped = back(Vec2::Y);
    assert!((mapped - Vec2::NEG_Y).length() < 1.0e-5, "{mapped:?}");

    let identity = rotate_from_dir_2d(Vec2::ZERO);
    assert_eq!(identity(Vec2::Y), Vec2::Y);
    let non_finite = rotate_from_dir_2d(Vec2::new(0.0, f32::INFINITY));
    assert_eq!(non_finite(Vec2::Y), Vec2::Y);
}

#[test]
fn advancing_a_child_ignores_a_non_finite_delta() {
    let mut state = SubEmitterState::<Vec3>::new(child_ref(), SubEmitterEvent::Death);
    *state.particles_mut() = ParticleBuffer::with_capacity(1);
    state
        .particles_mut()
        .push(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), 10.0);

    advance_sub_particles(&mut state, &[], f32::NAN);
    assert_eq!(state.elapsed(), 0.0);
    assert_eq!(state.particles().positions()[0], Vec3::ZERO);

    advance_sub_particles(&mut state, &[], 0.5);
    assert_eq!(state.elapsed(), 0.5);
    assert_eq!(state.particles().positions()[0], Vec3::new(0.5, 0.0, 0.0));
}
