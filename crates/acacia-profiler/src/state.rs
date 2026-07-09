use std::collections::VecDeque;

use crate::data::{FrameRecord, GpuPassTiming, PhaseTimings, SpanRecord, SystemTiming};
use crate::snapshot::{FrameDetail, FrameSummary, ProfilerSnapshot};

fn drain_vec_preserving_capacity<T>(source: &mut Vec<T>) -> Vec<T> {
    let mut drained = Vec::with_capacity(source.len());
    drained.extend(source.drain(..));
    drained
}

/// Collects timing data for the current frame being built.
#[derive(Debug, Default)]
pub struct FrameCollector {
    pub frame_number: u64,
    pub phases: PhaseTimings,
    pub systems: Vec<SystemTiming>,
    pub spans: Vec<SpanRecord>,
    pub gpu_passes: Vec<GpuPassTiming>,
}

impl FrameCollector {
    /// Start collecting a new frame.
    pub fn begin(&mut self, frame_number: u64) {
        self.frame_number = frame_number;
        self.phases = PhaseTimings::default();
        self.systems.clear();
        self.spans.clear();
        self.gpu_passes.clear();
    }

    /// Record a system's execution time.
    pub fn record_system(&mut self, name: &str, phase: &str, duration_us: f64) {
        self.systems.push(SystemTiming {
            name: name.to_string(),
            phase: phase.to_string(),
            duration_us,
            thread_index: 0,
        });
    }

    /// Finish the frame and produce a `FrameRecord`.
    pub fn finish(&mut self) -> FrameRecord {
        FrameRecord {
            frame_number: self.frame_number,
            total_us: self.phases.total_us(),
            phases: self.phases.clone(),
            systems: drain_vec_preserving_capacity(&mut self.systems),
            spans: drain_vec_preserving_capacity(&mut self.spans),
            gpu_passes: drain_vec_preserving_capacity(&mut self.gpu_passes),
        }
    }
}

/// Ring buffer of frame records. Stores the last N frames of profiling data.
pub struct ProfilerState {
    frames: VecDeque<FrameRecord>,
    capacity: usize,
    pub collector: FrameCollector,
}

impl ProfilerState {
    pub fn new(capacity: usize) -> Self {
        Self {
            frames: VecDeque::with_capacity(capacity.min(1024)),
            capacity,
            collector: FrameCollector::default(),
        }
    }

    /// Push a new frame record, evicting the oldest if at capacity.
    pub fn push(&mut self, record: FrameRecord) {
        if self.frames.len() >= self.capacity {
            self.frames.pop_front();
        }
        self.frames.push_back(record);
    }

    /// Get a frame by frame number.
    pub fn get(&self, frame_number: u64) -> Option<&FrameRecord> {
        self.frames.iter().find(|f| f.frame_number == frame_number)
    }

    /// Get the most recent frame.
    pub fn latest(&self) -> Option<&FrameRecord> {
        self.frames.back()
    }

    /// Get all frames in the buffer.
    pub fn frames(&self) -> &VecDeque<FrameRecord> {
        &self.frames
    }

    /// Get a range of frames by index (0 = oldest).
    pub fn range(&self, start: usize, end: usize) -> Vec<&FrameRecord> {
        self.frames
            .iter()
            .skip(start)
            .take(end.saturating_sub(start))
            .collect()
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn clear(&mut self) {
        self.frames.clear();
    }

    /// Build a UI snapshot from the ring buffer.
    ///
    /// `summaries` holds the most recent `max_summaries` frames as timeline bars
    /// (oldest-first). `selected_detail` is the full breakdown for the frame whose
    /// number is `selected`; when `selected` is `None` — or names a frame that has
    /// already been evicted from the ring — it falls back to the latest frame. The
    /// result is `Serialize`/`Deserialize`, so the same builder backs both the
    /// in-process editor panel and any future cross-process transport.
    pub fn snapshot(&self, selected: Option<u64>, max_summaries: usize) -> ProfilerSnapshot {
        let skip = self.frames.len().saturating_sub(max_summaries);
        let summaries = self
            .frames
            .iter()
            .skip(skip)
            .map(|f| FrameSummary {
                frame_number: f.frame_number,
                total_us: f.total_us,
            })
            .collect();

        let selected_detail = selected
            .and_then(|n| self.get(n))
            .or_else(|| self.latest())
            .map(|f| FrameDetail {
                frame_number: f.frame_number,
                total_us: f.total_us,
                phases: f.phases.clone(),
                systems: f.systems.clone(),
                spans: f.spans.clone(),
                gpu_passes: f.gpu_passes.clone(),
            });

        ProfilerSnapshot {
            summaries,
            selected_detail,
        }
    }
}

#[cfg(test)]
mod tests {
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
}
