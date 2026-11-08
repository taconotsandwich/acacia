mod asset_server;
mod cargo_process;
mod cli_process;
#[cfg(unix)]
mod editor_ndjson_process;
#[cfg(unix)]
mod editor_session;
mod editor_ui;
mod gpu_readback;
mod import_process;
mod input_frame;
mod installation;
mod loopback;
mod managed_coreclr;
mod navigation_query;
mod persistence_store;
mod platform_build;
mod process_boundary;
mod runtime_play;
mod semantic_ui;

use std::{
    fmt,
    panic::{AssertUnwindSafe, catch_unwind},
};

use super::{
    ResourceCleanupFailure, ResourceCleanupObservation, ResourceCleanupReport, panic_payload,
};
use crate::executable_artifact::ExecutableLocations;

pub use asset_server::AssetServerAdapter;
pub(in crate::scenario) use cargo_process::CargoProcessAction;
pub use cargo_process::CargoProcessAdapter;
pub use cli_process::CliProcessAdapter;
#[cfg(unix)]
pub use editor_ndjson_process::EditorNdjsonProcessAdapter;
#[cfg(unix)]
pub use editor_session::EditorSessionAdapter;
pub use editor_ui::EditorUiAdapter;
pub use gpu_readback::GpuReadbackAdapter;
pub use import_process::ImportProcessAdapter;
pub use input_frame::InputFrameAdapter;
pub(super) use installation::InstalledAdapterRegistry;
pub(crate) use installation::fixed_timestep_seconds;
pub use installation::{InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl};
pub use loopback::{
    LoopbackAdapter, LoopbackCloseStep, LoopbackReplicationSession, LoopbackSetupTransition,
};
pub use managed_coreclr::ManagedCoreclrAdapter;
pub use navigation_query::NavigationQueryAdapter;
pub use persistence_store::PersistenceStoreAdapter;
pub(in crate::scenario) use platform_build::environment::{
    prepare_command_environment, set_controlled_command_path, system_command_directories,
};
#[cfg(test)]
pub(crate) use platform_build::{
    PLATFORM_ANDROID_NDK_BIN_ENV, PLATFORM_EXECUTABLE_IDENTITY_ENV, PLATFORM_TOOLCHAIN_PROBE_ENV,
    PLATFORM_WEB_RUST_LLD_ENV,
};
pub use platform_build::{PlatformBuildAdapter, TargetDeviceConfiguration};
pub use runtime_play::RuntimePlayAdapter;
pub use semantic_ui::{HeadlessCanvas, SemanticUiAdapter};

type CloseAction = Box<dyn FnMut() -> Result<(), String>>;

struct AdapterResource {
    name: String,
    close: Option<CloseAction>,
}

impl fmt::Debug for AdapterResource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AdapterResource")
            .field("name", &self.name)
            .field("closed", &self.close.is_none())
            .finish()
    }
}

/// Generic scenario-owned close actions that must run after process reaping.
///
/// Registering a close action is not proof that a boundary adapter was
/// installed. Concrete adapters report their observed controls separately
/// through [`InstalledAdapterReport`].
pub struct ScenarioAdapterResources {
    resources: Vec<AdapterResource>,
    executables: ExecutableLocations,
}

impl Default for ScenarioAdapterResources {
    fn default() -> Self {
        Self::with_executables(ExecutableLocations::read(|name| std::env::var_os(name)))
    }
}

impl fmt::Debug for ScenarioAdapterResources {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ScenarioAdapterResources")
            .field("resources", &self.resources)
            .field("executables", &self.executables)
            .finish()
    }
}

impl ScenarioAdapterResources {
    pub(crate) const fn with_executables(executables: ExecutableLocations) -> Self {
        Self {
            resources: Vec::new(),
            executables,
        }
    }

    pub(crate) const fn executables(&self) -> &ExecutableLocations {
        &self.executables
    }

    pub fn register(
        &mut self,
        name: impl Into<String>,
        close: impl FnMut() -> Result<(), String> + 'static,
    ) -> Result<(), String> {
        let name = name.into();
        if name.is_empty() {
            return Err("scenario adapter resource name must not be empty".to_owned());
        }
        if self.resources.iter().any(|resource| resource.name == name) {
            return Err(format!(
                "scenario adapter resource `{name}` was registered more than once"
            ));
        }
        self.resources.push(AdapterResource {
            name,
            close: Some(Box::new(close)),
        });
        Ok(())
    }

    pub(super) fn close_all(&mut self) -> ResourceCleanupReport {
        let mut report = ResourceCleanupReport::default();
        for resource in self.resources.iter_mut().rev() {
            let Some(close) = resource.close.as_mut() else {
                continue;
            };
            match catch_unwind(AssertUnwindSafe(close)) {
                Ok(Ok(())) => {
                    resource.close = None;
                    report.observations.push(ResourceCleanupObservation {
                        resource: resource.name.clone(),
                        detail: "adapter closed".to_owned(),
                    });
                }
                Ok(Err(message)) => report.failures.push(ResourceCleanupFailure {
                    resource: resource.name.clone(),
                    message,
                }),
                Err(payload) => report.failures.push(ResourceCleanupFailure {
                    resource: resource.name.clone(),
                    message: format!("adapter close panicked: {}", panic_payload(payload)),
                }),
            }
        }
        if self.resources.is_empty() {
            report.observations.push(ResourceCleanupObservation {
                resource: "adapter-registry".to_owned(),
                detail: "no adapter handles were installed".to_owned(),
            });
        }
        report
    }

    pub(super) fn emergency_close(&mut self) {
        for resource in self.resources.iter_mut().rev() {
            let Some(close) = resource.close.as_mut() else {
                continue;
            };
            if catch_unwind(AssertUnwindSafe(close)).is_ok_and(|result| result.is_ok()) {
                resource.close = None;
            }
        }
    }

    pub(super) fn all_closed(&self) -> bool {
        self.resources
            .iter()
            .all(|resource| resource.close.is_none())
    }
}

impl Drop for ScenarioAdapterResources {
    fn drop(&mut self) {
        self.emergency_close();
    }
}
