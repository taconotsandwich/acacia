// Import `Rng` explicitly (not via glob) so it is not shadowed by the
// `proptest::prelude::Rng` trait re-export below.
use super::Rng;
use proptest::prelude::*;

#[test]
fn same_seed_same_sequence() {
    let mut a = Rng::new(42);
    let mut b = Rng::new(42);
    for _ in 0..1000 {
        assert_eq!(a.next_u32(), b.next_u32());
    }
}

#[test]
fn different_seeds_diverge() {
    let mut a = Rng::new(1);
    let mut b = Rng::new(2);
    // Extremely unlikely to match across 64 draws if streams differ.
    let mut differed = false;
    for _ in 0..64 {
        if a.next_u32() != b.next_u32() {
            differed = true;
            break;
        }
    }
    assert!(differed, "distinct seeds produced identical sequences");
}

#[test]
fn next_f32_in_unit_range() {
    let mut rng = Rng::new(7);
    for _ in 0..100_000 {
        let v = rng.next_f32();
        assert!((0.0..1.0).contains(&v), "value {v} out of [0,1)");
    }
}

#[test]
fn range_respects_bounds() {
    let mut rng = Rng::new(99);
    for _ in 0..100_000 {
        let v = rng.range(-3.0, 5.0);
        assert!((-3.0..5.0).contains(&v), "value {v} out of [-3,5)");
    }
}

#[test]
fn unit_disk_is_unit_length() {
    let mut rng = Rng::new(123);
    for _ in 0..10_000 {
        let p = rng.unit_disk();
        assert!((p.length() - 1.0).abs() < 1e-5);
    }
}

#[test]
fn unit_sphere_is_unit_length() {
    let mut rng = Rng::new(456);
    for _ in 0..10_000 {
        let p = rng.unit_sphere();
        assert!((p.length() - 1.0).abs() < 1e-5);
        assert!(p.is_finite());
    }
}

proptest! {
    /// Reproducibility across an arbitrary seed and call count.
    #[test]
    fn reproducible_for_any_seed(seed: u64, n in 0usize..256) {
        let mut a = Rng::new(seed);
        let mut b = Rng::new(seed);
        for _ in 0..n {
            prop_assert_eq!(a.next_u32(), b.next_u32());
        }
    }

    /// `next_f32` never escapes `[0, 1)` regardless of seed.
    #[test]
    fn f32_bounded_for_any_seed(seed: u64) {
        let mut rng = Rng::new(seed);
        for _ in 0..256 {
            let v = rng.next_f32();
            prop_assert!((0.0..1.0).contains(&v));
        }
    }
}
