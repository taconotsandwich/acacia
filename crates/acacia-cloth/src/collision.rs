use crate::cloth_data::{CapsuleColliderDef, ClothParticle, SphereColliderDef};

/// Resolve particle-sphere collisions.
///
/// For each particle, if its distance to the sphere center is less than
/// `sphere.radius + skin_thickness`, push the particle to the surface.
pub fn solve_sphere_collisions(
    particles: &mut [ClothParticle],
    colliders: &[SphereColliderDef],
    skin_thickness: f32,
) {
    for p in particles.iter_mut() {
        if p.inv_mass == 0.0 {
            continue;
        }
        for sphere in colliders {
            let to_particle = p.position - sphere.center;
            let dist = to_particle.length();
            let min_dist = sphere.radius + skin_thickness;

            if dist < min_dist && dist > 1e-7 {
                let normal = to_particle / dist;
                p.position = sphere.center + normal * min_dist;
            }
        }
    }
}

/// Resolve particle-capsule collisions.
///
/// A capsule is defined by a line segment (start, end) and a radius. For each
/// particle, project it onto the segment, compute the distance to the closest
/// point, and push the particle out if it falls within the capsule radius.
pub fn solve_capsule_collisions(
    particles: &mut [ClothParticle],
    colliders: &[CapsuleColliderDef],
    skin_thickness: f32,
) {
    for p in particles.iter_mut() {
        if p.inv_mass == 0.0 {
            continue;
        }
        for capsule in colliders {
            let seg = capsule.end - capsule.start;
            let seg_len_sq = seg.length_squared();

            // Degenerate capsule (zero-length segment) -> treat as sphere
            let closest = if seg_len_sq < 1e-7 {
                capsule.start
            } else {
                let t = (p.position - capsule.start).dot(seg) / seg_len_sq;
                let t = t.clamp(0.0, 1.0);
                capsule.start + seg * t
            };

            let to_particle = p.position - closest;
            let dist = to_particle.length();
            let min_dist = capsule.radius + skin_thickness;

            if dist < min_dist && dist > 1e-7 {
                let normal = to_particle / dist;
                p.position = closest + normal * min_dist;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloth_data::{CapsuleColliderDef, ClothParticle, SphereColliderDef};
    use glam::Vec3;

    #[test]
    fn sphere_pushes_particle_out() {
        let mut particles = vec![ClothParticle::new(Vec3::new(0.3, 0.0, 0.0), 1.0)];
        let colliders = vec![SphereColliderDef {
            center: Vec3::ZERO,
            radius: 1.0,
        }];

        solve_sphere_collisions(&mut particles, &colliders, 0.0);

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

        solve_sphere_collisions(&mut particles, &colliders, 0.0);

        assert_eq!(particles[0].position, original);
    }

    #[test]
    fn sphere_with_skin_thickness() {
        let mut particles = vec![ClothParticle::new(Vec3::new(1.05, 0.0, 0.0), 1.0)];
        let colliders = vec![SphereColliderDef {
            center: Vec3::ZERO,
            radius: 1.0,
        }];

        solve_sphere_collisions(&mut particles, &colliders, 0.1);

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

        solve_sphere_collisions(&mut particles, &colliders, 0.0);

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

        solve_capsule_collisions(&mut particles, &colliders, 0.0);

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

        solve_capsule_collisions(&mut particles, &colliders, 0.0);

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

        solve_capsule_collisions(&mut particles, &colliders, 0.0);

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

        solve_capsule_collisions(&mut particles, &colliders, 0.0);

        let dist = particles[0].position.distance(Vec3::ZERO);
        assert!(
            (dist - 1.0).abs() < 1e-5,
            "degenerate capsule should act as sphere, dist = {}",
            dist
        );
    }
}
