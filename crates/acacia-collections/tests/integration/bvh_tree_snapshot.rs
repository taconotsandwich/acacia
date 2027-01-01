use acacia_collections::BvhTree3D;
use acacia_core::{Aabb3D, Vector3};
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

fn random_aabbs(rng: &mut StdRng, n: usize, world_range: f32, max_size: f32) -> Vec<Aabb3D> {
    (0..n)
        .map(|_| {
            let center = Vector3::new(
                rng.random_range(-world_range..world_range),
                rng.random_range(-world_range..world_range),
                rng.random_range(-world_range..world_range),
            );
            let half = Vector3::new(
                rng.random_range(0.1..max_size),
                rng.random_range(0.1..max_size),
                rng.random_range(0.1..max_size),
            );
            Aabb3D::from_center_half_extents(center, half)
        })
        .collect()
}

/// Round to 4 decimals so the snapshot is stable across architectures with
/// slightly different float ordering.
fn round4(x: f32) -> f32 {
    (x * 10_000.0).round() / 10_000.0
}

#[test]
fn raycast_snapshot_for_seeded_100_aabbs_10_rays() {
    let mut rng = StdRng::seed_from_u64(0xACAC1A_u64);
    // Use a smaller world with larger boxes so axis-aligned rays through the
    // origin pass through many of them.
    let entities = random_aabbs(&mut rng, 100, 10.0, 3.0);

    let tree: BvhTree3D<usize> = BvhTree3D::build(entities.iter().copied().zip(0..));

    // 10 fixed rays — distinct origins and directions so we exercise every axis.
    let rays: Vec<(Vector3, Vector3, f32)> = vec![
        (Vector3::new(-30.0, 0.0, 0.0), Vector3::UNIT_X, 100.0),
        (Vector3::new(0.0, -30.0, 0.0), Vector3::UNIT_Y, 100.0),
        (Vector3::new(0.0, 0.0, -30.0), Vector3::UNIT_Z, 100.0),
        (Vector3::new(30.0, 0.0, 0.0), -Vector3::UNIT_X, 100.0),
        (Vector3::new(0.0, 30.0, 0.0), -Vector3::UNIT_Y, 100.0),
        (Vector3::new(0.0, 0.0, 30.0), -Vector3::UNIT_Z, 100.0),
        (
            Vector3::new(-20.0, -20.0, -20.0),
            Vector3::new(1.0, 1.0, 1.0).normalize(),
            100.0,
        ),
        (
            Vector3::new(20.0, 20.0, 20.0),
            Vector3::new(-1.0, -1.0, -1.0).normalize(),
            100.0,
        ),
        (Vector3::new(-30.0, 2.0, 1.0), Vector3::UNIT_X, 60.0),
        (Vector3::new(1.0, -30.0, 2.0), Vector3::UNIT_Y, 60.0),
    ];

    let results: Vec<Vec<(usize, f32)>> = rays
        .iter()
        .map(|(o, d, max)| {
            tree.raycast_all(*o, *d, *max)
                .map(|h| (*h.value, round4(h.distance)))
                .collect()
        })
        .collect();

    insta::assert_json_snapshot!(results);
}
