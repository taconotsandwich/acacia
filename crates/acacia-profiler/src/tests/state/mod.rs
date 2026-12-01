use super::*;
use crate::data::PhaseTimings;

fn make_frame(n: u64, total_us: f64) -> ProfilerFrame {
    ProfilerFrame {
        frame_number: n,
        total_us,
        dropped_spans: 0,
        phases: PhaseTimings::default(),
        systems: Vec::new(),
        spans: Vec::new(),
        counters: Vec::new(),
        gauges: Vec::new(),
        gpu_passes: Vec::new(),
    }
}

#[test]
fn capacity_invariant() {
    let mut state = ProfilerState::new(3);
    for i in 0..5 {
        state.push(make_frame(i, 100.0));
    }
    assert_eq!(state.len(), 3);
    assert_eq!(state.capacity(), 3);
}

#[test]
fn eviction_order() {
    let mut state = ProfilerState::new(3);
    for i in 0..5 {
        state.push(make_frame(i, 100.0));
    }
    assert!(state.get(0).is_none());
    assert!(state.get(1).is_none());
    assert!(state.get(2).is_some());
    assert!(state.get(3).is_some());
    assert!(state.get(4).is_some());
}

#[test]
fn delayed_gpu_timings_attach_to_original_frame_and_accumulate_views() {
    let mut state = ProfilerState::new(4);
    state.push(make_frame(10, 100.0));
    state.push(make_frame(11, 100.0));

    assert!(state.append_gpu_passes(
        10,
        vec![GpuPassTiming {
            name: "viewport".into(),
            duration_us: 250.0,
        }],
    ));
    assert!(state.append_gpu_passes(
        10,
        vec![GpuPassTiming {
            name: "shadow".into(),
            duration_us: 120.0,
        }],
    ));
    assert!(!state.append_gpu_passes(
        9,
        vec![GpuPassTiming {
            name: "evicted".into(),
            duration_us: 50.0,
        }],
    ));

    let frame = state.get(10).unwrap();
    assert_eq!(frame.gpu_passes.len(), 2);
    assert_eq!(frame.gpu_passes[0].name, "viewport");
    assert_eq!(frame.gpu_passes[1].name, "shadow");
}

#[test]
fn range_returns_subset() {
    let mut state = ProfilerState::new(10);
    for i in 0..6 {
        state.push(make_frame(i, 100.0));
    }
    let range = state.range(2, 5);
    assert_eq!(range.len(), 3);
    assert_eq!(range[0].frame_number, 2);
    assert_eq!(range[2].frame_number, 4);

    let by_number = state.frames_in_range(ProfilerFrameRange {
        start_frame: 1,
        end_frame: 3,
    });
    assert_eq!(by_number.len(), 3);
    assert_eq!(by_number[0].frame_number, 1);
    assert_eq!(by_number[2].frame_number, 3);
}

#[test]
fn latest_returns_most_recent() {
    let mut state = ProfilerState::new(5);
    assert!(state.latest().is_none());
    state.push(make_frame(10, 100.0));
    state.push(make_frame(11, 200.0));
    assert_eq!(state.latest().unwrap().frame_number, 11);
}

#[test]
fn clear_empties() {
    let mut state = ProfilerState::new(5);
    state.push(make_frame(1, 100.0));
    state.clear();
    assert!(state.is_empty());
    assert_eq!(state.len(), 0);
}

