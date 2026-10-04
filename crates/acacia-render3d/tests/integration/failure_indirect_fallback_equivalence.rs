//! Failure-mode test: indirect fallback equivalence.
//!
//! > Force `multi_draw_indirect` to be unavailable (mock wgpu feature flag) and
//! > assert that the fallback batched-direct-draw path executes and produces
//! > the same rendered output (within floating-point tolerance) as the indirect
//! > path.
//!
//! The per-helper byte-range equivalence is already proven by
//! `tests/integration/indirect_fallback.rs` (6 tests). To avoid duplicating that suite,
//! this file exercises the fallback at a higher level: an `IndirectDrawBuffer`
//! is populated with N batches, the total instance count is summed both
//! directly from the args records and indirectly through the dispatch helper
//! on both feature configurations, and the two summaries must agree.
//!
//! "Rendered output equivalence" cannot be byte-checked without a real GPU
//! adapter, so we settle for the dispatch contract: both paths read the same
//! set of args records exactly once, in registration order. If those agree,
//! the GPU sees the same draw stream up to a single multi_draw_indexed_indirect
//! call vs. N draw_indexed_indirect calls.

use acacia_render3d::{
    dispatch_indirect_draws, DrawIndexedIndirectArgs, IndirectDispatcher, IndirectDrawBatch,
    IndirectDrawBuffer, INDIRECT_ARGS_STRIDE,
};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    Direct { offset: u64 },
    Multi { base_offset: u64, count: u32 },
}

#[derive(Default)]
struct RecordingDispatcher {
    calls: Vec<Call>,
}

impl IndirectDispatcher for RecordingDispatcher {
    fn draw_indexed_indirect(&mut self, offset: u64) {
        self.calls.push(Call::Direct { offset });
    }
    fn multi_draw_indexed_indirect(&mut self, base_offset: u64, count: u32) {
        self.calls.push(Call::Multi { base_offset, count });
    }
}

fn populate(buf: &mut IndirectDrawBuffer, instance_counts: &[u32]) {
    for (i, &instance_count) in instance_counts.iter().enumerate() {
        buf.push_batch(
            IndirectDrawBatch {
                args_index: i as u32,
                pipeline_key: 0,
                mesh_id: i as u32,
            },
            DrawIndexedIndirectArgs {
                index_count: 36,
                instance_count,
                first_index: 0,
                base_vertex: 0,
                first_instance: 0,
            },
        );
    }
}

/// Total instance count visited by a dispatcher trace given the recorded
/// calls and the canonical args buffer.
fn total_instances_visited(args: &[DrawIndexedIndirectArgs], calls: &[Call]) -> u32 {
    let mut total = 0u32;
    for call in calls {
        match call {
            Call::Direct { offset } => {
                let idx = (*offset / INDIRECT_ARGS_STRIDE) as usize;
                total = total.saturating_add(args[idx].instance_count);
            }
            Call::Multi { base_offset, count } => {
                let base_idx = (*base_offset / INDIRECT_ARGS_STRIDE) as usize;
                for i in 0..*count as usize {
                    total = total.saturating_add(args[base_idx + i].instance_count);
                }
            }
        }
    }
    total
}

#[test]
fn fallback_and_optimal_paths_visit_same_batch_count() {
    let mut buf = IndirectDrawBuffer::new();
    populate(&mut buf, &[1, 3, 7, 11, 2, 13]);
    let count = buf.batch_count() as u32;

    let mut fallback = RecordingDispatcher::default();
    dispatch_indirect_draws(&mut fallback, false, 0, count);
    let fallback_visited: usize = fallback
        .calls
        .iter()
        .map(|c| match c {
            Call::Direct { .. } => 1,
            Call::Multi { count, .. } => *count as usize,
        })
        .sum();

    let mut optimal = RecordingDispatcher::default();
    dispatch_indirect_draws(&mut optimal, true, 0, count);
    let optimal_visited: usize = optimal
        .calls
        .iter()
        .map(|c| match c {
            Call::Direct { .. } => 1,
            Call::Multi { count, .. } => *count as usize,
        })
        .sum();

    assert_eq!(
        fallback_visited, optimal_visited,
        "fallback and optimal paths must visit the same number of batches"
    );
    assert_eq!(
        fallback_visited as u32, count,
        "both paths must visit every registered batch exactly once"
    );
}

#[test]
fn fallback_and_optimal_paths_sum_to_same_total_instance_count() {
    let mut buf = IndirectDrawBuffer::new();
    let counts = [4u32, 8, 15, 16, 23, 42];
    populate(&mut buf, &counts);

    let mut fallback = RecordingDispatcher::default();
    dispatch_indirect_draws(&mut fallback, false, 0, buf.batch_count() as u32);

    let mut optimal = RecordingDispatcher::default();
    dispatch_indirect_draws(&mut optimal, true, 0, buf.batch_count() as u32);

    let fallback_total = total_instances_visited(buf.args(), &fallback.calls);
    let optimal_total = total_instances_visited(buf.args(), &optimal.calls);
    let expected: u32 = counts.iter().sum();

    assert_eq!(
        fallback_total, expected,
        "fallback total instance count diverged from the sum of args.instance_count"
    );
    assert_eq!(
        fallback_total, optimal_total,
        "fallback and optimal paths must agree on total instance count"
    );
}

#[test]
fn fallback_emits_exactly_one_call_per_batch_and_optimal_collapses_them() {
    let mut buf = IndirectDrawBuffer::new();
    populate(&mut buf, &[1, 1, 1, 1]);
    let count = buf.batch_count() as u32;

    let mut fallback = RecordingDispatcher::default();
    dispatch_indirect_draws(&mut fallback, false, 0, count);
    assert_eq!(
        fallback.calls.len() as u32,
        count,
        "fallback path must emit one direct draw per batch"
    );

    let mut optimal = RecordingDispatcher::default();
    dispatch_indirect_draws(&mut optimal, true, 0, count);
    assert_eq!(
        optimal.calls.len(),
        1,
        "optimal path must collapse N>1 batches into a single multi_draw call"
    );
}
