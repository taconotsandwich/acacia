pub mod config;
pub mod data;
pub mod scope;
pub mod snapshot;
pub mod state;
pub mod trace_export;

#[cfg(feature = "profiler-tracy")]
pub mod tracy;

#[cfg(feature = "tracing-layer")]
pub mod tracing_layer;

pub use config::{DetailLevel, ProfilerConfig};
pub use data::{FrameRecord, GpuPassTiming, PhaseTimings, SpanRecord, SystemTiming};
#[cfg(feature = "profiler-gpu")]
pub use data::{GpuTimestampState, PendingGpuFrame, PipelineStatistics};
pub use scope::{begin, end, take_spans, ScopeGuard};
pub use snapshot::{FrameDetail, FrameSummary, ProfilerSnapshot};
pub use state::{FrameCollector, ProfilerState};

#[cfg(feature = "tracing-layer")]
pub use tracing_layer::ProfilerTracingLayer;
