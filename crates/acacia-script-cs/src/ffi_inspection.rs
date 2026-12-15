//! Inspection provider exposing managed FFI call counters (`acacia.scripting.ffi`).

use std::sync::Arc;

use acacia_app::App;
use acacia_ecs::{Resource, World};
use acacia_inspection::{InspectionProvider, InspectionRecord, summary_record};
use serde::{Deserialize, Serialize};

/// Canonical inspection domain name for managed C# FFI boundary metrics.
pub const FFI_INSPECTION_DOMAIN: &str = "acacia.scripting.ffi";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FfiCallModeInfo {
    Direct,
    SnapshotRead,
    CommandWrite,
    Query,
    EventBuffer,
    AuthoringOnly,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FfiCallMetricInfo {
    pub group: String,
    pub mode: FfiCallModeInfo,
    pub name: String,
    pub count: u64,
    pub total_us: f64,
    pub max_us: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FfiMetricsSnapshot {
    pub available: bool,
    pub enabled: bool,
    pub metrics: Vec<FfiCallMetricInfo>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum FfiMetricsQuery {
    #[default]
    CaptureDefault,
    Capture {
        #[serde(default)]
        reset: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum FfiMetricsCommand {
    SetEnabled { enabled: bool },
    Reset,
}

#[derive(Debug, thiserror::Error)]
pub enum FfiMetricsError {
    #[error("encode FFI metrics query: {0}")]
    EncodeQuery(#[source] serde_json::Error),
    #[error("encode FFI metrics command: {0}")]
    EncodeCommand(#[source] serde_json::Error),
    #[error("FFI metrics reply contained no records")]
    EmptyReply,
    #[error("decode FFI metrics snapshot: {0}")]
    DecodeSnapshot(#[source] serde_json::Error),
    #[error("invalid FFI metrics snapshot: {0}")]
    InvalidSnapshot(#[source] serde_json::Error),
    #[error("invalid FFI metrics snapshot length {length}")]
    InvalidSnapshotLength { length: i32 },
    #[error("FFI metrics snapshot length changed from {expected} to {actual}")]
    SnapshotLengthChanged { expected: i32, actual: i32 },
    #[error("SetFfiMetricsEnabled failed with status {status}")]
    SetEnabledFailed { status: i32 },
    #[error("ResetFfiMetrics failed with status {status}")]
    ResetFailed { status: i32 },
    #[cfg(all(feature = "dotnet", not(target_arch = "wasm32")))]
    #[error("resolve FFI metrics {hook}: {source}")]
    ResolveHook {
        hook: &'static str,
        #[source]
        source: crate::hosting::runtime::ScriptingError,
    },
}

/// Backend hooks reading/toggling managed `FfiCallProfiler` state from the active scripting runtime.
pub trait FfiMetricsBackend: Send + Sync {
    fn capture(&self, reset: bool) -> Result<FfiMetricsSnapshot, FfiMetricsError>;
    fn set_enabled(&self, enabled: bool) -> Result<(), FfiMetricsError>;
    fn reset(&self) -> Result<(), FfiMetricsError>;
}

/// ECS resource installed by the C# runtime when FFI metric inspection hooks are resolved.
#[derive(Clone)]
pub struct FfiMetricsHooks(Arc<dyn FfiMetricsBackend>);

impl Resource for FfiMetricsHooks {}

impl FfiMetricsHooks {
    pub fn new(backend: impl FfiMetricsBackend + 'static) -> Self {
        Self(Arc::new(backend))
    }

    pub fn capture(&self, reset: bool) -> Result<FfiMetricsSnapshot, FfiMetricsError> {
        self.0.capture(reset)
    }

    pub fn set_enabled(&self, enabled: bool) -> Result<(), FfiMetricsError> {
        self.0.set_enabled(enabled)
    }

    pub fn reset(&self) -> Result<(), FfiMetricsError> {
        self.0.reset()
    }
}

pub fn encode_query(query: &FfiMetricsQuery) -> Result<Vec<u8>, FfiMetricsError> {
    serde_json::to_vec(query).map_err(FfiMetricsError::EncodeQuery)
}

pub fn encode_command(command: &FfiMetricsCommand) -> Result<Vec<u8>, FfiMetricsError> {
    serde_json::to_vec(command).map_err(FfiMetricsError::EncodeCommand)
}

pub fn decode_snapshot(records: &[InspectionRecord]) -> Result<FfiMetricsSnapshot, FfiMetricsError> {
    let record = records.first().ok_or(FfiMetricsError::EmptyReply)?;
    serde_json::from_slice(&record.payload).map_err(FfiMetricsError::DecodeSnapshot)
}

/// Inspection provider exposing `"acacia.scripting.ffi"` over the inspection transport.
pub struct FfiMetricsInspectionProvider;

impl InspectionProvider for FfiMetricsInspectionProvider {
    fn domain(&self) -> &str {
        FFI_INSPECTION_DOMAIN
    }

    fn prepare(&self, _app: &mut App) {}

    fn capture(
        &self,
        world: &World,
        query: &[u8],
    ) -> Result<Vec<InspectionRecord>, acacia_inspection::InspectionProviderError> {
        use acacia_inspection::InspectionProviderError;
        let reset = if query.is_empty() {
            false
        } else {
            match serde_json::from_slice::<FfiMetricsQuery>(query)
                .map_err(|error| InspectionProviderError::InvalidQuery(format!("FFI metrics query: {error}")))?
            {
                FfiMetricsQuery::CaptureDefault => false,
                FfiMetricsQuery::Capture { reset } => reset,
            }
        };
        let snapshot = match world.get_resource::<FfiMetricsHooks>() {
            Some(hooks) => hooks
                .capture(reset)
                .map_err(|error| InspectionProviderError::Failed(error.to_string()))?,
            None => FfiMetricsSnapshot::default(),
        };
        encode_snapshot_records(&snapshot)
    }

    fn command(
        &self,
        world: &mut World,
        command: &[u8],
    ) -> Result<Vec<InspectionRecord>, acacia_inspection::InspectionProviderError> {
        use acacia_inspection::InspectionProviderError;
        let command = serde_json::from_slice::<FfiMetricsCommand>(command)
            .map_err(|error| InspectionProviderError::InvalidCommand(format!("FFI metrics command: {error}")))?;
        let hooks = world.get_resource::<FfiMetricsHooks>().ok_or_else(|| {
            InspectionProviderError::MissingState("managed FFI metrics are not active in this runtime".to_string())
        })?;
        match command {
            FfiMetricsCommand::SetEnabled { enabled } => hooks
                .set_enabled(enabled)
                .map_err(|error| InspectionProviderError::Failed(error.to_string()))?,
            FfiMetricsCommand::Reset => hooks
                .reset()
                .map_err(|error| InspectionProviderError::Failed(error.to_string()))?,
        }
        let snapshot = hooks
            .capture(false)
            .map_err(|error| InspectionProviderError::Failed(error.to_string()))?;
        encode_snapshot_records(&snapshot)
    }
}

fn encode_snapshot_records(
    snapshot: &FfiMetricsSnapshot,
) -> Result<Vec<InspectionRecord>, acacia_inspection::InspectionProviderError> {
    let payload = serde_json::to_vec(snapshot).map_err(|error| {
        acacia_inspection::InspectionProviderError::Failed(format!("encode FFI metrics snapshot: {error}"))
    })?;
    Ok(vec![summary_record(payload)])
}

/// Constructs a boxed [`FfiMetricsInspectionProvider`].
pub fn ffi_metrics_inspection_provider() -> Box<dyn InspectionProvider> {
    Box::new(FfiMetricsInspectionProvider)
}

#[cfg(test)]
#[path = "tests/ffi_inspection.rs"]
mod tests;
