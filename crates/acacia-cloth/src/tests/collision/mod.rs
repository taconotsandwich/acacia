use super::*;
use crate::cloth_data::{CapsuleColliderDef, Cloth, ClothParticle, ClothSkinningCoefficient, SphereColliderDef};
use crate::solver::simulate;
use acacia_core::Vector3;
use glam::Vec3;

/// A capsule laid along X is a rail: the contact normal is perpendicular to
/// the slide, so what a contact can take away from the particle is exactly
/// the tangential motion friction is about.
fn slid_along_a_rail(friction: f32) -> Cloth {
    let mut cloth = Cloth {
        solver_frequency: 10,
        use_gravity: true,
        gravity: Vector3::new(0.0, -9.81, 0.0),
        friction,
        particles: vec![ClothParticle {
            position: Vec3::new(0.0, 1.0, 0.0),
            prev_position: Vec3::new(0.0, 1.0, 0.0),
            velocity: Vec3::new(2.0, 0.0, 0.0),
            inv_mass: 1.0,
        }],
        resolved_capsules: vec![CapsuleColliderDef {
            start: Vec3::new(-8.0, 0.0, 0.0),
            end: Vec3::new(8.0, 0.0, 0.0),
            radius: 1.0,
        }],
        ..Default::default()
    };
    for _ in 0..60 {
        simulate(&mut cloth, 1.0 / 60.0);
    }
    cloth
}

#[test]
fn friction_slows_a_sliding_contact() {
    let free = slid_along_a_rail(0.0);
    let rough = slid_along_a_rail(0.5);

    assert!(
        free.particles[0].position.x > 1.9,
        "a frictionless slide keeps its speed, x = {}",
        free.particles[0].position.x
    );
    assert!(
        rough.particles[0].position.x < 0.25 * free.particles[0].position.x,
        "friction must eat the slide: rough x = {}, free x = {}",
        rough.particles[0].position.x,
        free.particles[0].position.x
    );
    assert!(
        rough.particles[0].position.x > 0.0,
        "friction damps the slide, it does not reverse it"
    );
}

/// Drop one particle straight down the sphere's axis so the contact normal
/// is exactly +Y and the resting height is exactly the contact distance.
fn dropped_onto_a_sphere(coefficients: Vec<ClothSkinningCoefficient>) -> f32 {
    let mut cloth = Cloth {
        solver_frequency: 10,
        use_gravity: true,
        gravity: Vector3::new(0.0, -9.81, 0.0),
        coefficients,
        particles: vec![ClothParticle::new(Vec3::new(0.0, 3.0, 0.0), 1.0)],
        resolved_spheres: vec![SphereColliderDef {
            center: Vec3::ZERO,
            radius: 1.0,
        }],
        ..Default::default()
    };
    for _ in 0..120 {
        simulate(&mut cloth, 1.0 / 60.0);
    }
    cloth.particles[0].position.y
}

#[test]
fn an_authored_collision_sphere_holds_its_vertex_further_out() {
    assert_eq!(dropped_onto_a_sphere(Vec::new()), 1.0);
    assert_eq!(
        dropped_onto_a_sphere(vec![ClothSkinningCoefficient {
            max_distance: 1.0,
            collision_sphere_distance: 0.5,
        }]),
        1.5
    );
}

#[test]
fn a_vertex_without_an_authored_sphere_rests_where_it_always_did() {
    // Zero, negative and NaN are all "no sphere", and a coefficient list
    // shorter than the particle list leaves the rest without one.
    for distance in [0.0, -1.0, f32::NAN] {
        assert_eq!(
            dropped_onto_a_sphere(vec![ClothSkinningCoefficient {
                max_distance: 1.0,
                collision_sphere_distance: distance,
            }]),
            1.0,
            "collision sphere distance {distance} must read as no sphere"
        );
    }
}

/// A particle that arrived at a contact partly along the surface: the
/// projection puts it at the top of the sphere, and the motion that got it
/// there splits into 0.2 across the surface and 1.0 into it.
fn sliding_into_the_top_of_a_sphere() -> (Vec<ClothParticle>, Vec<SphereColliderDef>) {
    (
        vec![ClothParticle {
            position: Vec3::new(0.0, 0.5, 0.0),
            prev_position: Vec3::new(-0.2, 0.0, 0.0),
            velocity: Vec3::ZERO,
            inv_mass: 1.0,
        }],
        vec![SphereColliderDef {
            center: Vec3::ZERO,
            radius: 1.0,
        }],
    )
}

