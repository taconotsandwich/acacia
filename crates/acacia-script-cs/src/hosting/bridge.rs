use std::path::Path;

use super::abi::ManagedHostKind;
use super::hostfxr::{Hostfxr, HostfxrError, discover_hostfxr};
use super::runtime::{CoreClrRuntime, ScriptingError};
use crate::data_dispatch::DataDispatcher;
use crate::dispatch::ScriptDispatcher;

#[path = "bridge/assembly_lifecycle.rs"]
mod assembly_lifecycle;
#[path = "bridge/callback.rs"]
mod callback;
#[path = "bridge/ffi_metrics.rs"]
mod ffi_metrics;
#[path = "bridge/input_handlers.rs"]
mod input_handlers;
pub use input_handlers::{InputHandlerInfo, InputHandlerInspectionError};
#[path = "bridge/managed_types.rs"]
pub mod managed_types;
#[path = "bridge/play_bridge.rs"]
mod play_bridge;
#[path = "bridge/project_bridge.rs"]
mod project_bridge;
#[path = "bridge/script_bridge.rs"]
mod script_bridge;

/// Owns the CoreCLR host objects that keep managed function pointers valid.
pub struct CoreClrHost {
    _hostfxr: Hostfxr,
    runtime: CoreClrRuntime,
    /// What this host is. Every managed assembly it resolves entry points from
    /// has to report matching capabilities in the ABI handshake.
    host_kind: ManagedHostKind,
}

/// Let CoreCLR apply hot-reload metadata updates to assemblies built for
/// debugging, by setting `DOTNET_MODIFIABLE_ASSEMBLIES=debug`.
///
/// CoreCLR reads this setting only from the process environment, never as a
/// runtime property, so each binary that hosts CoreCLR calls this from `main`.
/// A host that does not still runs scripts; an edit to them then reloads the
/// whole assembly instead of applying a metadata update.
///
/// # Safety
///
/// Call it before any other thread starts, as the first statement of `main`:
/// it writes the process environment, which no other thread may be reading.
pub unsafe fn enable_modifiable_assemblies() {
    // SAFETY: the caller runs this before any other thread exists.
    unsafe { std::env::set_var("DOTNET_MODIFIABLE_ASSEMBLIES", "debug") };
}

impl CoreClrHost {
    pub fn init(runtime_config: &Path, host_kind: ManagedHostKind) -> Result<Self, ScriptingError> {
        let app_dir = runtime_config.parent().ok_or_else(|| {
            HostfxrError::NotFound(format!(
                "the runtime config {} has no parent directory",
                runtime_config.display()
            ))
        })?;
        let hostfxr_path = discover_hostfxr(app_dir)?;
        Self::init_with_hostfxr(runtime_config, &hostfxr_path, host_kind)
    }

    /// Initialize CoreCLR through one exact hostfxr library without consulting
    /// bundle, marker, environment, or machine-wide discovery.
    pub fn init_with_hostfxr(
        runtime_config: &Path,
        hostfxr_path: &Path,
        host_kind: ManagedHostKind,
    ) -> Result<Self, ScriptingError> {
        let hostfxr = Hostfxr::load(hostfxr_path)?;
        let runtime = CoreClrRuntime::init(&hostfxr, runtime_config)?;
        Ok(Self {
            _hostfxr: hostfxr,
            runtime,
            host_kind,
        })
    }

    /// Borrow the underlying runtime to resolve ad-hoc function pointers without
    /// re-initializing CoreCLR (which can only be started once per process).
    pub fn runtime(&self) -> &CoreClrRuntime {
        &self.runtime
    }

    /// What this host advertises in the managed ABI handshake.
    pub fn host_kind(&self) -> ManagedHostKind {
        self.host_kind
    }
}

/// Initialize the .NET runtime and resolve all managed callback function pointers.
///
/// `engine_dll` is the path to the compiled `Acacia.Engine.dll`.
/// `runtime_config` is the path to the `runtimeconfig.json` that governs the
/// CLR version and framework references.
pub fn init_managed_runtime(
    engine_dll: &Path,
    runtime_config: &Path,
    host_kind: ManagedHostKind,
) -> Result<(ScriptDispatcher, DataDispatcher), ScriptingError> {
    let host = CoreClrHost::init(runtime_config, host_kind)?;
    host.resolve_dispatchers(engine_dll)
}
