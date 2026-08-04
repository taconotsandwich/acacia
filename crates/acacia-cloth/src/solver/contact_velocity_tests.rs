use acacia_app::App;
use acacia_core::Entity;
use acacia_ecs::{FixedTimestep, GlobalTransform3D};
use glam::Vec3;

use super::simulate;
use crate::cloth_data::{
    ClothData, ClothParticle, ClothSkinningCoefficient, ClothSphereCollider, SphereColliderDef,
};
use crate::generate::ClothGeometry;
use crate::simulation_plugin::ClothSimulationPlugin;

const FIXED_DT: f32 = 1.0 / 60.0;
const PIN_HEIGHT: f32 = 3.0;
const SPEED_CAP: f32 = 5.0;
const SPHERE_RADIUS: f32 = 0.6;
const SWEEP_CENTER_Y: f32 = 0.5;
const SWEEP_AMPLITUDE: f32 = 1.19;
const SWEEP_PEAK_SPEED: f32 = 0.9;
const SWEEP_ANGULAR_SPEED: f32 = SWEEP_PEAK_SPEED / SWEEP_AMPLITUDE;

struct SweepMetrics {
    peak_speed: f32,
    max_height: f32,
    peak_step: usize,
    peak_particle: usize,
    peak_velocity: Vec3,
    peak_position: Vec3,
}

fn curtain_geometry() -> ClothGeometry {
    let mut positions = Vec::with_capacity(25);
    for row in 0..5 {
        for column in 0..5 {
            positions.push([
                column as f32 * 0.5 - 1.0,
                PIN_HEIGHT - row as f32 * 0.5,
                0.0,
            ]);
        }
    }

    let mut indices = Vec::with_capacity(96);
    for row in 0..4 {
        for column in 0..4 {
            let top_left = (row * 5 + column) as u32;
            let top_right = top_left + 1;
            let bottom_left = top_left + 5;
            let bottom_right = bottom_left + 1;
            indices.extend_from_slice(&[
                top_left,
                top_right,
                bottom_left,
                top_right,
                bottom_right,
                bottom_left,
            ]);
        }
    }

    ClothGeometry::from_topology(&positions, &indices).expect("the curtain topology is valid")
}

fn simulation_app() -> App {
    let mut app = App::new();
    app.add_plugin(ClothSimulationPlugin);
    app.add_resource(FixedTimestep {
        fixed_delta_secs: FIXED_DT,
        delta_secs: FIXED_DT,
        ..FixedTimestep::new()
    });
    app
}

fn place_sphere(app: &mut App, body: Entity, center: Vec3) {
    app.world.insert(
        body,
        GlobalTransform3D {
            position: center,
            ..GlobalTransform3D::identity()
        },
    );
}

fn sweep_metrics(solver_frequency: u32) -> SweepMetrics {
    let mut app = simulation_app();
    let body = app.world.spawn();
    // The curtain's bottom edge is y = 1.0, while the sphere reaches y = 1.1.
    // Its in-plane sinusoid has peak speed amplitude * angular speed = 0.9.
    place_sphere(
        &mut app,
        body,
        Vec3::new(-SWEEP_AMPLITUDE, SWEEP_CENTER_Y, 0.0),
    );

    let mut cloth = ClothData {
        coefficients: vec![ClothSkinningCoefficient::default(); 5],
        solver_frequency,
        bend_stiffness: 0.2,
        damping: 0.1,
        use_gravity: true,
        gravity: Vec3::new(0.0, -9.81, 0.0),
        sphere_colliders: vec![ClothSphereCollider {
            entity: body,
            center: Vec3::ZERO,
            radius: SPHERE_RADIUS,
        }],
        ..Default::default()
    };
    curtain_geometry().apply_to(&mut cloth);
    let cloth_entity = app.world.spawn();
    app.world.insert(cloth_entity, cloth);

    let mut metrics = SweepMetrics {
        peak_speed: 0.0,
        max_height: f32::NEG_INFINITY,
        peak_step: 0,
        peak_particle: 0,
        peak_velocity: Vec3::ZERO,
        peak_position: Vec3::ZERO,
    };
    for step in 0..480 {
        let time = step as f32 * FIXED_DT;
        place_sphere(
            &mut app,
            body,
            Vec3::new(
                SWEEP_AMPLITUDE * (SWEEP_ANGULAR_SPEED * time - std::f32::consts::FRAC_PI_2).sin(),
                SWEEP_CENTER_Y,
                0.0,
            ),
        );
        app.update();

        let cloth = app.world.get::<ClothData>(cloth_entity).unwrap();
        for (particle_index, particle) in cloth.particles.iter().enumerate() {
            let speed = particle.velocity.length();
            if speed > metrics.peak_speed {
                metrics.peak_speed = speed;
                metrics.peak_step = step;
                metrics.peak_particle = particle_index;
                metrics.peak_velocity = particle.velocity;
                metrics.peak_position = particle.position;
            }
            metrics.max_height = metrics.max_height.max(particle.position.y);
        }
    }
    metrics
}

