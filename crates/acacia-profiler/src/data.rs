use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Serialize a `Duration` as microseconds (f64) for JSON compatibility.
mod duration_us_serde {
    use std::time::Duration;

    use serde::{self, Deserialize, Deserializer, Serializer};

    pub fn serialize<S>(duration: &Duration, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_f64(duration.as_secs_f64() * 1_000_000.0)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Duration, D::Error>
    where
        D: Deserializer<'de>,
    {
        let us = f64::deserialize(deserializer)?;
        Ok(Duration::from_secs_f64(us / 1_000_000.0))
    }
}

/// Timing data for all phases in a single frame.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PhaseTimings {
    #[serde(rename = "earlyUpdateUs", with = "duration_us_serde")]
    pub early_update: Duration,
    #[serde(rename = "fixedUpdateUs", with = "duration_us_serde")]
    pub fixed_update: Duration,
    #[serde(rename = "updateUs", with = "duration_us_serde")]
    pub update: Duration,
    #[serde(rename = "lateUpdateUs", with = "duration_us_serde")]
    pub late_update: Duration,
    #[serde(rename = "preRenderUs", with = "duration_us_serde")]
    pub pre_render: Duration,
    #[serde(rename = "renderUs", with = "duration_us_serde")]
    pub render: Duration,
    #[serde(rename = "postRenderUs", with = "duration_us_serde")]
    pub post_render: Duration,
    /// Number of fixed-update iterations that ran this frame.
    #[serde(default, rename = "fixedUpdateIterations")]
    pub fixed_update_iterations: u32,
}

impl PhaseTimings {
    /// Total time across all phases in microseconds.
    pub fn total_us(&self) -> f64 {
        self.total().as_secs_f64() * 1_000_000.0
    }

    /// Total time across all phases.
    pub fn total(&self) -> Duration {
        self.early_update
            + self.fixed_update
            + self.update
            + self.late_update
            + self.pre_render
            + self.render
            + self.post_render
    }

    /// Iterate over (phase_name, duration_us) pairs.
    pub fn iter(&self) -> impl Iterator<Item = (&'static str, f64)> {
        [
            ("EarlyUpdate", self.early_update.as_secs_f64() * 1_000_000.0),
            ("FixedUpdate", self.fixed_update.as_secs_f64() * 1_000_000.0),
            ("Update", self.update.as_secs_f64() * 1_000_000.0),
            ("LateUpdate", self.late_update.as_secs_f64() * 1_000_000.0),
            ("PreRender", self.pre_render.as_secs_f64() * 1_000_000.0),
            ("Render", self.render.as_secs_f64() * 1_000_000.0),
            ("PostRender", self.post_render.as_secs_f64() * 1_000_000.0),
        ]
        .into_iter()
    }
}

/// Timing for a single ECS system within a phase.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemTiming {
    pub name: String,
    pub phase: String,
    pub duration_us: f64,
    /// Index of the thread this system ran on.
    #[serde(default)]
    pub thread_index: usize,
}

/// A custom profiling span (from `scope!()` macro or `begin()`/`end()`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpanRecord {
    pub name: String,
    pub start_us: f64,
    pub duration_us: f64,
    pub depth: u32,
    pub thread_id: u64,
}

/// GPU render pass timing from timestamp queries.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuPassTiming {
    pub name: String,
    pub duration_us: f64,
}

/// GPU pipeline statistics for a single render pass.
#[cfg(feature = "profiler-gpu")]
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineStatistics {
    pub vertex_shader_invocations: u64,
    pub fragment_shader_invocations: u64,
    pub compute_shader_invocations: u64,
}

/// A pending GPU frame whose timestamp results have not yet been read back.
#[cfg(feature = "profiler-gpu")]
#[derive(Debug, Clone)]
pub struct PendingGpuFrame {
    pub frame_number: u64,
    pub query_count: u32,
    pub labels: Vec<String>,
}

/// GPU timestamp query pool state. Manages the write-resolve-readback cycle
/// for GPU profiling. The actual wgpu objects are created externally in
/// `acacia-gpu`; this struct tracks the bookkeeping.
#[cfg(feature = "profiler-gpu")]
#[derive(Debug)]
pub struct GpuTimestampState {
    pub capacity: u32,
    pub next_index: u32,
    pub pending_frames: std::collections::VecDeque<PendingGpuFrame>,
    pub timestamp_period_ns: f32,
}

#[cfg(feature = "profiler-gpu")]
impl GpuTimestampState {
    pub fn new(capacity: u32, timestamp_period_ns: f32) -> Self {
        Self {
            capacity,
            next_index: 0,
            pending_frames: std::collections::VecDeque::new(),
            timestamp_period_ns,
        }
    }

