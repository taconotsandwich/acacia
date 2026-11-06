use std::collections::VecDeque;

use acacia_ecs::resource::Resource;
use acacia_gpu::{GpuDevice, GpuError, SubmissionId, TimestampQueryPool};
use acacia_profiler::GpuFrameTimings;

use crate::TimestampFrame;

#[cfg(feature = "profiler-tracy-gpu")]
mod calibration;
mod setup;

pub(crate) use setup::prepare_gpu_profiler;

struct PendingFrame {
    slot: usize,
    frame_number: u64,
    submission: SubmissionId,
    labels: Vec<String>,
}

/// Bounded timestamp storage. Submitted slots remain owned until their results
/// are consumed; exhausted storage drops a profiling sample rather than waiting.
pub struct GpuProfiler {
    frames: Vec<TimestampFrame>,
    free: Vec<usize>,
    pending: VecDeque<PendingFrame>,
    recording: Option<(usize, u64)>,
    period_ns: f32,
    disabled: bool,
    next_frame: u64,
    dropped_frames: u64,
    #[cfg(feature = "profiler-tracy-gpu")]
    tracy: Option<acacia_profiler::tracy_gpu::TracyGpuContext>,
}

impl Resource for GpuProfiler {}

impl GpuProfiler {
    pub fn new(gpu: &GpuDevice) -> Option<Self> {
        Self::with_capacity(gpu, 64)
    }

    pub fn with_capacity(gpu: &GpuDevice, capacity: u32) -> Option<Self> {
        Self::with_limits(gpu, capacity, 3)
    }

    /// Configure passes per frame and the maximum number of outstanding frames.
    pub fn with_limits(gpu: &GpuDevice, capacity: u32, frames_in_flight: usize) -> Option<Self> {
        if frames_in_flight == 0 {
            return None;
        }
        let period_ns = TimestampQueryPool::timestamp_period_ns(gpu)?;
        let frames = (0..frames_in_flight)
            .map(|_| TimestampQueryPool::new(gpu, capacity).map(TimestampFrame::new))
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            frames,
            free: (0..frames_in_flight).rev().collect(),
            pending: VecDeque::new(),
            recording: None,
            period_ns,
            disabled: false,
            next_frame: 0,
            dropped_frames: 0,
            #[cfg(feature = "profiler-tracy-gpu")]
            tracy: calibration::calibrate(gpu, period_ns),
        })
    }

    pub fn dropped_frames(&self) -> u64 {
        self.dropped_frames
    }

    /// Reserve a free slot, with a fallback sequence for standalone renderers.
    pub fn begin_frame(&mut self, frame_number: Option<u64>) -> Option<&TimestampFrame> {
        self.cancel_frame();
        let frame_number = frame_number.unwrap_or(self.next_frame);
        self.next_frame = frame_number.saturating_add(1);
        if self.disabled {
            return None;
        }
        let Some(slot) = self.free.pop() else {
            self.dropped_frames = self.dropped_frames.saturating_add(1);
            return None;
        };
        #[cfg(feature = "profiler-tracy-gpu")]
        {
            self.frames[slot].tracy = self
                .tracy
                .as_ref()
                .filter(|context| acacia_profiler::tracy::is_enabled() && context.is_active())
                .map(|context| context.frame(self.frames[slot].pool.capacity()));
        }
        self.recording = Some((slot, frame_number));
        Some(&self.frames[slot])
    }

    pub fn submitted(&mut self, submission: Option<SubmissionId>, labels: Vec<String>) {
        let Some((slot, frame_number)) = self.recording.take() else {
            return;
        };
        if let Some(submission) = submission.filter(|_| !labels.is_empty()) {
            self.pending.push_back(PendingFrame {
                slot,
                frame_number,
                submission,
                labels,
            });
        } else {
            self.release(slot);
        }
    }

    pub fn cancel_frame(&mut self) {
        if let Some((slot, _)) = self.recording.take() {
            self.release(slot);
        }
    }

    fn release(&mut self, slot: usize) {
        #[cfg(feature = "profiler-tracy-gpu")]
        {
            if self.frames[slot]
                .tracy
                .as_ref()
                .is_some_and(|frame| frame.has_unreported_spans())
            {
                self.tracy = None;
            }
            self.frames[slot].tracy = None;
        }
        self.free.push(slot);
    }

    /// Consume only ready frames in submission order. Device errors propagate;
    /// unavailable instrumentation disables this collector without stopping draws.
    pub fn resolve(&mut self, gpu: &GpuDevice) -> Result<Vec<GpuFrameTimings>, GpuError> {
        let mut completed = Vec::new();
        if self.disabled {
            return Ok(completed);
        }
        while let Some(pending) = self.pending.front() {
            let result = self.frames[pending.slot].pool.read_completed(
                gpu,
                pending.labels.len() as u32 * 2,
                pending.submission,
            );
            let raw = match result {
                Ok(Some(raw)) => raw,
                Ok(None) => break,
                Err(error) => {
                    self.disabled = true;
                    return Err(error);
                }
            };
            let pending = self.pending.pop_front().expect("front was present");
            if let Some(timings) = GpuFrameTimings::from_timestamps(
                pending.frame_number,
                &pending.labels,
                &raw.values,
                raw.valid_bits,
                self.period_ns,
            ) {
                completed.push(timings);
            } else {
                self.dropped_frames = self.dropped_frames.saturating_add(1);
            }
            #[cfg(feature = "profiler-tracy-gpu")]
            if let (Some(context), Some(frame)) = (
                self.tracy.as_mut(),
                self.frames[pending.slot].tracy.as_mut(),
            ) {
                if !context.report(frame, &raw.values, raw.valid_bits) {
                    tracing::warn!(
                        "GPU clock changed or timestamp order was ambiguous; Tracy GPU reporting disabled"
                    );
                    self.tracy = None;
                }
            }
            self.release(pending.slot);
        }
        Ok(completed)
    }
}

#[cfg(test)]
#[path = "tests/gpu_profiler/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/gpu_profiler/native.rs"]
mod native_tests;
