use std::sync::Mutex;

use acacia_inspection::{InspectionRegistry, InspectionRequest, PlaySessionId};

use super::*;

struct MockBackend {
    enabled: Mutex<bool>,
    metrics: Mutex<Vec<FfiCallMetricInfo>>,
}

impl FfiMetricsBackend for MockBackend {
    fn capture(&self, reset: bool) -> Result<FfiMetricsSnapshot, FfiMetricsError> {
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

    fn set_enabled(&self, enabled: bool) -> Result<(), FfiMetricsError> {
        *self.enabled.lock().unwrap() = enabled;
        Ok(())
    }

    fn reset(&self) -> Result<(), FfiMetricsError> {
        self.metrics.lock().unwrap().clear();
        Ok(())
    }
}

#[test]
fn scripting_plugin_registers_and_controls_ffi_metrics_provider() {
    let mut app = App::new();
    app.add_plugin(crate::ScriptingPlugin);
    let registry = InspectionRegistry::from_world(&app.world);
    assert!(registry.domains().contains(&FFI_INSPECTION_DOMAIN));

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
