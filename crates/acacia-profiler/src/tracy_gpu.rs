use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};

use tracy_client::{Client, GpuContext, GpuContextType};

use crate::gpu::timestamp_delta;

/// One timestamp clock for Acacia's ordered graphics queue.
pub struct TracyGpuContext {
    context: GpuContext,
    clock: TimestampClock,
    thread: std::thread::ThreadId,
    live: Arc<AtomicBool>,
}

struct TimestampClock {
    raw: u64,
    ticks: i64,
    valid_bits: Option<u32>,
    maximum_gap: Option<Duration>,
    last_sample: Instant,
}

impl TimestampClock {
    fn new(raw: u64, valid_bits: Option<u32>, period_ns: f32) -> Option<Self> {
        if !period_ns.is_finite() || period_ns <= 0.0 {
            return None;
        }
        let maximum_gap = match valid_bits {
            Some(bits @ 1..=64) => Duration::try_from_secs_f64(
                (1_u64 << (bits - 1)) as f64 * f64::from(period_ns) / 1_000_000_000.0,
            )
            .ok(),
            Some(_) => return None,
            None => None,
        };
        Some(Self {
            raw,
            ticks: 0,
            valid_bits,
            maximum_gap,
            last_sample: Instant::now(),
        })
    }

    fn advance(&mut self, values: &[u64], valid_bits: Option<u32>) -> Option<Vec<i64>> {
        if valid_bits != self.valid_bits
            || self
                .maximum_gap
                .is_some_and(|gap| self.last_sample.elapsed() >= gap)
        {
            return None;
        }
        let mut raw = self.raw;
        let mut ticks = self.ticks;
        let mut normalized = Vec::with_capacity(values.len());
        for &value in values {
            ticks =
                ticks.checked_add(i64::try_from(timestamp_delta(raw, value, valid_bits)?).ok()?)?;
            normalized.push(ticks);
            raw = value;
        }
        self.raw = raw;
        self.ticks = ticks;
        self.last_sample = Instant::now();
        Some(normalized)
    }
}

impl TracyGpuContext {
    /// Call immediately after the startup calibration query completes. The
    /// clock starts at zero here; subsequent timestamps are allocation-independent
    /// tick distances from that sample, including reported counter wraps.
    pub fn new_vulkan(
        name: &str,
        raw: u64,
        valid_bits: Option<u32>,
        period_ns: f32,
    ) -> Option<Self> {
        let clock = TimestampClock::new(raw, valid_bits, period_ns)?;
        let context = Client::start()
            .new_gpu_context(Some(name), GpuContextType::Vulkan, 0, period_ns)
            .ok()?;
        Some(Self {
            context,
            clock,
            thread: std::thread::current().id(),
            live: Arc::new(AtomicBool::new(true)),
        })
    }

    pub fn frame(&self, capacity: u32) -> TracyGpuFrame {
        TracyGpuFrame {
            context: self.context.clone(),
            thread: self.thread,
            live: Arc::clone(&self.live),
            spans: (0..capacity).map(|_| Mutex::new(None)).collect(),
        }
    }

    pub fn is_active(&self) -> bool {
        self.live.load(Ordering::Acquire)
    }

    /// Upload in queue order. A reset, ambiguous wrap, or changed clock disables
    /// this context at the caller; it must never be repaired with invented time.
    pub fn report(
        &mut self,
        frame: &mut TracyGpuFrame,
        values: &[u64],
        valid_bits: Option<u32>,
    ) -> bool {
        if !self.live.load(Ordering::Acquire)
            || !values.len().is_multiple_of(2)
            || values.len() / 2 > frame.spans.len()
            || frame.spans[values.len() / 2..].iter().any(|slot| {
                slot.lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .is_some()
            })
        {
            self.live.store(false, Ordering::Release);
            return false;
        }
        let Some(timestamps) = self.clock.advance(values, valid_bits) else {
            self.live.store(false, Ordering::Release);
            return false;
        };
        for (slot, &[start, end]) in frame.spans.iter_mut().zip(timestamps.as_chunks::<2>().0) {
            if let Some(span) = slot
                .get_mut()
                .unwrap_or_else(|error| error.into_inner())
                .take()
            {
                span.upload_timestamp_start(start);
                span.upload_timestamp_end(end);
            }
        }
        true
    }
}

