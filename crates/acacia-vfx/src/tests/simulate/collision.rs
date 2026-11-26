// -----------------------------------------------------------------------
// Collision response
// -----------------------------------------------------------------------

/// A deterministic plane collider for the swept query.
///
/// Reports a hit whenever the segment crosses the plane `dot(p, normal) = 0`
/// from the positive side, placing the contact where the segment meets it. The
/// hit counter records how many times the simulate step queried this provider,
/// which is what proves events and response share a single query.
struct PlaneProvider {
    normal: Vec3,
    queries: std::cell::Cell<u32>,
    expect_layers: u32,
}

impl PlaneProvider {
    fn new(normal: Vec3) -> Self {
        Self {
            normal,
            queries: std::cell::Cell::new(0),
            expect_layers: u32::MAX,
        }
    }

    #[cfg(feature = "particles3d")]
    fn with_layers(normal: Vec3, expect_layers: u32) -> Self {
        Self {
            normal,
            queries: std::cell::Cell::new(0),
            expect_layers,
        }
    }

    #[cfg(feature = "particles3d")]
    fn queries(&self) -> u32 {
        self.queries.get()
    }
}

impl CollisionProvider for PlaneProvider {
    fn raycast(&self, prev: Vec3, curr: Vec3, layers: u32) -> Option<ParticleCollisionEvent> {
        self.queries.set(self.queries.get() + 1);
        assert_eq!(
            layers, self.expect_layers,
            "raycast ran under the wrong mask"
        );
        let before = prev.dot(self.normal);
        let after = curr.dot(self.normal);
        if before < 0.0 || after > 0.0 {
            return None;
        }
        // Fraction of the segment consumed before the plane is reached.
        let t = before / (before - after);
        Some(ParticleCollisionEvent::new(
            prev + (curr - prev) * t,
            self.normal,
            None,
        ))
    }
}

/// A single particle launched along the emitter's `+Y` at `speed`, on an
/// effect that collides with the world under `collision`.
///
/// A zero-angle, zero-radius cone (3D) and a zero-length edge (2D) both
/// launch every particle along `+Y` from the emitter origin; rotating the
/// emitter aims it.
fn colliding_effect(speed: f32, mut collision: CollisionConfig) -> ParticleEffect {
    collision.mode = CollisionMode::World;
    let mut effect = point_effect(0.0, 10.0);
    effect.lifecycle.max_particles = 100;
    effect.initial.speed = ParticleValue::constant(speed);
    effect.shape = EmitterShapeDesc::Cone {
        angle: 0.0,
        radius: 0.0,
    };
    effect.emission.bursts = vec![Burst::once(0.0, 1)];
    effect.collision = collision;
    effect
}

/// Step a fresh emitter at `+Y` once for a second, aimed along `aim`.
#[cfg(feature = "particles3d")]
fn launch(
    effect: &ParticleEffect,
    provider: &dyn CollisionProvider,
    aim: Vec3,
) -> CpuParticleSystem3D {
    let mut emitter = CpuParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 100;
    let mut env = Env::at(Vec3::new(0.0, 1.0, 0.0));
    env.transform = EmitterTransform::new(
        env.transform.position,
        Quat::from_rotation_arc(Vec3::Y, aim.normalize()),
    );
    env.collision = Some(provider);
    step_env(&mut emitter, effect, 1.0, env);
    emitter
}

/// Spawn one particle at `+Y` moving straight down at the effect's speed, then
/// step it far enough to cross the `y = 0` plane. Returns the emitter after
/// the step.
#[cfg(feature = "particles3d")]
fn drop_onto_plane(effect: &ParticleEffect, provider: &dyn CollisionProvider) -> CpuParticleSystem3D {
    launch(effect, provider, Vec3::NEG_Y)
}

#[cfg(feature = "particles3d")]
#[test]
fn elastic_bounce_preserves_speed_and_flips_the_normal_component() {
    // bounce = 1: the velocity component along the contact normal reverses and
    // the speed is unchanged.
    let effect = colliding_effect(
        2.0,
        CollisionConfig {
            response: true,
            bounce: 1.0,
            ..Default::default()
        },
    );
    let provider = PlaneProvider::new(Vec3::Y);
    let emitter = drop_onto_plane(&effect, &provider);

    assert_eq!(emitter.particle_count(), 1);
    let velocity = emitter.particles().velocities()[0];
    assert!(
        (velocity - Vec3::new(0.0, 2.0, 0.0)).length() < 1e-5,
        "velocity = {velocity}"
    );
}

