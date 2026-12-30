use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::{FailureKind, SourceLocation, TestFailure};

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum MeasureOptionsError {
    #[error("sample_frames must be greater than zero")]
    ZeroSampleFrames,
}

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum MeasureBudgetError {
    #[error("{field} must be finite and nonnegative, got {value}")]
    InvalidFrameLimit { field: &'static str, value: f64 },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct MeasureOptions {
    pub warmup_frames: u32,
    pub sample_frames: u32,
}

impl Default for MeasureOptions {
    fn default() -> Self {
        Self {
            warmup_frames: 10,
            sample_frames: 60,
        }
    }
}

impl MeasureOptions {
    pub(crate) fn validate(&self) -> Result<(), MeasureOptionsError> {
        if self.sample_frames == 0 {
            return Err(MeasureOptionsError::ZeroSampleFrames);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct MeasureBudget {
    pub max_median_frame_ms: Option<f64>,
    pub max_p95_frame_ms: Option<f64>,
    pub max_allocations_per_frame: Option<u64>,
    pub max_allocated_bytes_per_frame: Option<u64>,
    pub max_peak_rss_bytes: Option<u64>,
    pub max_managed_allocated_bytes_per_frame: Option<u64>,
}

impl MeasureBudget {
    pub(crate) fn validate(&self) -> Result<(), MeasureBudgetError> {
        for (field, limit) in [
            ("max_median_frame_ms", self.max_median_frame_ms),
            ("max_p95_frame_ms", self.max_p95_frame_ms),
        ] {
            if let Some(value) = limit
                && (!value.is_finite() || value < 0.0)
            {
                return Err(MeasureBudgetError::InvalidFrameLimit { field, value });
            }
        }
        Ok(())
    }

    /// Checks every configured hard limit against `measurement`, returning an
    /// assertion failure naming the measured value, limit, and frame count.
    #[track_caller]
    pub fn check(&self, measurement: &Measurement) -> Result<(), TestFailure> {
        self.validate()
            .map_err(|error| TestFailure::assertion(error.to_string()))?;
        let frames = measurement.sample_frames;
        let name = &measurement.name;
        if let Some(limit) = self.max_median_frame_ms
            && measurement.median_frame_ms > limit
        {
            return Err(budget_failure_f64(
                name,
                "max_median_frame_ms",
                measurement.median_frame_ms,
                limit,
                "ms",
                frames,
            ));
        }
        if let Some(limit) = self.max_p95_frame_ms
            && measurement.p95_frame_ms > limit
        {
            return Err(budget_failure_f64(
                name,
                "max_p95_frame_ms",
                measurement.p95_frame_ms,
                limit,
                "ms",
                frames,
            ));
        }
        if let Some(limit) = self.max_allocations_per_frame
            && measurement.allocations_per_frame > limit
        {
            return Err(budget_failure_u64(
                name,
                "max_allocations_per_frame",
                measurement.allocations_per_frame,
                limit,
                "allocations/frame",
                frames,
            ));
        }
        if let Some(limit) = self.max_allocated_bytes_per_frame
            && measurement.allocated_bytes_per_frame > limit
        {
            return Err(budget_failure_u64(
                name,
                "max_allocated_bytes_per_frame",
                measurement.allocated_bytes_per_frame,
                limit,
                "bytes/frame",
                frames,
            ));
        }
        if let Some(limit) = self.max_peak_rss_bytes
            && measurement.peak_rss_bytes > limit
        {
            return Err(budget_failure_u64(
                name,
                "max_peak_rss_bytes",
                measurement.peak_rss_bytes,
                limit,
                "bytes",
                frames,
            ));
        }
        if let Some(limit) = self.max_managed_allocated_bytes_per_frame
            && let Some(measured) = measurement.managed_allocated_bytes_per_frame
            && measured > limit
        {
            return Err(budget_failure_u64(
                name,
                "max_managed_allocated_bytes_per_frame",
                measured,
                limit,
                "bytes/frame",
                frames,
            ));
        }
        Ok(())
    }
}

#[track_caller]
fn budget_failure_f64(name: &str, metric: &str, measured: f64, limit: f64, unit: &str, frames: u32) -> TestFailure {
    let mut failure = TestFailure::assertion(format!(
        "measurement '{name}' exceeded {metric}: \
         measured {measured:.3} {unit} > limit {limit:.3} {unit} over {frames} frames"
    ));
    failure.expected = Some(Box::new(serde_json::json!(limit)));
    failure.actual = Some(Box::new(serde_json::json!(measured)));
    failure
}

#[track_caller]
fn budget_failure_u64(name: &str, metric: &str, measured: u64, limit: u64, unit: &str, frames: u32) -> TestFailure {
    let mut failure = TestFailure::assertion(format!(
        "measurement '{name}' exceeded {metric}: measured {measured} {unit} > limit {limit} {unit} over {frames} frames"
    ));
    failure.expected = Some(Box::new(serde_json::json!(limit)));
    failure.actual = Some(Box::new(serde_json::json!(measured)));
    failure
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Measurement {
    pub name: String,
    pub sample_frames: u32,
    pub median_frame_ms: f64,
    pub p95_frame_ms: f64,
    pub min_frame_ms: f64,
    pub max_frame_ms: f64,
    pub allocations_per_frame: u64,
    pub allocated_bytes_per_frame: u64,
    pub peak_rss_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub managed_allocated_bytes_per_frame: Option<u64>,
}

/// Cumulative process heap counters updated by a test worker's counting
/// global allocator.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AllocationSnapshot {
    pub allocations: u64,
    pub allocated_bytes: u64,
    pub deallocations: u64,
    pub deallocated_bytes: u64,
    pub peak_live_bytes: u64,
}

static COUNTING_ALLOCATOR_INSTALLED: AtomicBool = AtomicBool::new(false);
static ALLOC_COUNT: AtomicU64 = AtomicU64::new(0);
static ALLOC_BYTES: AtomicU64 = AtomicU64::new(0);
static DEALLOC_COUNT: AtomicU64 = AtomicU64::new(0);
static DEALLOC_BYTES: AtomicU64 = AtomicU64::new(0);
static LIVE_BYTES: AtomicU64 = AtomicU64::new(0);
static PEAK_LIVE_BYTES: AtomicU64 = AtomicU64::new(0);

pub(crate) fn mark_counting_allocator_installed() {
    COUNTING_ALLOCATOR_INSTALLED.store(true, Ordering::Release);
}

pub(crate) fn is_counting_allocator_installed() -> bool {
    COUNTING_ALLOCATOR_INSTALLED.load(Ordering::Acquire)
}

pub(crate) fn record_allocation(bytes: usize) {
    let bytes = bytes as u64;
    ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
    ALLOC_BYTES.fetch_add(bytes, Ordering::Relaxed);
    let live = LIVE_BYTES.fetch_add(bytes, Ordering::Relaxed).wrapping_add(bytes);
    PEAK_LIVE_BYTES.fetch_max(live, Ordering::Relaxed);
}

pub(crate) fn record_deallocation(bytes: usize) {
    let bytes = bytes as u64;
    DEALLOC_COUNT.fetch_add(1, Ordering::Release);
    DEALLOC_BYTES.fetch_add(bytes, Ordering::Release);
    let _ = LIVE_BYTES.try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
        Some(current.saturating_sub(bytes))
    });
}

pub(crate) fn snapshot_allocations() -> AllocationSnapshot {
    let deallocations = DEALLOC_COUNT.load(Ordering::Acquire);
    let deallocated_bytes = DEALLOC_BYTES.load(Ordering::Acquire);
    AllocationSnapshot {
        allocations: ALLOC_COUNT.load(Ordering::Relaxed),
        allocated_bytes: ALLOC_BYTES.load(Ordering::Relaxed),
        deallocations,
        deallocated_bytes,
        peak_live_bytes: PEAK_LIVE_BYTES.load(Ordering::Relaxed),
    }
}

/// Host-side sampler for one measurement window. Warm-up frames are skipped
/// completely; sample frames record duration and native allocation deltas;
/// peak RSS is sampled once on the final measured frame.
pub struct MeasurementWindow {
    name: String,
    options: MeasureOptions,
    budget: Option<MeasureBudget>,
    source: Option<SourceLocation>,
    warmup_remaining: u32,
    frame_times_ms: Vec<f64>,
    total_allocations: u64,
    total_allocated_bytes: u64,
    peak_rss_bytes: u64,
    managed_allocated_bytes: Option<u64>,
}

impl MeasurementWindow {
    pub fn new(
        name: String,
        options: MeasureOptions,
        budget: Option<MeasureBudget>,
        source: Option<SourceLocation>,
    ) -> Result<Self, TestFailure> {
        if name.trim().is_empty() {
            return Err(TestFailure::new(
                FailureKind::Script,
                "measurement name must be nonempty",
            ));
        }
        options
            .validate()
            .map_err(|error| TestFailure::new(FailureKind::Script, error.to_string()))?;
        if let Some(budget) = budget {
            budget
                .validate()
                .map_err(|error| TestFailure::new(FailureKind::Script, error.to_string()))?;
        }
        Ok(Self {
            name,
            options,
            budget,
            source,
            warmup_remaining: options.warmup_frames,
            // Pre-allocate before sampling so recording durations does not
            // allocate during the measured window.
            frame_times_ms: Vec::with_capacity(options.sample_frames as usize),
            total_allocations: 0,
            total_allocated_bytes: 0,
            peak_rss_bytes: 0,
            managed_allocated_bytes: None,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn sample_frames(&self) -> u32 {
        self.options.sample_frames
    }

    pub fn is_warming_up(&self) -> bool {
        self.warmup_remaining > 0
    }

    pub fn is_complete(&self) -> bool {
        self.warmup_remaining == 0 && self.frame_times_ms.len() == self.options.sample_frames as usize
    }

    pub fn record_warmup_frame(&mut self) {
        self.warmup_remaining = self.warmup_remaining.saturating_sub(1);
    }

    pub fn record_sample_frame(
        &mut self,
        elapsed_ms: f64,
        before: AllocationSnapshot,
        after: AllocationSnapshot,
        read_peak_rss: impl FnOnce() -> u64,
    ) {
        if self.warmup_remaining > 0 {
            self.warmup_remaining -= 1;
            return;
        }
        if self.is_complete() {
            return;
        }
        let elapsed_ms = if elapsed_ms.is_finite() && elapsed_ms >= 0.0 {
            elapsed_ms
        } else {
            0.0
        };
        self.frame_times_ms.push(elapsed_ms);
        self.total_allocations = self
            .total_allocations
            .saturating_add(after.allocations.saturating_sub(before.allocations));
        self.total_allocated_bytes = self
            .total_allocated_bytes
            .saturating_add(after.allocated_bytes.saturating_sub(before.allocated_bytes));
        if self.is_complete() {
            self.peak_rss_bytes = read_peak_rss();
        }
    }

    pub fn set_managed_allocated_bytes(&mut self, bytes: u64) {
        self.managed_allocated_bytes = Some(bytes);
    }

    pub fn finish(self) -> Result<(Measurement, Option<TestFailure>), TestFailure> {
        if !self.is_complete() {
            return Err(TestFailure::new(
                FailureKind::Script,
                format!(
                    "measurement '{}' did not complete all {} sample frames before finishing",
                    self.name, self.options.sample_frames
                ),
            ));
        }
        let measurement = summarize_measurement(
            self.name,
            self.frame_times_ms,
            self.total_allocations,
            self.total_allocated_bytes,
            self.peak_rss_bytes,
            self.managed_allocated_bytes,
        );
        let budget_failure = self.budget.and_then(|budget| {
            budget.check(&measurement).err().map(|mut failure| {
                if self.source.is_some() {
                    failure.source = self.source;
                }
                failure
            })
        });
        Ok((measurement, budget_failure))
    }
}

pub(crate) fn summarize_measurement(
    name: String,
    mut frame_times_ms: Vec<f64>,
    total_allocations: u64,
    total_allocated_bytes: u64,
    peak_rss_bytes: u64,
    managed_allocated_bytes: Option<u64>,
) -> Measurement {
    let sample_frames = u32::try_from(frame_times_ms.len()).unwrap_or(u32::MAX);
    let divisor = u64::from(sample_frames.max(1));
    frame_times_ms.sort_by(f64::total_cmp);
    let (min_frame_ms, max_frame_ms, median_frame_ms, p95_frame_ms) = if frame_times_ms.is_empty() {
        (0.0, 0.0, 0.0, 0.0)
    } else {
        let len = frame_times_ms.len();
        let min = frame_times_ms[0];
        let max = frame_times_ms[len - 1];
        let median = if len % 2 == 1 {
            frame_times_ms[len / 2]
        } else {
            (frame_times_ms[len / 2 - 1] + frame_times_ms[len / 2]) / 2.0
        };
        let p95_index = ((0.95 * len as f64).ceil() as usize).saturating_sub(1).min(len - 1);
        let p95 = frame_times_ms[p95_index];
        (min, max, median, p95)
    };
    // Ceiling division prevents a stray allocation (< sample_frames) from
    // rounding down to 0 and slipping past a zero-allocation budget.
    Measurement {
        name,
        sample_frames,
        median_frame_ms,
        p95_frame_ms,
        min_frame_ms,
        max_frame_ms,
        allocations_per_frame: total_allocations.div_ceil(divisor),
        allocated_bytes_per_frame: total_allocated_bytes.div_ceil(divisor),
        peak_rss_bytes,
        managed_allocated_bytes_per_frame: managed_allocated_bytes.map(|bytes| bytes.div_ceil(divisor)),
    }
}

/// Parses Linux `/proc/self/status` peak resident memory (`VmHWM`, falling back
/// to `VmRSS`), returning bytes.
pub(crate) fn parse_proc_status_rss_bytes(status: &str) -> Option<u64> {
    let parse_kib = |prefix: &str| {
        status
            .lines()
            .find_map(|line| line.strip_prefix(prefix))
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|value| value.parse::<u64>().ok())
            .map(|kib| kib.saturating_mul(1024))
    };
    parse_kib("VmHWM:").or_else(|| parse_kib("VmRSS:"))
}

/// Reads process peak RSS in bytes once per measured window.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) fn read_peak_rss_bytes() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .as_deref()
        .and_then(parse_proc_status_rss_bytes)
        .unwrap_or(0)
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub(crate) fn read_peak_rss_bytes() -> u64 {
    const MACH_TASK_BASIC_INFO: u32 = 20;

    #[repr(C)]
    #[derive(Default)]
    struct TimeValue {
        seconds: i32,
        microseconds: i32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct MachTaskBasicInfo {
        virtual_size: u64,
        resident_size: u64,
        resident_size_max: u64,
        user_time: TimeValue,
        system_time: TimeValue,
        policy: i32,
        suspend_count: i32,
    }

    unsafe extern "C" {
        static mach_task_self_: u32;
        fn task_info(
            target_task: u32,
            flavor: u32,
            task_info_out: *mut MachTaskBasicInfo,
            task_info_out_cnt: *mut u32,
        ) -> i32;
    }

    let mut info = MachTaskBasicInfo::default();
    let mut count = (std::mem::size_of::<MachTaskBasicInfo>() / std::mem::size_of::<u32>()) as u32;
    // SAFETY: `mach_task_self_` names the current task, `info` is valid for
    // writes of `count` 32-bit words matching `MACH_TASK_BASIC_INFO`.
    let rc = unsafe { task_info(mach_task_self_, MACH_TASK_BASIC_INFO, &raw mut info, &raw mut count) };
    if rc == 0 {
        if info.resident_size_max > 0 {
            info.resident_size_max
        } else {
            info.resident_size
        }
    } else {
        0
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn read_peak_rss_bytes() -> u64 {
    #[repr(C)]
    #[derive(Default)]
    struct ProcessMemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }

    #[link(name = "kernel32")]
    #[allow(non_snake_case)]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn K32GetProcessMemoryInfo(
            process: *mut std::ffi::c_void,
            counters: *mut ProcessMemoryCounters,
            size: u32,
        ) -> i32;
    }

    let size = u32::try_from(std::mem::size_of::<ProcessMemoryCounters>()).unwrap_or(0);
    let mut counters = ProcessMemoryCounters {
        cb: size,
        ..ProcessMemoryCounters::default()
    };
    // SAFETY: `GetCurrentProcess` returns the pseudo-handle for this process
    // and `counters` is a writable record whose `cb` field names its byte size.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &raw mut counters, size) };
    if ok != 0 {
        let peak = counters.peak_working_set_size.max(counters.working_set_size);
        u64::try_from(peak).unwrap_or(u64::MAX)
    } else {
        0
    }
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios",
    target_os = "windows"
)))]
pub(crate) fn read_peak_rss_bytes() -> u64 {
    0
}

#[cfg(test)]
#[path = "tests/measure.rs"]
mod tests;