/// Live zones recorded on the submission thread and consumed after completion.
pub struct TracyGpuFrame {
    context: GpuContext,
    thread: std::thread::ThreadId,
    live: Arc<AtomicBool>,
    spans: Vec<Mutex<Option<tracy_client::GpuSpan>>>,
}

pub struct TracyGpuSpan {
    value: Option<tracy_client::GpuSpan>,
    live: Arc<AtomicBool>,
    _thread: std::marker::PhantomData<*mut ()>,
}

impl TracyGpuFrame {
    #[track_caller]
    pub fn begin(&self, name: &str) -> Option<TracyGpuSpan> {
        if !crate::tracy::is_enabled()
            || !self.live.load(Ordering::Acquire)
            || std::thread::current().id() != self.thread
        {
            return None;
        }
        let location = std::panic::Location::caller();
        self.context
            .span_alloc(name, "", location.file(), location.line())
            .ok()
            .map(|value| TracyGpuSpan {
                value: Some(value),
                live: Arc::clone(&self.live),
                _thread: std::marker::PhantomData,
            })
    }

    pub fn end(&self, slot: u32, mut span: TracyGpuSpan) {
        let mut value = span.value.take().expect("live span ends once");
        value.end_zone();
        if let Some(destination) = self.spans.get(slot as usize) {
            *destination
                .lock()
                .unwrap_or_else(|error| error.into_inner()) = Some(value);
        } else {
            self.live.store(false, Ordering::Release);
        }
    }

    pub fn has_unreported_spans(&self) -> bool {
        self.spans.iter().any(|slot| {
            slot.lock()
                .unwrap_or_else(|error| error.into_inner())
                .is_some()
        })
    }
}

impl Drop for TracyGpuSpan {
    fn drop(&mut self) {
        if self.value.is_some() {
            // Upstream Drop returns IDs without uploading times. Never allow
            // those IDs to be reused in a context containing abandoned zones.
            self.live.store(false, Ordering::Release);
        }
    }
}

impl Drop for TracyGpuFrame {
    fn drop(&mut self) {
        if self.has_unreported_spans() {
            self.live.store(false, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_unwraps_across_frames_and_rejects_reset_without_partial_advance() {
        let mut clock = TimestampClock::new(250, Some(8), 1_000_000.0).unwrap();
        assert_eq!(clock.advance(&[252, 3], Some(8)), Some(vec![2, 9]));
        assert_eq!(clock.advance(&[5, 4], Some(8)), None);
        assert_eq!(clock.advance(&[6, 10], Some(8)), Some(vec![12, 16]));
        assert_eq!(clock.advance(&[11], None), None);
    }

    #[test]
    fn clock_rejects_gaps_that_could_hide_multiple_wraps() {
        let mut clock = TimestampClock::new(10, Some(8), 1_000_000.0).unwrap();
        clock.last_sample = Instant::now() - Duration::from_secs(1);
        assert_eq!(clock.advance(&[20], Some(8)), None);
        let mut unknown = TimestampClock::new(10, None, 1.0).unwrap();
        assert_eq!(unknown.advance(&[9], None), None);
    }

    #[test]
    fn abandoned_queries_retire_context_before_upstream_recycles_ids() {
        let context = TracyGpuContext::new_vulkan("cancel test", 0, Some(64), 1.0).unwrap();
        let mut frame = context.frame(1);
        let mut span = context
            .context
            .span_alloc("abandoned", "", file!(), line!())
            .unwrap();
        span.end_zone();
        *frame.spans[0].get_mut().unwrap() = Some(span);
        assert!(context.is_active());
        drop(frame);
        assert!(!context.is_active());
    }

    #[test]
    fn completed_queries_keep_context_active_but_short_results_retire_it() {
        let mut context = TracyGpuContext::new_vulkan("result test", 0, Some(64), 1.0).unwrap();
        let mut complete = context.frame(1);
        let mut span = context
            .context
            .span_alloc("complete", "", file!(), line!())
            .unwrap();
        span.end_zone();
        *complete.spans[0].get_mut().unwrap() = Some(span);
        assert!(context.report(&mut complete, &[1, 2], Some(64)));
        drop(complete);
        assert!(context.is_active());

        let mut short = context.frame(1);
        let mut span = context
            .context
            .span_alloc("short", "", file!(), line!())
            .unwrap();
        span.end_zone();
        *short.spans[0].get_mut().unwrap() = Some(span);
        assert!(!context.report(&mut short, &[], Some(64)));
        assert!(!context.is_active());
    }
}
