use std::collections::HashSet;

use super::*;

#[test]
fn distinct_modes_for_a_seed_draw_distinct_pairs() {
    for seed in [1_u64, 7, 42] {
        let mut seen = HashSet::new();
        for cascade in 0..2_u32 {
            for v in -2..=2_i32 {
                for u in -2..=2_i32 {
                    let (a, b) = normal_pair(seed, cascade, u, v);
                    assert!(a.is_finite() && b.is_finite());
                    assert!(
                        seen.insert((a.to_bits(), b.to_bits())),
                        "duplicate normal pair for seed {seed} at ({cascade}, {u}, {v})"
                    );
                }
            }
        }
    }
}
