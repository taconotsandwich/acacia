use acacia_ecs::Resource;

use acacia_rhi::AdapterInfo;

use crate::{GpuDevice, LinkedBackend, SelectionAttempt, SelectionDiagnostics};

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
#[path = "tests/runtime_info/mod.rs"]
mod tests;
