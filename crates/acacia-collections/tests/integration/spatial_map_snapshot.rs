use acacia_collections::{SpatialMap3D, SpatialMapConfig3D};
use acacia_core::Aabb3D;
use acacia_core::engine::ToScript;
use glam::Vec3;
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

fn random_aabbs(rng: &mut StdRng, n: usize, world_range: f32, max_size: f32) -> Vec<Aabb3D> {
    (0..n)
        .map(|_| {
            let center = Vec3::new(
                rng.random_range(-world_range..world_range),
                rng.random_range(-world_range..world_range),
                rng.random_range(-world_range..world_range),
            );
            let half = Vec3::new(
                rng.random_range(0.1..max_size),
                rng.random_range(0.1..max_size),
                rng.random_range(0.1..max_size),
            );
            Aabb3D::from_center_half_extents(center.to_script(), half.to_script())
        })
        .collect()
}

#[test]
fn aabb_query_snapshot_for_seeded_200_elements_20_queries() {
    let mut rng = StdRng::seed_from_u64(0xACAC1A_u64);
    let entities = random_aabbs(&mut rng, 200, 100.0, 6.0);
    let queries = random_aabbs(&mut rng, 20, 100.0, 30.0);

    let map: SpatialMap3D<usize> =
        SpatialMap3D::build(SpatialMapConfig3D::default(), entities.iter().copied().zip(0..));

    let results: Vec<Vec<usize>> = queries
        .iter()
        .map(|q| {
            let mut hits: Vec<usize> = map.query_aabb(*q).copied().collect();
            hits.sort();
            hits
        })
        .collect();

    insta::assert_json_snapshot!(results);
}
