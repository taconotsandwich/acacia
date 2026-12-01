use super::*;
use acacia_rhi::{
    AddressSpace, BackendId, DeviceClass, Fact, GraphicsCapabilities, GraphicsFeatures, GraphicsLimits, PowerClass,
};

use crate::SelectionOutcome;

fn adapter() -> AdapterInfo {
    AdapterInfo {
        backend: BackendId::METAL,
        backend_adapter_index: 3,
        name: "External Unified GPU".to_string(),
        vendor_id: Some(0x1234),
        device_id: Some(0x5678),
        driver: Some("driver".to_string()),
        physical_device_id: None,
        device_class: DeviceClass::External,
        address_space: Fact::exact(AddressSpace::Unified),
        power_class: Fact::inferred(PowerClass::Variable),
        removable: Fact::exact(true),
        headless: Fact::exact(false),
        queues: Vec::new(),
        memory_heaps: Vec::new(),
        capabilities: GraphicsCapabilities {
            features: GraphicsFeatures::empty(),
            limits: GraphicsLimits::default(),
            formats: Vec::new(),
            timestamp_period_picoseconds: Fact::unavailable(),
        },
    }
}

#[test]
fn snapshot_preserves_backend_adapter_capabilities_and_selection_attempts() {
    let backend = LinkedBackend {
        id: BackendId::METAL,
        name: "metal".to_string(),
    };
    let adapter = adapter();
    let selection = SelectionDiagnostics {
        attempts: vec![SelectionAttempt {
            backend: backend.clone(),
            adapter: Some(adapter.clone()),
            outcome: SelectionOutcome::Selected,
        }],
    };
    let info = GraphicsRuntimeInfo {
        active_backend: backend.clone(),
        adapter: adapter.clone(),
        selection: selection.clone(),
    };

    assert_eq!(info.active_backend(), &backend);
    assert_eq!(info.adapter(), &adapter);
    assert_eq!(info.adapter().capabilities, adapter.capabilities);
    assert_eq!(info.selection_attempts(), selection.attempts);
    assert_eq!(info.selection_diagnostics(), &selection);
}
