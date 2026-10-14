use super::*;

fn at(z: f32) -> ParticleInstance3D {
    ParticleInstance3D {
        position: [0.0, 0.0, z],
        size: 1.0,
        color: 0,
        rotation: 0.0,
        uv_rect: instance::FULL_UV_RECT,
        velocity: [0.0; 3],
    }
}

fn ordered(sort: SortMode, instances: &[ParticleInstance3D], ages: &[f32]) -> Option<Vec<u32>> {
    let mut order = vec![7];
    particle_draw_order(sort, instances, ages, Vec3::ZERO, &mut order).then_some(order)
}

#[test]
fn unsorted_particles_keep_storage_order() {
    let instances = [at(-1.0), at(-5.0)];
    assert_eq!(ordered(SortMode::None, &instances, &[0.0, 1.0]), None);
}

#[test]
fn by_distance_draws_the_farthest_first() {
    let instances = [at(-1.0), at(-10.0), at(-5.0)];
    assert_eq!(
        ordered(SortMode::ByDistance, &instances, &[0.0; 3]),
        Some(vec![1, 2, 0])
    );
}

#[test]
fn oldest_first_puts_newer_particles_on_top() {
    let instances = [at(0.0), at(0.0), at(0.0)];
    let ages = [0.5, 2.0, 0.1];
    assert_eq!(
        ordered(SortMode::OldestFirst, &instances, &ages),
        Some(vec![1, 0, 2])
    );
    assert_eq!(
        ordered(SortMode::YoungestFirst, &instances, &ages),
        Some(vec![2, 0, 1])
    );
}

#[test]
fn ties_keep_storage_order() {
    let instances = [at(-2.0), at(-2.0), at(-2.0)];
    assert_eq!(
        ordered(SortMode::ByDistance, &instances, &[0.0; 3]),
        Some(vec![0, 1, 2])
    );
    assert_eq!(
        ordered(SortMode::OldestFirst, &instances, &[1.0; 3]),
        Some(vec![0, 1, 2])
    );
}

#[test]
fn a_nan_distance_keeps_every_particle_and_the_finite_order() {
    let instances = [at(-1.0), at(f32::NAN), at(-10.0), at(-5.0)];
    let order = ordered(SortMode::ByDistance, &instances, &[0.0; 4]).expect("sorted");
    assert_eq!(order.len(), 4, "no particle dropped");
    let finite: Vec<u32> = order.into_iter().filter(|&i| i != 1).collect();
    assert_eq!(finite, vec![2, 3, 0]);
}

#[test]
fn applying_an_order_rearranges_the_instances() {
    let mut instances = vec![at(-1.0), at(-10.0), at(-5.0)];
    let mut spare = Vec::new();
    apply_draw_order(&mut instances, &[1, 2, 0], &mut spare);
    let z: Vec<f32> = instances.iter().map(|i| i.position[2]).collect();
    assert_eq!(z, vec![-10.0, -5.0, -1.0]);
}
