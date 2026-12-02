use std::collections::VecDeque;

use crate::config::ProfilerTarget;
use crate::data::{CounterRecord, GaugeRecord, GpuPassTiming, PhaseTimings, ProfilerFrame, SpanRecord, SystemTiming};
use crate::snapshot::{ProfilerFrameRange, ProfilerFrameSummary, ProfilerSnapshot};

fn drain_vec_preserving_capacity<T>(vec: &mut Vec<T>) -> Vec<T> {
    let mut drained = Vec::with_capacity(vec.capacity());
    drained.append(vec);
    drained
}

/// Per-frame timing collector. Used internally during a single frame, then
/// finalized into a [`ProfilerFrame`].
#[derive(Default)]
pub struct FrameCollector {
    pub frame_number: u64,
    pub dropped_spans: u32,
    pub phases: PhaseTimings,
    pub systems: Vec<SystemTiming>,
    pub spans: Vec<SpanRecord>,
    pub counters: Vec<CounterRecord>,
    pub gauges: Vec<GaugeRecord>,
    pub gpu_passes: Vec<GpuPassTiming>,
}

impl FrameCollector {
    /// Start collecting a new frame.
    pub fn begin(&mut self, frame_number: u64) {
        self.frame_number = frame_number;
        self.dropped_spans = 0;
        self.phases = PhaseTimings::default();
        self.systems.clear();
        self.spans.clear();
        self.counters.clear();
        self.gauges.clear();
        self.gpu_passes.clear();
    }

    /// Record a system's execution time.
    pub fn record_system(
        &mut self,
        name: &str,
        phase: &str,
        start_us: f64,
        duration_us: f64,
        thread_index: usize,
        exclusive: bool,
    ) {
        self.systems.push(SystemTiming {
            name: name.to_string(),
            phase: phase.to_string(),
            start_us,
            duration_us,
            thread_index,
            exclusive,
        });
    }

    /// Finish the frame and produce a [`ProfilerFrame`].
    pub fn finish(&mut self) -> ProfilerFrame {
        ProfilerFrame {
            frame_number: self.frame_number,
            total_us: self.phases.total_us(),
            dropped_spans: self.dropped_spans,
            phases: self.phases.clone(),
            systems: drain_vec_preserving_capacity(&mut self.systems),
            spans: drain_vec_preserving_capacity(&mut self.spans),
            counters: drain_vec_preserving_capacity(&mut self.counters),
            gauges: drain_vec_preserving_capacity(&mut self.gauges),
            gpu_passes: drain_vec_preserving_capacity(&mut self.gpu_passes),
        }
    }
}

/// Ring buffer of captured frames. Stores the last N frames of profiling data.
pub struct ProfilerState {
    target: ProfilerTarget,
    frames: VecDeque<ProfilerFrame>,
    capacity: usize,
}

impl ProfilerState {
    pub fn new(capacity: usize) -> Self {
        Self::with_target(capacity, ProfilerTarget::default())
    }

    pub fn with_target(capacity: usize, target: ProfilerTarget) -> Self {
        let capacity = capacity.max(1);
        Self {
            target,
            frames: VecDeque::with_capacity(capacity),
            capacity,
        }
    }

    /// Target execution environment this state records for.
    pub fn target(&self) -> ProfilerTarget {
        self.target
    }

    /// Update the execution target this state reports in snapshots.
    pub fn set_target(&mut self, target: ProfilerTarget) {
        self.target = target;
    }

    /// Push a completed frame. Evicts the oldest frame if at capacity.
    pub fn push(&mut self, frame: ProfilerFrame) {
        if self.frames.len() >= self.capacity {
            self.frames.pop_front();
        }
        self.frames.push_back(frame);
    }

    /// Look up a captured frame by frame number.
    pub fn get(&self, frame_number: u64) -> Option<&ProfilerFrame> {
        self.frames.iter().rev().find(|f| f.frame_number == frame_number)
    }

    /// Append resolved GPU pass timings onto a previously recorded frame.
    /// Returns false if that frame has already been evicted or was never recorded.
    pub fn append_gpu_passes(&mut self, frame_number: u64, passes: Vec<GpuPassTiming>) -> bool {
        let Some(frame) = self.frames.iter_mut().rev().find(|f| f.frame_number == frame_number) else {
            return false;
        };
        frame.gpu_passes.extend(passes);
        true
    }

    /// Most recently captured frame.
    pub fn latest(&self) -> Option<&ProfilerFrame> {
        self.frames.back()
    }

    /// All frames currently in the ring buffer (oldest first).
    pub fn frames(&self) -> &VecDeque<ProfilerFrame> {
        &self.frames
    }

    /// Get a range of frames by index (0 = oldest).
    pub fn range(&self, start: usize, end: usize) -> Vec<&ProfilerFrame> {
        self.frames.iter().skip(start).take(end.saturating_sub(start)).collect()
    }

    /// Filter captured frames within an inclusive frame number range.
    pub fn frames_in_range(&self, range: ProfilerFrameRange) -> Vec<&ProfilerFrame> {
        self.frames
            .iter()
            .filter(|f| f.frame_number >= range.start_frame && f.frame_number <= range.end_frame)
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

    /// Build a self-contained snapshot for UI / IPC push.
    ///
    /// `max_summaries` caps how many trailing frames are included in `summaries`
    /// (oldest-first). `selected_frame` is the full breakdown for the frame whose
    /// `frame_number == selected`, falling back to the latest frame if `selected`
    /// is `None` or has been evicted from the ring buffer.
    pub fn snapshot(&self, selected: Option<u64>, max_summaries: usize) -> ProfilerSnapshot {
        let skip = self.frames.len().saturating_sub(max_summaries);
        let summaries = self
            .frames
            .iter()
            .skip(skip)
            .map(|f| ProfilerFrameSummary {
                frame_number: f.frame_number,
                total_us: f.total_us,
            })
            .collect();

        let selected_frame = selected.and_then(|n| self.get(n)).or_else(|| self.latest()).cloned();

        ProfilerSnapshot {
            target: self.target,
            summaries,
            selected_frame,
        }
    }
}

#[cfg(test)]
#[path = "tests/state/mod.rs"]
mod tests;
