use crate::systems::benchmarks::lod::LodCrowdWorkload;
pub(super) use crate::systems::benchmarks::lod::workload;

#[test]
#[ignore = "long cached skeleton crowd and LOD correctness workload"]
fn static_skeleton_crowds_keep_compact_evaluation_and_full_outputs_by_lod() {
    for (count, shared) in [(1, false), (1, true), (64, false), (64, true)] {
        for lod in 0..=2 {
            for _ in 0..7 {
                let mut workload = LodCrowdWorkload::new(count, shared, lod);
                workload.frame();
                workload.steady();
                workload.assert_layout();
            }
        }
    }
}
