#![forbid(unsafe_code)]

pub mod config;
pub mod data;
pub mod scope;
pub mod snapshot;
pub mod state;
#[cfg(feature = "export")]
pub mod trace_export;

#[cfg(feature = "profiler-gpu")]
pub mod gpu;

#[cfg(feature = "profiler-tracy")]
pub mod tracy;

#[cfg(feature = "profiler-tracy-gpu")]
pub mod tracy_gpu;

#[cfg(feature = "tracing-layer")]
pub mod tracing_layer;

pub use config::{ProfilerConfig, ProfilerDetailLevel, ProfilerTarget};
pub use data::{CounterRecord, GaugeRecord, GpuPassTiming, PhaseTimings, ProfilerFrame, SpanRecord, SystemTiming};
#[cfg(feature = "profiler-gpu")]
pub use gpu::GpuFrameTimings;
pub use scope::{ScopeGuard, begin, begin_static, counter, counter_static, end, gauge, gauge_static, take_spans};
pub use snapshot::{ProfilerFrameRange, ProfilerFrameSummary, ProfilerSnapshot};
pub use state::{FrameCollector, ProfilerState};

#[cfg(feature = "tracing-layer")]
pub use tracing_layer::ProfilerTracingLayer;

pub mod script;