    /// Reserve a timestamp pair for a named pass. Returns the query index,
    /// or `None` if the pool is full.
    pub fn begin_pass(&mut self, label: &str) -> Option<u32> {
        if self.next_index >= self.capacity {
            return None;
        }
        let index = self.next_index;
        self.next_index += 1;

        if let Some(pending) = self.pending_frames.back_mut() {
            pending.query_count += 1;
            pending.labels.push(label.to_string());
        }
        Some(index)
    }

    /// Start a new frame. Call at the beginning of each frame before any passes.
    pub fn begin_frame(&mut self, frame_number: u64) {
        self.next_index = 0;
        self.pending_frames.push_back(PendingGpuFrame {
            frame_number,
            query_count: 0,
            labels: Vec::new(),
        });
    }

    /// Convert raw timestamp ticks to microseconds.
    pub fn ticks_to_us(&self, ticks: u64) -> f64 {
        ticks as f64 * self.timestamp_period_ns as f64 / 1000.0
    }

    /// Resolve a completed frame's timestamps into `GpuPassTiming` records.
    /// `raw_timestamps` should contain pairs of (begin, end) timestamps.
    pub fn resolve_frame(&mut self, raw_timestamps: &[u64]) -> Vec<GpuPassTiming> {
        let pending = match self.pending_frames.pop_front() {
            Some(p) => p,
            None => return Vec::new(),
        };

        let mut results = Vec::with_capacity(pending.labels.len());
        for (i, label) in pending.labels.iter().enumerate() {
            let begin_idx = i * 2;
            let end_idx = begin_idx + 1;
            if end_idx < raw_timestamps.len() {
                let ticks = raw_timestamps[end_idx].saturating_sub(raw_timestamps[begin_idx]);
                results.push(GpuPassTiming {
                    name: label.clone(),
                    duration_us: self.ticks_to_us(ticks),
                });
            }
        }
        results
    }
}

/// Complete profiling data for a single frame.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameRecord {
    pub frame_number: u64,
    pub total_us: f64,
    pub phases: PhaseTimings,
    pub systems: Vec<SystemTiming>,
    pub spans: Vec<SpanRecord>,
    pub gpu_passes: Vec<GpuPassTiming>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Helper: create a Duration from microseconds.
    fn dur_us(us: f64) -> Duration {
        Duration::from_secs_f64(us / 1_000_000.0)
    }

    #[test]
    fn phase_timings_total() {
        let t = PhaseTimings {
            early_update: dur_us(100.0),
            fixed_update: dur_us(200.0),
            update: dur_us(300.0),
            late_update: dur_us(400.0),
            pre_render: dur_us(500.0),
            render: dur_us(600.0),
            post_render: dur_us(700.0),
            fixed_update_iterations: 0,
        };
        assert!((t.total_us() - 2800.0).abs() < 1.0);
    }

    #[test]
    fn phase_timings_iter() {
        let t = PhaseTimings {
            early_update: dur_us(1.0),
            fixed_update: dur_us(2.0),
            update: dur_us(3.0),
            late_update: dur_us(4.0),
            pre_render: dur_us(5.0),
            render: dur_us(6.0),
            post_render: dur_us(7.0),
            fixed_update_iterations: 0,
        };
        let pairs: Vec<_> = t.iter().collect();
        assert_eq!(pairs.len(), 7);
        assert_eq!(pairs[0].0, "EarlyUpdate");
        assert!((pairs[0].1 - 1.0).abs() < 0.01);
        assert_eq!(pairs[6].0, "PostRender");
        assert!((pairs[6].1 - 7.0).abs() < 0.01);
    }

    #[test]
    fn fixed_update_iterations_default() {
        let t = PhaseTimings::default();
        assert_eq!(t.fixed_update_iterations, 0);
    }

    #[test]
    fn system_timing_thread_index_default() {
        let s = SystemTiming {
            name: "test".to_string(),
            phase: "Update".to_string(),
            duration_us: 100.0,
            thread_index: 0,
        };
        assert_eq!(s.thread_index, 0);
    }

    #[test]
    fn frame_record_serialization() {
        let record = FrameRecord {
            frame_number: 42,
            total_us: 16666.0,
            phases: PhaseTimings::default(),
            systems: vec![SystemTiming {
                name: "movement".to_string(),
                phase: "Update".to_string(),
                duration_us: 150.0,
                thread_index: 0,
            }],
            spans: vec![],
            gpu_passes: vec![],
        };
        let json = serde_json::to_string(&record).unwrap();
        let deserialized: FrameRecord = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.frame_number, 42);
        assert_eq!(deserialized.systems.len(), 1);
    }
}
