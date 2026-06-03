//! GPU profiling integration: manages the timestamp query pool lifecycle
//! and feeds resolved timings into the profiler plugin.
//!
//! All types and functions in this module are gated behind the `profiler-gpu`
//! feature. When the feature is disabled, none of this code is compiled.

use acacia_ecs::resource::Resource;
use acacia_gpu::{GpuDevice, TimestampQueryPool};
use acacia_profiler::GpuTimestampState;

/// Owns the GPU timestamp query pool and the bookkeeping state that tracks
/// pending frames and label assignments.
///
/// Insert this as a resource via `GpuProfiler::new()` during app setup.
/// Before each frame's render graph execution, call `begin_frame()`.
/// After readback (post-present), call `resolve()` and deposit the
/// results into `PendingGpuPassTimings`.
pub struct GpuProfiler {
    pub pool: TimestampQueryPool,
    pub state: GpuTimestampState,
}

impl Resource for GpuProfiler {}

impl GpuProfiler {
    /// Default number of timestamp pairs (passes) per frame.
    const DEFAULT_CAPACITY: u32 = 64;

    /// Create a new GPU profiler. Returns `None` if the adapter does not
    /// support timestamp queries.
    pub fn new(gpu: &GpuDevice) -> Option<Self> {
        Self::with_capacity(gpu, Self::DEFAULT_CAPACITY)
    }

    /// Create a new GPU profiler with the specified pair capacity.
    /// Returns `None` if the adapter does not support timestamp queries.
    pub fn with_capacity(gpu: &GpuDevice, capacity: u32) -> Option<Self> {
        let pool = TimestampQueryPool::new(gpu, capacity)?;
        let period = TimestampQueryPool::timestamp_period_ns(gpu);
        let state = GpuTimestampState::new(capacity, period);
        Some(Self { pool, state })
    }

    /// Start a new profiling frame. Must be called before executing the
    /// render graph for this frame.
    pub fn begin_frame(&mut self, frame_number: u64) {
        self.state.begin_frame(frame_number);
    }

    /// Reserve a timestamp pair for a named pass. Returns the query slot
    /// index, or `None` if the pool is full this frame.
    ///
    /// The caller should then use `pool.write_timestamp(encoder, slot * 2)`
    /// before the pass and `pool.write_timestamp(encoder, slot * 2 + 1)`
    /// after the pass.
    pub fn begin_pass(&mut self, label: &str) -> Option<u32> {
        self.state.begin_pass(label)
    }

    /// Record the labels of the passes timed this frame, in slot order.
    ///
    /// Use this when the timestamps were written by the render graph itself
    /// (via `execute_with_world_profiled`) rather than by per-pass `begin_pass`
    /// calls: the graph fills a `Vec<String>` of pass names in the same order it
    /// wrote the timestamp pairs, and this attaches them to the current frame so
    /// `resolve()` can map each (begin, end) pair to its label.
    pub fn record_passes(&mut self, names: Vec<String>) {
        if let Some(pending) = self.state.pending_frames.back_mut() {
            pending.query_count = names.len() as u32;
            pending.labels = names;
        }
    }

    /// After the GPU has finished executing, read back the timestamps and
    /// resolve them into `GpuPassTiming` records.
    pub fn resolve(&mut self, gpu: &GpuDevice) -> Vec<acacia_profiler::GpuPassTiming> {
        let raw = self.pool.map_readback(gpu);
        self.state.resolve_frame(&raw)
    }

    /// Access the underlying timestamp query pool (e.g. for
    /// `write_timestamp` and `resolve` on the command encoder).
    pub fn pool(&self) -> &TimestampQueryPool {
        &self.pool
    }
}