#[test]
fn a_frictionless_contact_is_exactly_the_surface_projection() {
    let (mut particles, colliders) = sliding_into_the_top_of_a_sphere();

    solve_sphere_collisions(&mut particles, &colliders, ContactParams::skin(0.0));

    assert_eq!(particles[0].position, Vec3::new(0.0, 1.0, 0.0));
}

#[test]
fn friction_removes_its_share_of_the_tangential_motion() {
    let (mut particles, colliders) = sliding_into_the_top_of_a_sphere();

    solve_sphere_collisions(
        &mut particles,
        &colliders,
        ContactParams {
            skin_thickness: 0.0,
            friction: 0.5,
            coefficients: &[],
        },
    );

    // Half of the 0.2 travelled across the surface is rubbed off; the
    // normal share of the motion is the contact's business, not friction's.
    assert_eq!(particles[0].position, Vec3::new(-0.1, 1.0, 0.0));
}

#[test]
fn friction_beyond_full_does_not_reverse_the_slide() {
    let (mut particles, colliders) = sliding_into_the_top_of_a_sphere();

    solve_sphere_collisions(
        &mut particles,
        &colliders,
        ContactParams {
            skin_thickness: 0.0,
            friction: 4.0,
            coefficients: &[],
        },
    );

    assert_eq!(particles[0].position, Vec3::new(-0.2, 1.0, 0.0));
}

#[test]
fn an_authored_collision_sphere_adds_to_the_skin() {
    let coefficients = [
        ClothSkinningCoefficient {
            max_distance: 1.0,
            collision_sphere_distance: 0.0,
        },
        ClothSkinningCoefficient {
            max_distance: 1.0,
            collision_sphere_distance: 0.5,
        },
    ];
    let mut particles = vec![
        ClothParticle::new(Vec3::new(0.0, 0.5, 0.0), 1.0),
        ClothParticle::new(Vec3::new(0.0, -0.5, 0.0), 1.0),
        // No coefficient of its own: no collision sphere.
        ClothParticle::new(Vec3::new(0.5, 0.0, 0.0), 1.0),
    ];
    let colliders = vec![SphereColliderDef {
        center: Vec3::ZERO,
        radius: 1.0,
    }];

    solve_sphere_collisions(
        &mut particles,
        &colliders,
        ContactParams {
            skin_thickness: 0.1,
            friction: 0.0,
            coefficients: &coefficients,
        },
    );

    assert_eq!(particles[0].position, Vec3::new(0.0, 1.1, 0.0));
    assert_eq!(particles[1].position, Vec3::new(0.0, -1.6, 0.0));
    assert_eq!(particles[2].position, Vec3::new(1.1, 0.0, 0.0));
}

#[test]
fn a_vertex_collision_radius_reads_only_a_positive_authored_sphere() {
    let coefficients = [
        ClothSkinningCoefficient {
            max_distance: 1.0,
            collision_sphere_distance: 0.25,
        },
        ClothSkinningCoefficient {
            max_distance: 1.0,
            collision_sphere_distance: 0.0,
        },
        ClothSkinningCoefficient {
            max_distance: 1.0,
            collision_sphere_distance: -0.5,
        },
        ClothSkinningCoefficient {
            max_distance: 1.0,
            collision_sphere_distance: f32::NAN,
        },
    ];

    assert_eq!(vertex_collision_radius(&coefficients, 0), 0.25);
    assert_eq!(vertex_collision_radius(&coefficients, 1), 0.0);
    assert_eq!(vertex_collision_radius(&coefficients, 2), 0.0);
    assert_eq!(vertex_collision_radius(&coefficients, 3), 0.0);
    // Past the end of a short list, and against no list at all.
    assert_eq!(vertex_collision_radius(&coefficients, 4), 0.0);
    assert_eq!(vertex_collision_radius(&[], 0), 0.0);
}

#[test]
fn sphere_pushes_particle_out() {
    let mut particles = vec![ClothParticle::new(Vec3::new(0.3, 0.0, 0.0), 1.0)];
    let colliders = vec![SphereColliderDef {
        center: Vec3::ZERO,
        radius: 1.0,
    }];

    solve_sphere_collisions(&mut particles, &colliders, ContactParams::skin(0.0));

    let dist = particles[0].position.distance(Vec3::ZERO);
    assert!(
        (dist - 1.0).abs() < 1e-5,
        "particle should be on sphere surface, dist = {}",
        dist
    );
    // Should be pushed in +X direction
    assert!(particles[0].position.x > 0.0);
}

