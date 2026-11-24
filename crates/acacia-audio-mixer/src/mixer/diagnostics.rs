use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use acacia_audio_effects::cost::CostGroup;

#[derive(Clone, Debug, Default)]
pub struct AudioDiagnostics {
    inner: Arc<AudioDiagnosticsInner>,
}

#[derive(Debug, Default)]
struct AudioDiagnosticsInner {
    voices_rejected: AtomicU64,
    scheduled_rejected: AtomicU64,
    commands_dropped: AtomicU64,
    callback_deadline_misses: AtomicU64,
    render: CostGroup<2>,
    stream: CostGroup<3>,
    // Only decoder/control threads access this snapshot. The realtime mixer
    // never locks it, and readers cannot retain stream buffers or decoders.
    stream_buffers: std::sync::Mutex<acacia_audio_codec::stream::buffers::StreamBufferStatus>,
    stream_io_calls: AtomicU64,
    stream_io_bytes: AtomicU64,
    output_starvations: AtomicU64,
    output_underrun_frames: AtomicU64,
    stream_starvations: AtomicU64,
    stream_underrun_frames: AtomicU64,
    reclaim_overflow: AtomicU64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AudioDiagnosticsSnapshot {
    pub voices_rejected: u64,
    pub scheduled_rejected: u64,
    pub commands_dropped: u64,
    /// Callbacks whose execution exceeded the duration of their output buffer.
    pub callback_deadline_misses: u64,
    /// Average wall time the mixer takes to render a block, over roughly
    /// the last sixteen blocks.
    pub render_avg_micros: u64,
    /// The longest block the mixer has rendered.
    pub render_max_micros: u64,
    pub output_starvations: u64,
    pub output_underrun_frames: u64,
    pub stream_starvations: u64,
    pub stream_underrun_frames: u64,
    pub reclaim_overflow: u64,
    /// Moving average of each render call's wall time divided by its output
    /// duration. 100 means the entire callback budget; values may exceed 100.
    pub render_avg_percent: f64,
    pub render_max_percent: f64,
    /// Decoder opening and refill work per worker round, excluding idle waits.
    /// On web this measures the stream pump on the game thread.
    pub stream_avg_micros: u64,
    pub stream_max_micros: u64,
    /// Worker wall time outside measured filesystem calls. Includes scheduler
    /// preemption; this is not a thread CPU-time measurement.
    pub stream_processing_avg_micros: u64,
    pub stream_processing_max_micros: u64,
    /// Wall time inside file open/read/seek calls, including blocking and
    /// scheduler delays. Buffered-reader cache hits are excluded.
    pub stream_io_avg_micros: u64,
    pub stream_io_max_micros: u64,
    /// Lifetime filesystem activity; cost resets do not erase these counters.
    pub stream_io_calls: u64,
    pub stream_io_bytes: u64,
    pub render_window: u64,
    pub render_measurements: u64,
    pub stream_window: u64,
    pub stream_measurements: u64,
}

impl AudioDiagnostics {
    pub(crate) fn render_window(&self) -> u64 {
        self.inner.render.window()
    }

    pub(crate) fn stream_window(&self) -> u64 {
        self.inner.stream.window()
    }

    pub(crate) fn record_stream_buffers(
        &self,
        value: acacia_audio_codec::stream::buffers::StreamBufferStatus,
    ) {
        *self
            .inner
            .stream_buffers
            .lock()
            .expect("stream buffer diagnostics") = value;
    }

    pub fn stream_buffers(&self) -> acacia_audio_codec::stream::buffers::StreamBufferStatus {
        *self
            .inner
            .stream_buffers
            .lock()
            .expect("stream buffer diagnostics")
    }

