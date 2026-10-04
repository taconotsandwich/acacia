//! Verifies the multi-draw-indirect -> batched-direct-draws fallback path.
//!
//! `multi_draw_indirect` is not universally supported across
//! wgpu backends, so the renderer must fall back to issuing N individual
//! `draw_indexed_indirect` calls on backends that lack the feature.
//!
//! These integration tests drive [`dispatch_indirect_draws`] against an
//! in-process recording dispatcher, with a boolean capability toggled to
//! simulate backends with and without multi-draw indirect. Asserting
//! call equivalence at the trait level lets the fallback path be verified on
//! every CI host -- including those without a usable GPU adapter.

use acacia_render3d::{
    dispatch_indirect_draws, should_use_multi_draw, IndirectDispatcher, INDIRECT_ARGS_STRIDE,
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

#[test]
fn fallback_emits_one_direct_draw_per_entry() {
    let base = 0u64;
    let count = 8u32;
    let mut rec = RecordingDispatcher::default();
    dispatch_indirect_draws(&mut rec, false, base, count);

    assert_eq!(rec.calls.len(), count as usize);
    for (i, call) in rec.calls.iter().enumerate() {
        match call {
            Call::Direct { offset } => {
                assert_eq!(*offset, base + i as u64 * INDIRECT_ARGS_STRIDE);
            }
            Call::Multi { .. } => panic!("fallback path must not emit multi-draw"),
        }
    }
}

#[test]
fn optimal_path_collapses_to_single_multi_draw_call() {
    let base = 80u64;
    let count = 16u32;
    let mut rec = RecordingDispatcher::default();
    dispatch_indirect_draws(&mut rec, true, base, count);

    assert_eq!(rec.calls.len(), 1);
    assert_eq!(
        rec.calls[0],
        Call::Multi {
            base_offset: base,
            count,
        }
    );
}

#[test]
fn fallback_and_optimal_paths_cover_identical_byte_ranges() {
    // For any non-trivial batch, both paths must read exactly the same range
    // of the indirect args buffer. Otherwise the rendered output cannot match.
    let bases: &[u64] = &[0, 20, 100, 5_000];
    let counts: &[u32] = &[2, 3, 7, 64];

    for &base in bases {
        for &count in counts {
            let mut fallback = RecordingDispatcher::default();
            dispatch_indirect_draws(&mut fallback, false, base, count);

            let mut optimal = RecordingDispatcher::default();
            dispatch_indirect_draws(&mut optimal, true, base, count);

            let fallback_byte_set: std::collections::BTreeSet<u64> = fallback
                .calls
                .iter()
                .flat_map(|c| match c {
                    Call::Direct { offset } => Some(*offset..*offset + INDIRECT_ARGS_STRIDE),
                    Call::Multi { .. } => None,
                })
                .flat_map(|r| r.collect::<Vec<_>>())
                .collect();

            let optimal_byte_set: std::collections::BTreeSet<u64> = optimal
                .calls
                .iter()
                .flat_map(|c| match c {
                    Call::Multi { base_offset, count } => {
                        Some(*base_offset..*base_offset + u64::from(*count) * INDIRECT_ARGS_STRIDE)
                    }
                    Call::Direct { offset } => Some(*offset..*offset + INDIRECT_ARGS_STRIDE),
                })
                .flat_map(|r| r.collect::<Vec<_>>())
                .collect();

            assert_eq!(
                fallback_byte_set, optimal_byte_set,
                "fallback and optimal paths must read the same args bytes (base={base}, count={count})"
            );
        }
    }
}

#[test]
fn count_zero_emits_no_calls_either_path() {
    for supports_multi_draw in [true, false] {
        let mut rec = RecordingDispatcher::default();
        dispatch_indirect_draws(&mut rec, supports_multi_draw, 0, 0);
        assert!(rec.calls.is_empty(), "zero-count dispatch must be a no-op");
    }
}

#[test]
fn count_one_uses_direct_draw_even_when_feature_present() {
    // A single-entry batch saves nothing by going through multi-draw; the
    // helper should pick the direct path so the wgpu validation layer does
    // not see an unnecessary `multi_draw_indexed_indirect(_, _, 1)` call.
    let mut rec = RecordingDispatcher::default();
    dispatch_indirect_draws(&mut rec, true, 40, 1);
    assert_eq!(rec.calls, vec![Call::Direct { offset: 40 }]);
}

#[test]
fn feature_detection_decision_matches_helper_branch() {
    // The pure decision helper and the dispatch helper must agree on which
    // path will be taken. Drives the matrix [capability x count] so we catch
    // regressions where one is updated without the other.
    let cases = [
        (true, 0u32, false),
        (true, 1, false),
        (true, 2, true),
        (true, 1024, true),
        (false, 0, false),
        (false, 1, false),
        (false, 2, false),
        (false, 1024, false),
    ];
    for (supports_multi_draw, count, expect_multi) in cases {
        assert_eq!(
            should_use_multi_draw(supports_multi_draw, count),
            expect_multi,
            "decision helper for supports_multi_draw={supports_multi_draw} count={count}"
        );

        if count == 0 {
            continue;
        }
        let mut rec = RecordingDispatcher::default();
        dispatch_indirect_draws(&mut rec, supports_multi_draw, 0, count);
        let actually_used_multi = rec.calls.iter().any(|c| matches!(c, Call::Multi { .. }));
        assert_eq!(
            actually_used_multi, expect_multi,
            "dispatch path for supports_multi_draw={supports_multi_draw} count={count}"
        );
    }
}
