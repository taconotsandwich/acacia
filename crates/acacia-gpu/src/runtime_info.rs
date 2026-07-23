use acacia_ecs::Resource;

use crate::{AdapterInfo, GpuDevice, LinkedBackend, SelectionAttempt, SelectionDiagnostics};

/// Immutable facts captured when Acacia selects and opens the graphics device.
///
/// This is the script-facing graphics resource. It deliberately contains no
/// device or command handles, so reading it from automatically scheduled Rust
/// scripts cannot submit work or mutate graphics state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphicsRuntimeInfo {
    active_backend: LinkedBackend,
    adapter: AdapterInfo,
    selection: SelectionDiagnostics,
}

impl GraphicsRuntimeInfo {
    pub const RESOURCE_NAME: &'static str = "GraphicsRuntimeInfo";

    pub(crate) fn from_device(device: &GpuDevice) -> Self {
        Self {
            active_backend: device.backend().clone(),
            adapter: device.adapter_info().clone(),
            selection: device.selection_diagnostics().clone(),
        }
    }

    #[must_use]
    pub fn active_backend(&self) -> &LinkedBackend {
        &self.active_backend
    }

    #[must_use]
    pub fn adapter(&self) -> &AdapterInfo {
        &self.adapter
    }

    #[must_use]
    pub fn selection_attempts(&self) -> &[SelectionAttempt] {
        &self.selection.attempts
    }

    #[must_use]
    pub fn selection_diagnostics(&self) -> &SelectionDiagnostics {
        &self.selection
    }
}

impl Resource for GraphicsRuntimeInfo {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AddressSpace, BackendId, DeviceClass, Fact, GraphicsCapabilities, GraphicsFeatures,
        GraphicsLimits, PowerClass, SelectionOutcome,
    };

    fn adapter() -> AdapterInfo {
        AdapterInfo {
            backend: BackendId::METAL,
            backend_adapter_index: 3,
            name: "External Unified GPU".to_string(),
            vendor_id: Some(0x1234),
            device_id: Some(0x5678),
            driver: Some("driver".to_string()),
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
}