#[cfg(feature = "particles3d")]
#[test]
fn zero_bounce_cancels_the_normal_component_and_keeps_the_slide() {
    // bounce = 0: the normal component is removed and only the tangential
    // motion survives, so the particle slides along the surface.
    let effect = colliding_effect(
        2.0,
        CollisionConfig {
            response: true,
            bounce: 0.0,
            ..Default::default()
        },
    );
    let provider = PlaneProvider::new(Vec3::Y);
    // Aim down and to the right: the +X half must survive the contact.
    let emitter = launch(&effect, &provider, Vec3::new(1.0, -1.0, 0.0));

    let velocity = emitter.particles().velocities()[0];
    assert!(
        velocity.y.abs() < 1e-5,
        "normal component survived: {velocity}"
    );
    assert!(velocity.x > 0.0, "tangential slide was lost: {velocity}");
}

#[cfg(feature = "particles3d")]
#[test]
fn dampen_removes_a_fraction_of_the_contact_speed() {
    let elastic = colliding_effect(
        2.0,
        CollisionConfig {
            response: true,
            bounce: 1.0,
            ..Default::default()
        },
    );
    let damped = colliding_effect(
        2.0,
        CollisionConfig {
            response: true,
            bounce: 1.0,
            dampen: 0.25,
            ..Default::default()
        },
    );

    let elastic_speed = drop_onto_plane(&elastic, &PlaneProvider::new(Vec3::Y))
        .particles()
        .velocities()[0]
        .length();
    let damped_speed = drop_onto_plane(&damped, &PlaneProvider::new(Vec3::Y))
        .particles()
        .velocities()[0]
        .length();

    assert!(
        (damped_speed - elastic_speed * 0.75).abs() < 1e-5,
        "damped {damped_speed} is not 75% of {elastic_speed}"
    );
}

#[cfg(feature = "particles3d")]
#[test]
fn full_dampen_stops_the_particle_at_the_contact() {
    let effect = colliding_effect(
        2.0,
        CollisionConfig {
            response: true,
            dampen: 1.0,
            ..Default::default()
        },
    );
    let emitter = drop_onto_plane(&effect, &PlaneProvider::new(Vec3::Y));
    let velocity = emitter.particles().velocities()[0];
    assert!(velocity.length() < 1e-5, "velocity = {velocity}");
}

#[cfg(feature = "particles3d")]
#[test]
fn a_bounced_particle_ends_the_step_outside_the_surface() {
    // The step must not end inside or behind the geometry: the particle sits on
    // the outward side of the contact plane, clear of it.
    let effect = colliding_effect(
        5.0,
        CollisionConfig {
            response: true,
            ..Default::default()
        },
    );
    let emitter = drop_onto_plane(&effect, &PlaneProvider::new(Vec3::Y));
    let position = emitter.particles().positions()[0];
    assert!(
        position.y > 0.0,
        "particle ended the step at or through the surface: {position}"
    );
    // ...and at the contact, not carried on along the reflected path.
    assert!(position.y < 0.1, "particle was teleported: {position}");
}

#[cfg(feature = "particles3d")]
#[test]
fn response_runs_without_collision_events_enabled() {
    // The raycast used to be gated purely on the event capture target, so an
    // effect that wanted bounces but no published events never queried at all.
    let effect = colliding_effect(
        2.0,
        CollisionConfig {
            response: true,
            ..Default::default()
        },
    );
    assert!(!effect.events.collision);

    let provider = PlaneProvider::new(Vec3::Y);
    let emitter = drop_onto_plane(&effect, &provider);

    assert!(
        provider.queries() > 0,
        "response did not run the swept query"
    );
    assert!(
        emitter.particles().velocities()[0].y > 0.0,
        "response was not applied"
    );
    // No event opt-in, so nothing is published to the rest of the engine.
    assert!(emitter.collision_events().is_empty());
}

#[cfg(feature = "particles3d")]
#[test]
fn events_without_response_leave_the_particle_untouched() {
    // The pre-existing behavior: a hit is recorded and the particle passes
    // straight through.
    let mut effect = colliding_effect(2.0, CollisionConfig::default());
    effect.events.collision = true;
    assert!(!effect.collision.response);

    let provider = PlaneProvider::new(Vec3::Y);
    let emitter = drop_onto_plane(&effect, &provider);

    assert_eq!(emitter.collision_events().len(), 1);
    let velocity = emitter.particles().velocities()[0];
    let position = emitter.particles().positions()[0];
    assert!((velocity - Vec3::new(0.0, -2.0, 0.0)).length() < 1e-5);
    // Started at y = 1, fell 2 units in the 1 s step, straight through.
    assert!((position.y + 1.0).abs() < 1e-5, "position = {position}");
}

#[cfg(feature = "particles3d")]
#[test]
fn response_and_events_share_one_query_per_particle() {
    let mut effect = colliding_effect(
        2.0,
        CollisionConfig {
            response: true,
            ..Default::default()
        },
    );
    effect.events.collision = true;
    effect.emission.bursts = vec![Burst::once(0.0, 7)];

    let provider = PlaneProvider::new(Vec3::Y);
    let emitter = drop_onto_plane(&effect, &provider);

    assert_eq!(emitter.particle_count(), 7);
    assert_eq!(emitter.collision_events().len(), 7);
    assert_eq!(
        provider.queries(),
        7,
        "each particle must be queried exactly once for both consumers"
    );
}