    pub fn snapshot(&self) -> AudioDiagnosticsSnapshot {
        let [render, budget] = self.inner.render.read_all();
        let [stream, processing, io] = self.inner.stream.read_all();
        AudioDiagnosticsSnapshot {
            voices_rejected: self.inner.voices_rejected.load(Ordering::Relaxed),
            scheduled_rejected: self.inner.scheduled_rejected.load(Ordering::Relaxed),
            commands_dropped: self.inner.commands_dropped.load(Ordering::Relaxed),
            callback_deadline_misses: self.inner.callback_deadline_misses.load(Ordering::Relaxed),
            render_avg_micros: render.avg_micros,
            render_max_micros: render.max_micros,
            output_starvations: self.inner.output_starvations.load(Ordering::Relaxed),
            output_underrun_frames: self.inner.output_underrun_frames.load(Ordering::Relaxed),
            stream_starvations: self.inner.stream_starvations.load(Ordering::Relaxed),
            stream_underrun_frames: self.inner.stream_underrun_frames.load(Ordering::Relaxed),
            reclaim_overflow: self.inner.reclaim_overflow.load(Ordering::Relaxed),
            render_avg_percent: budget.avg_micros as f64 / 10_000.0,
            render_max_percent: budget.max_micros as f64 / 10_000.0,
            stream_avg_micros: stream.avg_micros,
            stream_max_micros: stream.max_micros,
            stream_processing_avg_micros: processing.avg_micros,
            stream_processing_max_micros: processing.max_micros,
            stream_io_avg_micros: io.avg_micros,
            stream_io_max_micros: io.max_micros,
            stream_io_calls: self.inner.stream_io_calls.load(Ordering::Relaxed),
            stream_io_bytes: self.inner.stream_io_bytes.load(Ordering::Relaxed),
            render_window: render.window,
            render_measurements: render.measurements,
            stream_window: stream.window,
            stream_measurements: stream.measurements,
        }
    }
    test_access! {

        pub(crate) fn reject_scheduled(&self) {
            self.inner
                .scheduled_rejected
                .fetch_add(1, Ordering::Relaxed);
        }
    }

    test_access! {

        pub(crate) fn drop_command(&self) {
            self.inner.commands_dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    test_access! {

        pub(crate) fn record_render_cost(
            &self,
            window: u64,
            elapsed: Duration,
            frames: usize,
            sample_rate: u32,
        ) {
            let budget = if frames != 0 && sample_rate != 0 {
                // Normalize each measurement to one second of output before
                // averaging, so changing callback sizes does not distort load.
                let normalized =
                    elapsed.as_nanos().saturating_mul(u128::from(sample_rate)) / frames as u128;
                Some(Duration::from_nanos(
                    normalized.min(u128::from(u64::MAX)) as u64
                ))
            } else {
                None
            };
            self.inner
                .render
                .record_all(window, [Some(elapsed), budget]);
        }
    }

    test_access! {

        pub(crate) fn record_stream_cost(
            &self,
            window: u64,
            elapsed: Duration,
            io: acacia_audio_codec::stream::io::IoCost,
        ) {
            self.inner.stream.record_all(
                window,
                [
                    Some(elapsed),
                    Some(elapsed.saturating_sub(io.elapsed)),
                    Some(io.elapsed),
                ],
            );
            self.inner
                .stream_io_calls
                .fetch_add(io.calls, Ordering::Relaxed);
            self.inner
                .stream_io_bytes
                .fetch_add(io.bytes, Ordering::Relaxed);
        }
    }

    test_access! {

        pub(crate) fn record_stream_underrun(&self, frames: u64) {
            if frames == 0 {
                return;
            }
            self.inner
                .stream_starvations
                .fetch_add(1, Ordering::Relaxed);
            self.inner
                .stream_underrun_frames
                .fetch_add(frames, Ordering::Relaxed);
        }
    }

    test_access! {

        pub(crate) fn record_reclaim_overflow(&self) {
            self.inner.reclaim_overflow.fetch_add(1, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
#[path = "../tests/mixer/diagnostics/mod.rs"]
mod tests;

pub trait AudioDiagnosticsInternal: Sized {
    fn record_callback_deadline_miss(&self);

    fn record_host_xrun(&self);

    fn record_output_underrun(&self, frames: u64);

    fn reject_voice(&self);

    /// Start new render and stream cost windows. Error and I/O counters remain
    /// cumulative. Work started before its window reset cannot seed the new one.
    fn reset_costs(&self);
}

impl AudioDiagnosticsInternal for AudioDiagnostics {
    fn record_callback_deadline_miss(&self) {
        self.inner
            .callback_deadline_misses
            .fetch_add(1, Ordering::Relaxed);
    }

    fn record_host_xrun(&self) {
        // CPAL reports the event without a missing-frame count.
        self.inner
            .output_starvations
            .fetch_add(1, Ordering::Relaxed);
    }

    fn record_output_underrun(&self, frames: u64) {
        if frames != 0 {
            self.inner
                .output_starvations
                .fetch_add(1, Ordering::Relaxed);
            self.inner
                .output_underrun_frames
                .fetch_add(frames, Ordering::Relaxed);
        }
    }

    fn reject_voice(&self) {
        self.inner.voices_rejected.fetch_add(1, Ordering::Relaxed);
    }

    /// Start new render and stream cost windows. Error and I/O counters remain
    /// cumulative. Work started before its window reset cannot seed the new one.
    fn reset_costs(&self) {
        self.inner.render.reset();
        self.inner.stream.reset();
    }
}
