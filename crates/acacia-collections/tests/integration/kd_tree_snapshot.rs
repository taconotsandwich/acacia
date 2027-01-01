use acacia_collections::KdTree3D;
use acacia_core::Vector3;
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

fn random_points(rng: &mut StdRng, n: usize, range: f32) -> Vec<Vector3> {
    (0..n)
        .map(|_| {
            Vector3::new(
                rng.random_range(-range..range),
                rng.random_range(-range..range),
                rng.random_range(-range..range),
            )
        })
        .collect()
}

#[test]
fn nearest_neighbor_snapshot_for_seeded_1000_points() {
    let mut rng = StdRng::seed_from_u64(0xACAC1A_u64);
    let points = random_points(&mut rng, 1_000, 100.0);
    let queries = random_points(&mut rng, 50, 120.0);

    let tree = KdTree3D::build(points.iter().copied().enumerate().map(|(i, p)| (p, i)));

    let indices: Vec<usize> = queries
        .iter()
        .map(|q| *tree.nearest(*q).expect("non-empty").value)
        .collect();

    insta::assert_json_snapshot!(indices);
}
