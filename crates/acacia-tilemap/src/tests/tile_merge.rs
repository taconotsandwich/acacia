use super::greedy_merge_solids;
use glam::UVec2;
use proptest::prelude::*;

proptest! {
    #[test]
    fn pairwise_non_overlapping_proptest(mask in proptest::collection::vec(any::<bool>(), 64..=64)) {
        let size = UVec2::new(8, 8);
        let rects = greedy_merge_solids(&mask, size);
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                let a = rects[i];
                let b = rects[j];
                let no_overlap = a.x + a.w <= b.x
                    || b.x + b.w <= a.x
                    || a.y + a.h <= b.y
                    || b.y + b.h <= a.y;
                prop_assert!(no_overlap, "rects {:?} and {:?} overlap", a, b);
            }
        }
        // Coverage: every solid cell must be inside at least one rect.
        for y in 0..size.y {
            for x in 0..size.x {
                let idx = (y * size.x + x) as usize;
                if !mask[idx] { continue; }
                let covered = rects.iter().any(|r| {
                    x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
                });
                prop_assert!(covered, "solid cell ({},{}) not covered", x, y);
            }
        }
    }
}