#[test]
fn sphere_does_not_move_outside_particle() {
    let original = Vec3::new(2.0, 0.0, 0.0);
    let mut particles = vec![ClothParticle::new(original, 1.0)];
    let colliders = vec![SphereColliderDef {
        center: Vec3::ZERO,
        radius: 1.0,
    }];

    solve_sphere_collisions(&mut particles, &colliders, ContactParams::skin(0.0));

    assert_eq!(particles[0].position, original);
}

#[test]
fn sphere_with_skin_thickness() {
    let mut particles = vec![ClothParticle::new(Vec3::new(1.05, 0.0, 0.0), 1.0)];
    let colliders = vec![SphereColliderDef {
        center: Vec3::ZERO,
        radius: 1.0,
    }];

    solve_sphere_collisions(&mut particles, &colliders, ContactParams::skin(0.1));

    let dist = particles[0].position.distance(Vec3::ZERO);
    assert!(
        (dist - 1.1).abs() < 1e-5,
        "particle should be at radius + skin, dist = {}",
        dist
    );
}

#[test]
fn pinned_particle_not_affected_by_sphere() {
    let pos = Vec3::new(0.3, 0.0, 0.0);
    let mut particles = vec![ClothParticle::new(pos, 0.0)]; // pinned
    let colliders = vec![SphereColliderDef {
        center: Vec3::ZERO,
        radius: 1.0,
    }];

    solve_sphere_collisions(&mut particles, &colliders, ContactParams::skin(0.0));

    assert_eq!(particles[0].position, pos);
}

#[test]
fn capsule_pushes_particle_out_from_middle() {
    // Capsule along Y axis from (0,0,0) to (0,4,0) with radius 1
    let mut particles = vec![ClothParticle::new(Vec3::new(0.3, 2.0, 0.0), 1.0)];
    let colliders = vec![CapsuleColliderDef {
        start: Vec3::new(0.0, 0.0, 0.0),
        end: Vec3::new(0.0, 4.0, 0.0),
        radius: 1.0,
    }];

    solve_capsule_collisions(&mut particles, &colliders, ContactParams::skin(0.0));

    // Closest point on segment is (0, 2, 0), pushed to radius 1.0 in +X
    assert!(
        (particles[0].position.x - 1.0).abs() < 1e-5,
        "x should be 1.0, got {}",
        particles[0].position.x
    );
    assert!(
        (particles[0].position.y - 2.0).abs() < 1e-5,
        "y should remain 2.0, got {}",
        particles[0].position.y
    );
}

#[test]
fn capsule_pushes_particle_out_near_end() {
    // Capsule from (0,0,0) to (0,4,0), particle inside capsule near the top
    let mut particles = vec![ClothParticle::new(Vec3::new(0.2, 4.5, 0.0), 1.0)];
    let colliders = vec![CapsuleColliderDef {
        start: Vec3::new(0.0, 0.0, 0.0),
        end: Vec3::new(0.0, 4.0, 0.0),
        radius: 1.0,
    }];

    solve_capsule_collisions(&mut particles, &colliders, ContactParams::skin(0.0));

    // Closest point on segment is clamped to (0, 4, 0)
    let closest = Vec3::new(0.0, 4.0, 0.0);
    let dist = particles[0].position.distance(closest);
    assert!(
        (dist - 1.0).abs() < 1e-4,
        "should be at capsule radius from endpoint, dist = {}",
        dist
    );
}

#[test]
fn capsule_does_not_move_outside_particle() {
    let original = Vec3::new(3.0, 2.0, 0.0);
    let mut particles = vec![ClothParticle::new(original, 1.0)];
    let colliders = vec![CapsuleColliderDef {
        start: Vec3::new(0.0, 0.0, 0.0),
        end: Vec3::new(0.0, 4.0, 0.0),
        radius: 1.0,
    }];

    solve_capsule_collisions(&mut particles, &colliders, ContactParams::skin(0.0));

    assert_eq!(particles[0].position, original);
}

#[test]
fn degenerate_capsule_acts_as_sphere() {
    // Zero-length capsule -> sphere
    let mut particles = vec![ClothParticle::new(Vec3::new(0.3, 0.0, 0.0), 1.0)];
    let colliders = vec![CapsuleColliderDef {
        start: Vec3::ZERO,
        end: Vec3::ZERO,
        radius: 1.0,
    }];

    solve_capsule_collisions(&mut particles, &colliders, ContactParams::skin(0.0));

    let dist = particles[0].position.distance(Vec3::ZERO);
    assert!(
        (dist - 1.0).abs() < 1e-5,
        "degenerate capsule should act as sphere, dist = {}",
        dist
    );
}