#[test]
fn frame_collector_finish_preserves_buffer_capacity() {
    let mut collector = FrameCollector::default();
    collector.begin(1);
    collector.systems.reserve(8);
    collector.spans.reserve(16);
    collector.counters.reserve(4);
    collector.gauges.reserve(4);
    collector.gpu_passes.reserve(4);
    let sys_cap = collector.systems.capacity();
    let span_cap = collector.spans.capacity();
    let counter_cap = collector.counters.capacity();
    let gauge_cap = collector.gauges.capacity();
    let gpu_cap = collector.gpu_passes.capacity();

    collector.record_system("render", "update", 10.0, 12.0, 1, false);
    collector.spans.push(SpanRecord {
        name: "pass".into(),
        start_us: 0.0,
        duration_us: 5.0,
        depth: 0,
        thread_id: 1,
    });
    collector.counters.push(CounterRecord {
        name: "draws".into(),
        value: 3,
    });
    collector.gauges.push(GaugeRecord {
        name: "gpu.pso_hits".into(),
        value: 9.0,
    });
    collector.gpu_passes.push(GpuPassTiming {
        name: "main".into(),
        duration_us: 7.0,
    });

    let frame = collector.finish();
    assert_eq!(frame.systems.len(), 1);
    assert_eq!(frame.systems[0].start_us, 10.0);
    assert_eq!(frame.systems[0].thread_index, 1);
    assert_eq!(frame.counters.len(), 1);
    assert_eq!(frame.gauges.len(), 1);
    assert!(collector.systems.is_empty());
    assert!(collector.spans.is_empty());
    assert!(collector.counters.is_empty());
    assert!(collector.gauges.is_empty());
    assert!(collector.gpu_passes.is_empty());
    assert!(collector.systems.capacity() >= sys_cap);
    assert!(collector.spans.capacity() >= span_cap);
    assert!(collector.counters.capacity() >= counter_cap);
    assert!(collector.gauges.capacity() >= gauge_cap);
    assert!(collector.gpu_passes.capacity() >= gpu_cap);
}

#[test]
fn snapshot_caps_summaries_and_keeps_most_recent() {
    let mut state = ProfilerState::with_target(10, ProfilerTarget::PlayMode);
    for i in 1..=5 {
        state.push(make_frame(i, i as f64 * 100.0));
    }

    let snap = state.snapshot(None, 3);
    assert_eq!(snap.target, ProfilerTarget::PlayMode);
    let numbers: Vec<u64> = snap.summaries.iter().map(|s| s.frame_number).collect();
    assert_eq!(numbers, vec![3, 4, 5]);
}

#[test]
fn snapshot_pins_selected_then_falls_back_to_latest() {
    let mut state = ProfilerState::new(3);
    state.push(make_frame(1, 100.0));
    state.push(make_frame(2, 200.0));
    state.push(make_frame(3, 300.0));
    state.push(make_frame(4, 400.0)); // evicts 1

    let pinned = state.snapshot(Some(2), 100);
    assert_eq!(pinned.selected_frame.unwrap().frame_number, 2);

    let fallback = state.snapshot(Some(1), 100);
    assert_eq!(fallback.selected_frame.unwrap().frame_number, 4);

    let latest = state.snapshot(None, 100);
    assert_eq!(latest.selected_frame.unwrap().frame_number, 4);
}

#[test]
fn snapshot_empty_state_has_no_detail() {
    let state = ProfilerState::new(10);
    let snap = state.snapshot(Some(1), 100);
    assert_eq!(snap.target, ProfilerTarget::EditorViewport);
    assert!(snap.summaries.is_empty());
    assert!(snap.selected_frame.is_none());
}

#[test]
fn snapshot_carries_spans_counters_gauges_and_dropped_spans() {
    let mut state = ProfilerState::new(10);
    let mut frame = make_frame(7, 500.0);
    frame.dropped_spans = 4;
    frame.spans.push(SpanRecord {
        name: "work".to_string(),
        start_us: 10.0,
        duration_us: 25.0,
        depth: 0,
        thread_id: 1,
    });
    frame.counters.push(CounterRecord {
        name: "events".to_string(),
        value: -2,
    });
    frame.gauges.push(GaugeRecord {
        name: "fps".to_string(),
        value: 120.0,
    });
    state.push(frame);

    let selected = state.snapshot(Some(7), 100).selected_frame.unwrap();
    assert_eq!(selected.dropped_spans, 4);
    assert_eq!(selected.spans.len(), 1);
    assert_eq!(selected.spans[0].name, "work");
    assert_eq!(selected.counters.len(), 1);
    assert_eq!(selected.counters[0].value, -2);
    assert_eq!(selected.gauges.len(), 1);
    assert_eq!(selected.gauges[0].value, 120.0);
}
