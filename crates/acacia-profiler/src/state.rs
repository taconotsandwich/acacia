use std::collections::VecDeque;

use crate::data::{FrameRecord, GpuPassTiming, PhaseTimings, SpanRecord, SystemTiming};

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
            systems: std::mem::take(&mut self.systems),
            spans: std::mem::take(&mut self.spans),
            gpu_passes: std::mem::take(&mut self.gpu_passes),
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
}
