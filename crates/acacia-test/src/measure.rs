use serde::{Deserialize, Serialize};

use crate::{FailureKind, SourceLocation, TestFailure, allocator::Heap};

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
#[non_exhaustive]
pub struct MeasureOptions {
    pub warmup_frames: u32,
    pub sample_frames: u32,
}

impl MeasureOptions {
    /// Replaces [`Self::warmup_frames`].
    pub fn with_warmup_frames(mut self, warmup_frames: u32) -> Self {
        self.warmup_frames = warmup_frames;
        self
    }

    /// Replaces [`Self::sample_frames`].
    pub fn with_sample_frames(mut self, sample_frames: u32) -> Self {
        self.sample_frames = sample_frames;
        self
    }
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
#[non_exhaustive]
pub struct MeasureBudget {
    pub max_median_frame_ms: Option<f64>,
    pub max_p95_frame_ms: Option<f64>,
    pub max_allocations_per_frame: Option<u64>,
    pub max_allocated_bytes_per_frame: Option<u64>,
    /// Maximum allowed growth of the process peak RSS high-water mark across
    /// the measurement window, in bytes. Because this tracks the process
    /// high-water mark, a window whose memory stays below an earlier peak
    /// reports `0`.
    pub max_peak_rss_growth_bytes: Option<u64>,
    pub max_managed_allocated_bytes_per_frame: Option<u64>,
}

impl MeasureBudget {
    /// Replaces [`Self::max_median_frame_ms`].
    pub fn with_max_median_frame_ms(mut self, max_median_frame_ms: f64) -> Self {
        self.max_median_frame_ms = Some(max_median_frame_ms);
        self
    }

    /// Replaces [`Self::max_p95_frame_ms`].
    pub fn with_max_p95_frame_ms(mut self, max_p95_frame_ms: f64) -> Self {
        self.max_p95_frame_ms = Some(max_p95_frame_ms);
        self
    }

    /// Replaces [`Self::max_allocations_per_frame`].
    pub fn with_max_allocations_per_frame(mut self, max_allocations_per_frame: u64) -> Self {
        self.max_allocations_per_frame = Some(max_allocations_per_frame);
        self
    }

    /// Replaces [`Self::max_allocated_bytes_per_frame`].
    pub fn with_max_allocated_bytes_per_frame(mut self, max_allocated_bytes_per_frame: u64) -> Self {
        self.max_allocated_bytes_per_frame = Some(max_allocated_bytes_per_frame);
        self
    }

    /// Replaces [`Self::max_peak_rss_growth_bytes`].
    pub fn with_max_peak_rss_growth_bytes(mut self, max_peak_rss_growth_bytes: u64) -> Self {
        self.max_peak_rss_growth_bytes = Some(max_peak_rss_growth_bytes);
        self
    }

    /// Replaces [`Self::max_managed_allocated_bytes_per_frame`].
    pub fn with_max_managed_allocated_bytes_per_frame(mut self, max_managed_allocated_bytes_per_frame: u64) -> Self {
        self.max_managed_allocated_bytes_per_frame = Some(max_managed_allocated_bytes_per_frame);
        self
    }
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
        if let Some(limit) = self.max_allocations_per_frame {
            match measurement.allocations_per_frame {
                None => {
                    let reason = unmeasured_native_allocations_reason();
                    return Err(unmeasured_budget_failure(
                        name,
                        "max_allocations_per_frame",
                        limit,
                        "allocations/frame",
                        frames,
                        &reason,
                    ));
                }
                Some(measured) if measured > limit => {
                    return Err(budget_failure_u64(
                        name,
                        "max_allocations_per_frame",
                        measured,
                        limit,
                        "allocations/frame",
                        frames,
                    ));
                }
                Some(_) => {}
            }
        }
        if let Some(limit) = self.max_allocated_bytes_per_frame {
            match measurement.allocated_bytes_per_frame {
                None => {
                    let reason = unmeasured_native_allocations_reason();
                    return Err(unmeasured_budget_failure(
                        name,
                        "max_allocated_bytes_per_frame",
                        limit,
                        "bytes/frame",
                        frames,
                        &reason,
                    ));
                }
                Some(measured) if measured > limit => {
                    return Err(budget_failure_u64(
                        name,
                        "max_allocated_bytes_per_frame",
                        measured,
                        limit,
                        "bytes/frame",
                        frames,
                    ));
                }
                Some(_) => {}
            }
        }
        if let Some(limit) = self.max_peak_rss_growth_bytes {
            match measurement.peak_rss_growth_bytes {
                None => {
                    return Err(unmeasured_budget_failure(
                        name,
                        "max_peak_rss_growth_bytes",
                        limit,
                        "bytes",
                        frames,
                        "peak RSS growth was not measured on this platform",
                    ));
                }
                Some(measured) if measured > limit => {
                    return Err(budget_failure_u64(
                        name,
                        "max_peak_rss_growth_bytes",
                        measured,
                        limit,
                        "bytes",
                        frames,
                    ));
                }
                Some(_) => {}
            }
        }
        if let Some(limit) = self.max_managed_allocated_bytes_per_frame {
            match measurement.managed_allocated_bytes_per_frame {
                None => {
                    return Err(unmeasured_budget_failure(
                        name,
                        "max_managed_allocated_bytes_per_frame",
                        limit,
                        "bytes/frame",
                        frames,
                        "managed allocations were not measured",
                    ));
                }
                Some(measured) if measured > limit => {
                    return Err(budget_failure_u64(
                        name,
                        "max_managed_allocated_bytes_per_frame",
                        measured,
                        limit,
                        "bytes/frame",
                        frames,
                    ));
                }
                Some(_) => {}
            }
        }
        Ok(())
    }
}

