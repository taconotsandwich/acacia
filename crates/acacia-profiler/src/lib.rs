#![forbid(unsafe_code)]

pub mod config;
pub mod data;
pub mod scope;
pub mod snapshot;
pub mod state;
pub mod trace_export;

#[cfg(feature = "profiler-gpu")]
pub mod gpu;

#[cfg(feature = "profiler-tracy")]
pub mod tracy;

#[cfg(feature = "profiler-tracy-gpu")]
pub mod tracy_gpu;

#[cfg(feature = "tracing-layer")]
pub mod tracing_layer;

pub use config::{DetailLevel, ProfilerConfig};
#[cfg(feature = "profiler-gpu")]
pub use data::PipelineStatistics;
pub use data::{FrameRecord, GpuPassTiming, PhaseTimings, SpanRecord, SystemTiming};
#[cfg(feature = "profiler-gpu")]
pub use gpu::GpuFrameTimings;
pub use scope::{ScopeGuard, begin, end, take_spans};
pub use snapshot::{FrameDetail, FrameSummary, ProfilerSnapshot};
pub use state::{FrameCollector, ProfilerState};

#[cfg(feature = "tracing-layer")]
pub use tracing_layer::ProfilerTracingLayer;
