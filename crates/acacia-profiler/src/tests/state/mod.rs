use super::*;
use crate::data::{FrameRecord, PhaseTimings};

fn make_frame(n: u64, total_us: f64) -> FrameRecord {
    FrameRecord {
        frame_number: n,
        total_us,
        phases: PhaseTimings::default(),
        systems: vec![],
        spans: vec![],
        gpu_passes: vec![],
    }
}

#[test]
fn capacity_invariant() {
    let mut state = ProfilerState::new(5);
    for i in 0..10 {
        state.push(make_frame(i, 16000.0));
    }
    assert_eq!(state.len(), 5);
    assert!(state.len() <= state.capacity());
}

#[test]
fn eviction_order() {
    let mut state = ProfilerState::new(3);
    state.push(make_frame(0, 100.0));
    state.push(make_frame(1, 200.0));
    state.push(make_frame(2, 300.0));
    state.push(make_frame(3, 400.0));

    assert!(state.get(0).is_none());
    assert_eq!(state.get(1).unwrap().total_us, 200.0);
    assert_eq!(state.get(3).unwrap().total_us, 400.0);
}

#[test]
fn latest_returns_most_recent() {
    let mut state = ProfilerState::new(100);
    state.push(make_frame(0, 100.0));
    state.push(make_frame(1, 200.0));
    assert_eq!(state.latest().unwrap().frame_number, 1);
}

#[test]
fn delayed_gpu_timings_attach_to_original_frame_and_accumulate_views() {
    let mut state = ProfilerState::new(2);
    state.push(make_frame(41, 100.0));
    state.push(make_frame(42, 200.0));
    for name in ["main camera", "reflection"] {
        assert!(state.append_gpu_passes(
            41,
            vec![GpuPassTiming {
                name: name.into(),
                duration_us: 3.0
            }]
        ));
    }
    assert_eq!(state.get(41).unwrap().gpu_passes.len(), 2);
    assert!(state.get(42).unwrap().gpu_passes.is_empty());
    state.push(make_frame(43, 300.0));
    assert!(!state.append_gpu_passes(
        41,
        vec![GpuPassTiming {
            name: "late".into(),
            duration_us: 1.0
        }]
    ));
    assert!(state.get(43).unwrap().gpu_passes.is_empty());
}

#[test]
fn range_returns_subset() {
    let mut state = ProfilerState::new(100);
    for i in 0..10 {
        state.push(make_frame(i, i as f64 * 100.0));
    }

    let range = state.range(2, 5);
    assert_eq!(range.len(), 3);
    assert_eq!(range[0].frame_number, 2);
    assert_eq!(range[2].frame_number, 4);
}

#[test]
fn clear_empties() {
    let mut state = ProfilerState::new(100);
    state.push(make_frame(0, 100.0));
    state.push(make_frame(1, 200.0));
    state.clear();
    assert!(state.is_empty());
}

#[test]
fn frame_collector_finish_preserves_buffer_capacity() {
    let mut collector = FrameCollector::default();
    collector.systems.reserve(4);
    collector.spans.reserve(4);
    collector.gpu_passes.reserve(4);
    let capacities = (
        collector.systems.capacity(),
        collector.spans.capacity(),
        collector.gpu_passes.capacity(),
    );

    collector.record_system("render", "update", 12.0);
    collector.spans.push(SpanRecord {
        name: "draw".to_string(),
        start_us: 0.0,
        duration_us: 1.0,
        depth: 0,
        thread_id: 0,
    });
    collector.gpu_passes.push(GpuPassTiming {
        name: "main".to_string(),
        duration_us: 2.0,
    });

    let frame = collector.finish();
    assert_eq!(frame.systems.len(), 1);
    assert_eq!(frame.spans.len(), 1);
    assert_eq!(frame.gpu_passes.len(), 1);
    assert_eq!(collector.systems.capacity(), capacities.0);
    assert_eq!(collector.spans.capacity(), capacities.1);
    assert_eq!(collector.gpu_passes.capacity(), capacities.2);
}

#[test]
fn snapshot_caps_summaries_and_keeps_most_recent() {
    let mut state = ProfilerState::new(100);
    for i in 0..10 {
        state.push(make_frame(i, i as f64 * 100.0));
    }
    let snap = state.snapshot(None, 4);
    assert_eq!(snap.summaries.len(), 4);
    // Oldest-first window of the last 4 frames: 6, 7, 8, 9.
    assert_eq!(snap.summaries.first().unwrap().frame_number, 6);
    assert_eq!(snap.summaries.last().unwrap().frame_number, 9);
}

#[test]
fn snapshot_pins_selected_then_falls_back_to_latest() {
    let mut state = ProfilerState::new(100);
    for i in 0..5 {
        state.push(make_frame(i, i as f64 * 100.0));
    }
    // Pinned to an existing frame.
    let pinned = state.snapshot(Some(2), 100);
    assert_eq!(pinned.selected_detail.unwrap().frame_number, 2);
    // Evicted / unknown frame number falls back to the latest.
    let fallback = state.snapshot(Some(999), 100);
    assert_eq!(fallback.selected_detail.unwrap().frame_number, 4);
    // None also follows the latest frame.
    let latest = state.snapshot(None, 100);
    assert_eq!(latest.selected_detail.unwrap().frame_number, 4);
}

#[test]
fn snapshot_empty_state_has_no_detail() {
    let state = ProfilerState::new(100);
    let snap = state.snapshot(None, 100);
    assert!(snap.summaries.is_empty());
    assert!(snap.selected_detail.is_none());
}

#[test]
fn snapshot_carries_spans_into_detail() {
    let mut state = ProfilerState::new(100);
    let mut frame = make_frame(7, 5000.0);
    frame.spans = vec![
        SpanRecord {
            name: "ai_tick".to_string(),
            start_us: 0.0,
            duration_us: 900.0,
            depth: 0,
            thread_id: 0,
        },
        SpanRecord {
            name: "pathfind".to_string(),
            start_us: 50.0,
            duration_us: 400.0,
            depth: 1,
            thread_id: 0,
        },
    ];
    state.push(frame);
    let detail = state.snapshot(Some(7), 100).selected_detail.unwrap();
    assert_eq!(detail.spans.len(), 2);
    assert_eq!(detail.spans[1].name, "pathfind");
    assert_eq!(detail.spans[1].depth, 1);
}
