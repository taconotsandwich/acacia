use std::collections::VecDeque;

use acacia_ecs::World;
use acacia_ecs::resource::Resource;
use acacia_gpu::{GpuDevice, GpuError, TimestampQueryPool};
use acacia_profiler::GpuFrameTimings;
use acacia_rhi::SubmissionId;

use crate::TimestampFrame;
use crate::timestamp_frame::GpuPassRecorder;

mod setup;

pub(crate) use setup::prepare_gpu_profiler;

/// Default timestamp query slots in flight. Multiple submissions can happen
/// within one frame (particle simulation, water cascades, and render graphs),
/// so three frames in flight need more than three slots.
const DEFAULT_FRAMES_IN_FLIGHT: usize = 12;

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
}

impl Resource for GpuProfiler {}

impl GpuProfiler {
    pub fn new(gpu: &GpuDevice) -> Option<Self> {
        Self::with_capacity(gpu, 64)
    }

    pub fn with_capacity(gpu: &GpuDevice, capacity: u32) -> Option<Self> {
        Self::with_limits(gpu, capacity, DEFAULT_FRAMES_IN_FLIGHT)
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
            let result =
                self.frames[pending.slot]
                    .pool
                    .read_completed(gpu, pending.labels.len() as u32 * 2, pending.submission);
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
            self.release(pending.slot);
        }
        Ok(completed)
    }
}

pub(crate) struct ProfilingRequest {
    pub(crate) frame_number: Option<u64>,
    pub(crate) configured: bool,
    pub(crate) enabled: bool,
}

pub(crate) fn profiling_request(world: &World) -> ProfilingRequest {
    let frame_number = acacia_app::profiler_frame_number(world);
    let config = world.get_resource::<acacia_app::ProfilerConfigRes>();
    let configured = config
        .as_ref()
        .is_some_and(|config| config.0.enabled && config.0.gpu_profiling && frame_number.is_some());
    let enabled = config.is_none() || configured;
    ProfilingRequest {
        frame_number,
        configured,
        enabled,
    }
}

pub(crate) fn resolve_into_pending(world: &mut World, gpu: &GpuDevice, profiler: &mut GpuProfiler) {
    match profiler.resolve(gpu) {
        Ok(completed) => {
            if !completed.is_empty()
                && let Some(mut pending) = world.get_resource_mut::<acacia_app::PendingGpuPassTimings>()
            {
                pending.0.extend(completed);
            }
        }
        Err(error) => tracing::warn!("GPU profiling disabled: {error}"),
    }
}

pub(crate) fn profile_gpu_submission<T, E>(
    world: &mut World,
    gpu: &GpuDevice,
    run: impl FnOnce(&mut GpuPassRecorder<'_>) -> Result<(Option<SubmissionId>, T), E>,
) -> Result<T, E> {
    let request = profiling_request(world);
    prepare_gpu_profiler(world, gpu, request.configured);
    let mut run = Some(run);
    if let Some(result) = world.resource_scope::<GpuProfiler, _>(|world, mut profiler| {
        resolve_into_pending(world, gpu, &mut profiler);
        let pool = request
            .enabled
            .then(|| profiler.begin_frame(request.frame_number).map(TimestampFrame::pool))
            .flatten();
        let mut recorder = GpuPassRecorder::new(pool);
        let result = run.take().expect("profiled closure runs once")(&mut recorder);
        let labels = recorder.into_labels();
        match &result {
            Ok((submission, _)) => profiler.submitted(*submission, labels),
            Err(_) => profiler.cancel_frame(),
        }
        result.map(|(_, value)| value)
    }) {
        return result;
    }
    let mut recorder = GpuPassRecorder::inactive();
    run.take().expect("fallback closure runs once")(&mut recorder).map(|(_, value)| value)
}

#[cfg(test)]
#[path = "tests/gpu_profiler/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/gpu_profiler/native.rs"]
mod native_tests;
