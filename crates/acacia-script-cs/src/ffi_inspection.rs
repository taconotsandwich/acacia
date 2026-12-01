//! Inspection provider exposing managed FFI call counters (`acacia.scripting.ffi`).

use std::sync::Arc;

use acacia_app::App;
use acacia_ecs::{Resource, World};
use acacia_inspection::{InspectionProvider, InspectionProviderFactory, InspectionRecord, summary_record};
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

/// Backend hooks reading/toggling managed `FfiCallProfiler` state from the active scripting runtime.
pub trait FfiMetricsBackend: Send + Sync {
    fn capture(&self, reset: bool) -> Result<FfiMetricsSnapshot, String>;
    fn set_enabled(&self, enabled: bool) -> Result<(), String>;
    fn reset(&self) -> Result<(), String>;
}

/// ECS resource installed by the C# runtime when FFI metric inspection hooks are resolved.
#[derive(Clone)]
pub struct FfiMetricsHooks(Arc<dyn FfiMetricsBackend>);

impl Resource for FfiMetricsHooks {}

impl FfiMetricsHooks {
    pub fn new(backend: impl FfiMetricsBackend + 'static) -> Self {
        Self(Arc::new(backend))
    }

    pub fn capture(&self, reset: bool) -> Result<FfiMetricsSnapshot, String> {
        self.0.capture(reset)
    }

    pub fn set_enabled(&self, enabled: bool) -> Result<(), String> {
        self.0.set_enabled(enabled)
    }

    pub fn reset(&self) -> Result<(), String> {
        self.0.reset()
    }
}

pub fn encode_query(query: &FfiMetricsQuery) -> Result<Vec<u8>, String> {
    serde_json::to_vec(query).map_err(|error| format!("encode FFI metrics query: {error}"))
}

pub fn encode_command(command: &FfiMetricsCommand) -> Result<Vec<u8>, String> {
    serde_json::to_vec(command).map_err(|error| format!("encode FFI metrics command: {error}"))
}

pub fn decode_snapshot(records: &[InspectionRecord]) -> Result<FfiMetricsSnapshot, String> {
    let record = records
        .first()
        .ok_or_else(|| "FFI metrics reply contained no records".to_string())?;
    serde_json::from_slice(&record.payload).map_err(|error| format!("decode FFI metrics snapshot: {error}"))
}

/// Inspection provider exposing `"acacia.scripting.ffi"` over the inspection transport.
pub struct FfiMetricsInspectionProvider;

impl InspectionProvider for FfiMetricsInspectionProvider {
    fn domain(&self) -> &str {
        FFI_INSPECTION_DOMAIN
    }

    fn prepare(&self, _app: &mut App) {}

    fn capture(&self, world: &World, query: &[u8]) -> Result<Vec<InspectionRecord>, String> {
        let reset = if query.is_empty() {
            false
        } else {
            match serde_json::from_slice::<FfiMetricsQuery>(query)
                .map_err(|error| format!("invalid FFI metrics query: {error}"))?
            {
                FfiMetricsQuery::CaptureDefault => false,
                FfiMetricsQuery::Capture { reset } => reset,
            }
        };
        let snapshot = match world.get_resource::<FfiMetricsHooks>() {
            Some(hooks) => hooks.capture(reset)?,
            None => FfiMetricsSnapshot::default(),
        };
        encode_snapshot_records(&snapshot)
    }

    fn command(&self, world: &mut World, command: &[u8]) -> Result<Vec<InspectionRecord>, String> {
        let command = serde_json::from_slice::<FfiMetricsCommand>(command)
            .map_err(|error| format!("invalid FFI metrics command: {error}"))?;
        let hooks = world
            .get_resource::<FfiMetricsHooks>()
            .ok_or_else(|| "managed FFI metrics are not active in this runtime".to_string())?;
        match command {
            FfiMetricsCommand::SetEnabled { enabled } => hooks.set_enabled(enabled)?,
            FfiMetricsCommand::Reset => hooks.reset()?,
        }
        let snapshot = hooks.capture(false)?;
        encode_snapshot_records(&snapshot)
    }
}