#[test]
fn sphere_sweep_does_not_eject_a_pinned_curtain() {
    let metrics = sweep_metrics(4);

    assert!(
        metrics.peak_speed < SPEED_CAP,
        "sphere sweep peak speed must stay below {SPEED_CAP}, got {} at step {} particle {} with velocity {} at {}",
        metrics.peak_speed,
        metrics.peak_step,
        metrics.peak_particle,
        metrics.peak_velocity,
        metrics.peak_position
    );
    assert!(
        metrics.max_height <= PIN_HEIGHT + 0.05,
        "the curtain must stay below its pin rail, max y = {}",
        metrics.max_height
    );
}

#[test]
fn sphere_sweep_speed_does_not_scale_with_substeps() {
    for solver_frequency in [1, 8] {
        let metrics = sweep_metrics(solver_frequency);
        assert!(
            metrics.peak_speed < SPEED_CAP,
            "frequency {solver_frequency} peak speed must stay below {SPEED_CAP}, got {} at step {} particle {} with velocity {} at {}",
            metrics.peak_speed,
            metrics.peak_step,
            metrics.peak_particle,
            metrics.peak_velocity,
            metrics.peak_position
        );
    }
}

#[test]
fn static_sphere_deep_overlap_does_not_impart_velocity() {
    let mut cloth = ClothData {
        solver_frequency: 8,
        use_gravity: false,
        particles: vec![ClothParticle::new(Vec3::new(0.2, 0.0, 0.0), 1.0)],
        resolved_spheres: vec![SphereColliderDef {
            center: Vec3::ZERO,
            radius: 1.0,
        }],
        ..Default::default()
    };

    simulate(&mut cloth, FIXED_DT);

    let particle = &cloth.particles[0];
    assert!(
        (particle.position.length() - 1.0).abs() < 1e-5,
        "particle must finish on the sphere surface, position = {}",
        particle.position
    );
    assert!(
        particle.velocity.length() < 1e-5,
        "static pushout must not impart speed, velocity = {}",
        particle.velocity
    );
}

#[test]
fn moving_sphere_imparts_only_its_own_speed() {
    let collider_speed = 0.6;
    let mut app = simulation_app();
    let body = app.world.spawn();
    place_sphere(&mut app, body, Vec3::ZERO);
    let cloth_entity = app.world.spawn();
    app.world.insert(
        cloth_entity,
        ClothData {
            solver_frequency: 8,
            use_gravity: false,
            particles: vec![ClothParticle::new(Vec3::X, 1.0)],
            sphere_colliders: vec![ClothSphereCollider {
                entity: body,
                center: Vec3::ZERO,
                radius: 1.0,
            }],
            ..Default::default()
        },
    );

    app.update();
    place_sphere(
        &mut app,
        body,
        Vec3::new(collider_speed * FIXED_DT, 0.0, 0.0),
    );
    app.update();

    let velocity = app.world.get::<ClothData>(cloth_entity).unwrap().particles[0].velocity;
    assert!(
        (velocity.x - collider_speed).abs() < 1e-4,
        "particle normal speed must match collider speed {collider_speed}, got {velocity}"
    );
    assert!(velocity.y.abs() < 1e-6 && velocity.z.abs() < 1e-6);
}
