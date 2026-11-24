
use crate::TweenClip;
use std::sync::Arc;

#[test]
fn dropped_materialized_prefixes_release_their_placement_entries() {
    for prepare in [false, true] {
        let child = TweenClip::delay(1.).unwrap();
        let mut clip = TweenClip::sequence();
        for count in 1..=4096 {
            clip = clip.append(child.clone()).unwrap();
            if count % 32 == 0 {
                if prepare {
                    clip.prepared().unwrap();
                } else {
                    clip.serialize().unwrap();
                }
            }
        }
        // One structural placement and at most one flat placement per child.
        assert!(
            Arc::strong_count(&child.node) <= 2 * 4096 + 1,
            "retained {} child references after dropping intermediate clips (prepare={prepare})",
            Arc::strong_count(&child.node)
        );
        drop(clip);
        assert_eq!(Arc::strong_count(&child.node), 1);
    }
}