fn encode_snapshot_records(snapshot: &FfiMetricsSnapshot) -> Result<Vec<InspectionRecord>, String> {
    let payload = serde_json::to_vec(snapshot).map_err(|error| format!("encode FFI metrics snapshot: {error}"))?;
    Ok(vec![summary_record(payload)])
}

const LINKED_PROVIDER: fn() -> Box<dyn InspectionProvider> = || Box::new(FfiMetricsInspectionProvider);

#[acacia_inspection::linkme::distributed_slice(acacia_inspection::LINKED_INSPECTION_PROVIDERS)]
#[linkme(crate = acacia_inspection::linkme)]
static LINKED_FFI_METRICS_PROVIDER: InspectionProviderFactory = InspectionProviderFactory(LINKED_PROVIDER);

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use acacia_inspection::{InspectionRegistry, InspectionRequest, PlaySessionId};

    use super::*;

    struct MockBackend {
        enabled: Mutex<bool>,
        metrics: Mutex<Vec<FfiCallMetricInfo>>,
    }

    impl FfiMetricsBackend for MockBackend {
        fn capture(&self, reset: bool) -> Result<FfiMetricsSnapshot, String> {
            let enabled = *self.enabled.lock().unwrap();
            let mut metrics = self.metrics.lock().unwrap();
            let captured = metrics.clone();
            if reset {
                metrics.clear();
            }
            Ok(FfiMetricsSnapshot {
                available: true,
                enabled,
                metrics: captured,
            })
        }

        fn set_enabled(&self, enabled: bool) -> Result<(), String> {
            *self.enabled.lock().unwrap() = enabled;
            Ok(())
        }

        fn reset(&self) -> Result<(), String> {
            self.metrics.lock().unwrap().clear();
            Ok(())
        }
    }

    #[test]
    fn linked_registry_discovers_and_controls_ffi_metrics_provider() {
        let registry = InspectionRegistry::from_linked();
        assert!(registry.domains().contains(&FFI_INSPECTION_DOMAIN));

        let mut app = App::new();
        registry.prepare(&mut app);
        let session = PlaySessionId::fresh();

        let empty = registry
            .answer_capture(
                Some(session),
                1,
                InspectionRequest {
                    session,
                    domain: FFI_INSPECTION_DOMAIN.to_owned(),
                    query: Vec::new(),
                },
                &app.world,
            )
            .unwrap();
        assert!(!decode_snapshot(&empty.records).unwrap().available);

        app.world.insert_resource(FfiMetricsHooks::new(MockBackend {
            enabled: Mutex::new(false),
            metrics: Mutex::new(vec![FfiCallMetricInfo {
                group: "ecs".to_owned(),
                mode: FfiCallModeInfo::SnapshotRead,
                name: "acacia_get_pos".to_owned(),
                count: 4,
                total_us: 12.5,
                max_us: 4.0,
            }]),
        }));

        let toggled = registry
            .answer_command(
                Some(session),
                2,
                InspectionRequest {
                    session,
                    domain: FFI_INSPECTION_DOMAIN.to_owned(),
                    query: encode_command(&FfiMetricsCommand::SetEnabled { enabled: true }).unwrap(),
                },
                &mut app.world,
            )
            .unwrap();
        let snap = decode_snapshot(&toggled.records).unwrap();
        assert!(snap.available);
        assert!(snap.enabled);
        assert_eq!(snap.metrics.len(), 1);

        let cleared = registry
            .answer_capture(
                Some(session),
                3,
                InspectionRequest {
                    session,
                    domain: FFI_INSPECTION_DOMAIN.to_owned(),
                    query: encode_query(&FfiMetricsQuery::Capture { reset: true }).unwrap(),
                },
                &app.world,
            )
            .unwrap();
        assert_eq!(decode_snapshot(&cleared.records).unwrap().metrics.len(), 1);

        let after = registry
            .answer_capture(
                Some(session),
                4,
                InspectionRequest {
                    session,
                    domain: FFI_INSPECTION_DOMAIN.to_owned(),
                    query: Vec::new(),
                },
                &app.world,
            )
            .unwrap();
        assert!(decode_snapshot(&after.records).unwrap().metrics.is_empty());
    }
}