#[cfg(feature = "particles3d")]
#[test]
fn the_response_query_runs_under_the_authored_layer_mask() {
    let effect = colliding_effect(
        2.0,
        CollisionConfig {
            response: true,
            layers: 0x00C0FFEE,
            ..Default::default()
        },
    );
    // The provider asserts the mask it is handed.
    let provider = PlaneProvider::with_layers(Vec3::Y, 0x00C0FFEE);
    let emitter = drop_onto_plane(&effect, &provider);
    assert_eq!(provider.queries(), 1);
    assert!(emitter.particles().velocities()[0].y > 0.0);
}

#[cfg(feature = "particles3d")]
#[test]
fn lifetime_loss_retires_the_particle_on_contact() {
    // A full lifetime loss kills the particle in the same step it lands: the
    // kill pass runs after integration.
    let effect = colliding_effect(
        2.0,
        CollisionConfig {
            response: true,
            lifetime_loss: 1.0,
            ..Default::default()
        },
    );
    let emitter = drop_onto_plane(&effect, &PlaneProvider::new(Vec3::Y));
    assert_eq!(emitter.particle_count(), 0);

    // Half a lifetime leaves it alive, but half as old again.
    let half = colliding_effect(
        2.0,
        CollisionConfig {
            response: true,
            lifetime_loss: 0.5,
            ..Default::default()
        },
    );
    let emitter = drop_onto_plane(&half, &PlaneProvider::new(Vec3::Y));
    assert_eq!(emitter.particle_count(), 1);
    // age = 1 s stepped + 0.5 * 10 s lifetime lost.
    assert!(
        (emitter.particles().ages()[0] - 6.0).abs() < 1e-5,
        "age = {}",
        emitter.particles().ages()[0]
    );
}

#[cfg(feature = "particles3d")]
#[test]
fn a_missed_segment_leaves_the_particle_alone() {
    // The provider reports no hit for a particle that never reaches the plane:
    // the response must not fire on a miss.
    let effect = colliding_effect(
        0.5,
        CollisionConfig {
            response: true,
            ..Default::default()
        },
    );
    let provider = PlaneProvider::new(Vec3::Y);
    let emitter = drop_onto_plane(&effect, &provider);

    assert_eq!(provider.queries(), 1);
    let velocity = emitter.particles().velocities()[0];
    let position = emitter.particles().positions()[0];
    assert!((velocity - Vec3::new(0.0, -0.5, 0.0)).length() < 1e-5);
    assert!((position.y - 0.5).abs() < 1e-5, "position = {position}");
}

#[cfg(feature = "particles3d")]
#[test]
fn a_ribbon_records_the_bounced_position() {
    // Trail recording runs after integration, so the ribbon must follow the
    // post-bounce path rather than the point the particle would have reached
    // through the surface.
    let mut effect = colliding_effect(
        2.0,
        CollisionConfig {
            response: true,
            ..Default::default()
        },
    );
    effect.render.mode = RenderMode::Trail;

    let emitter = drop_onto_plane(&effect, &PlaneProvider::new(Vec3::Y));
    let trails = emitter.particles().trails().expect("trail enabled");
    assert!(
        trails[0][0].y > 0.0,
        "newest trail sample is through the surface: {}",
        trails[0][0]
    );
    assert_eq!(trails[0][0], emitter.particles().positions()[0]);
}

#[cfg(feature = "particles2d")]
#[test]
fn the_response_applies_to_two_dimensional_emitters() {
    use crate::particles2d::CpuParticleSystem2D;

    let mut effect = colliding_effect(
        2.0,
        CollisionConfig {
            response: true,
            ..Default::default()
        },
    );
    effect.shape = EmitterShapeDesc::Edge { length: 0.0 };
    let provider = PlaneProvider::new(Vec3::Y);
    let mut emitter = CpuParticleSystem2D::new(Handle::new(AssetId::new()));
    emitter.max_particles = 100;
    // Turn the edge's +Y launch half a turn, straight down.
    let mut env = Env::at(Vec2::new(0.0, 1.0));
    env.transform = EmitterTransform::new(env.transform.position, std::f32::consts::PI);
    env.collision = Some(&provider);
    step_env(&mut emitter, &effect, 1.0, env);

    assert_eq!(emitter.particle_count(), 1);
    let velocity = emitter.particles().velocities()[0];
    let position = emitter.particles().positions()[0];
    assert!(
        (velocity - Vec2::new(0.0, 2.0)).length() < 1e-5,
        "velocity = {velocity}"
    );
    assert!(position.y > 0.0, "position = {position}");
}