fn unmeasured_native_allocations_reason() -> String {
    match crate::allocator::ProcessCountingAllocator::omission_reason() {
        Some(reason) => {
            format!("native allocations were not measured (ProcessCountingAllocator was omitted: {reason})")
        }
        None => "native allocations were not measured (no ProcessCountingAllocator installed)".to_owned(),
    }
}

#[track_caller]
fn unmeasured_budget_failure(
    name: &str,
    metric: &str,
    limit: u64,
    unit: &str,
    frames: u32,
    reason: &str,
) -> TestFailure {
    let mut failure = TestFailure::assertion(format!(
        "measurement '{name}' cannot check {metric} (limit {limit} {unit} over {frames} frames): {reason}"
    ));
    failure.expected = Some(Box::new(serde_json::json!(limit)));
    failure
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
#[non_exhaustive]
pub struct Measurement {
    pub name: String,
    pub sample_frames: u32,
    pub median_frame_ms: f64,
    pub p95_frame_ms: f64,
    pub min_frame_ms: f64,
    pub max_frame_ms: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allocations_per_frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allocated_bytes_per_frame: Option<u64>,
    /// Growth of the process peak RSS high-water mark across the measurement
    /// window, in bytes. A window whose memory stays below an earlier peak
    /// reports `0`; `None` when peak RSS cannot be read on this platform.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peak_rss_growth_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub managed_allocated_bytes_per_frame: Option<u64>,
}

/// Host-side sampler for one measurement window. Warm-up frames are skipped
/// completely; sample frames record duration and native allocation deltas;
/// peak RSS high-water mark is sampled at window start (after warm-up) and
/// window end so warm-up, loading, and earlier tests do not leak into growth.
pub struct MeasurementWindow {
    name: String,
    options: MeasureOptions,
    budget: Option<MeasureBudget>,
    source: Option<SourceLocation>,
    warmup_remaining: u32,
    frame_times_ms: Vec<f64>,
    allocations_measured: bool,
    total_allocations: u64,
    total_allocated_bytes: u64,
    rss_start_recorded: bool,
    start_peak_rss_bytes: Option<u64>,
    peak_rss_growth_bytes: Option<u64>,
    managed_allocated_bytes: Option<u64>,
}

impl MeasurementWindow {
    pub fn new(
        name: String,
        options: MeasureOptions,
        budget: Option<MeasureBudget>,
        source: Option<SourceLocation>,
        allocations_measured: bool,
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
            allocations_measured,
            total_allocations: 0,
            total_allocated_bytes: 0,
            rss_start_recorded: false,
            start_peak_rss_bytes: None,
            peak_rss_growth_bytes: None,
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

    /// Captures the process peak RSS mark once before the first measured frame
    /// (after warm-up completes) so growth across the window excludes warm-up,
    /// loading, and earlier tests.
    pub fn record_window_start_rss(&mut self, read_peak_rss: impl FnOnce() -> Option<u64>) {
        if self.warmup_remaining == 0 && self.frame_times_ms.is_empty() && !self.rss_start_recorded {
            self.start_peak_rss_bytes = read_peak_rss();
            self.rss_start_recorded = true;
        }
    }

    pub fn record_sample_frame(
        &mut self,
        elapsed_ms: f64,
        before: Heap,
        after: Heap,
        read_peak_rss: impl FnOnce() -> Option<u64>,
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
        if self.allocations_measured {
            self.total_allocations = self
                .total_allocations
                .saturating_add(after.allocations.saturating_sub(before.allocations));
            self.total_allocated_bytes = self
                .total_allocated_bytes
                .saturating_add(after.allocated_bytes.saturating_sub(before.allocated_bytes));
        }
        if self.is_complete() {
            let end_rss = read_peak_rss();
            self.peak_rss_growth_bytes = self
                .start_peak_rss_bytes
                .zip(end_rss)
                .map(|(start, end)| end.saturating_sub(start));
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
            self.allocations_measured
                .then_some((self.total_allocations, self.total_allocated_bytes)),
            self.peak_rss_growth_bytes,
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
    native_allocations: Option<(u64, u64)>,
    peak_rss_growth_bytes: Option<u64>,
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
        allocations_per_frame: native_allocations.map(|(count, _)| count.div_ceil(divisor)),
        allocated_bytes_per_frame: native_allocations.map(|(_, bytes)| bytes.div_ceil(divisor)),
        peak_rss_growth_bytes,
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

/// Reads process peak RSS high-water mark in bytes.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) fn read_peak_rss_bytes() -> Option<u64> {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .as_deref()
        .and_then(parse_proc_status_rss_bytes)
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub(crate) fn read_peak_rss_bytes() -> Option<u64> {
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
        let peak = if info.resident_size_max > 0 {
            info.resident_size_max
        } else {
            info.resident_size
        };
        (peak > 0).then_some(peak)
    } else {
        None
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn read_peak_rss_bytes() -> Option<u64> {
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
        (peak > 0).then(|| u64::try_from(peak).unwrap_or(u64::MAX))
    } else {
        None
    }
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios",
    target_os = "windows"
)))]
pub(crate) fn read_peak_rss_bytes() -> Option<u64> {
    None
}

#[cfg(test)]
#[path = "tests/measure.rs"]
mod tests;
