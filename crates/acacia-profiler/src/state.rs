use std::collections::VecDeque;

use crate::data::{FrameRecord, GpuPassTiming, PhaseTimings, SpanRecord, SystemTiming};
use crate::snapshot::{FrameDetail, FrameSummary, ProfilerSnapshot};

fn drain_vec_preserving_capacity<T>(source: &mut Vec<T>) -> Vec<T> {
    let mut drained = Vec::with_capacity(source.len());
    drained.append(source);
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

    /// Attach delayed GPU data only to the frame that recorded it. Returns
    /// false if that frame has not been collected or has already been evicted.
    pub fn append_gpu_passes(&mut self, frame_number: u64, passes: Vec<GpuPassTiming>) -> bool {
        let Some(frame) = self
            .frames
            .iter_mut()
            .find(|f| f.frame_number == frame_number)
        else {
            return false;
        };
        frame.gpu_passes.extend(passes);
        true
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
#[path = "tests/state/mod.rs"]
mod tests;
