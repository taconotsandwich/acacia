use std::path::Path;

use super::callback::{require_managed_abi, resolve_callback};
use super::CoreClrHost;
use crate::hosting::runtime::ScriptingError;

type ManagedBootstrapFn = unsafe extern "C" fn() -> i32;
type ManagedInitializeGameplayAssemblyFn =
    unsafe extern "C" fn(assembly_path_ptr: *const u8, assembly_path_len: i32) -> i32;
type ManagedShutdownGameplayAssemblyFn = unsafe extern "C" fn() -> i32;

impl CoreClrHost {
    pub fn initialize_project_assembly(&self, assembly: &Path) -> Result<(), ScriptingError> {
        let assembly_stem = assembly
            .file_stem()
            .and_then(|value| value.to_str())
            .ok_or_else(|| ScriptingError::AssemblyNotFound(assembly.display().to_string()))?;
        let bootstrap_type = format!("Acacia.Engine.GeneratedRuntimeBootstrap, {assembly_stem}");
        require_managed_abi(
            &self.runtime,
            self.host_kind,
            assembly,
            &bootstrap_type,
            "NativeVersion",
        )?;
        let init = resolve_callback::<ManagedBootstrapFn>(
            &self.runtime,
            assembly,
            &bootstrap_type,
            "InitializeForAcaciaHost",
        )?;
        // Safety: The pointer was resolved from an UnmanagedCallersOnly method
        // with the ManagedBootstrapFn signature.
        let rc = unsafe { init() };
        if rc == 0 {
            Ok(())
        } else {
            Err(ScriptingError::LoadFailed(rc))
        }
    }

    pub fn initialize_gameplay_assembly(
        &self,
        engine_dll: &Path,
        assembly: &Path,
    ) -> Result<(), ScriptingError> {
        require_managed_abi(
            &self.runtime,
            self.host_kind,
            engine_dll,
            "Acacia.Engine.NativeEntry, Acacia.Engine",
            "GetVersion",
        )?;
        let init = resolve_callback::<ManagedInitializeGameplayAssemblyFn>(
            &self.runtime,
            engine_dll,
            "Acacia.Engine.ReloadBridge, Acacia.Engine",
            "InitializeGameplayAssembly",
        )?;
        let assembly_path = assembly
            .to_str()
            .ok_or_else(|| ScriptingError::AssemblyNotFound(assembly.display().to_string()))?;
        let bytes = assembly_path.as_bytes();
        let len = i32::try_from(bytes.len())
            .map_err(|_| ScriptingError::AssemblyNotFound(assembly.display().to_string()))?;
        // Safety: The pointer was resolved from an UnmanagedCallersOnly method
        // with the ManagedInitializeGameplayAssemblyFn signature.
        let rc = unsafe { init(bytes.as_ptr(), len) };
        if rc == 0 {
            Ok(())
        } else {
            Err(ScriptingError::LoadFailed(rc))
        }
    }

    pub fn shutdown_gameplay_assembly(&self, engine_dll: &Path) -> Result<(), ScriptingError> {
        let shutdown = resolve_callback::<ManagedShutdownGameplayAssemblyFn>(
            &self.runtime,
            engine_dll,
            "Acacia.Engine.ReloadBridge, Acacia.Engine",
            "ShutdownGameplayAssembly",
        )?;
        // Safety: The pointer was resolved from an UnmanagedCallersOnly method
        // with the ManagedShutdownGameplayAssemblyFn signature.
        let rc = unsafe { shutdown() };
        if rc == 0 {
            Ok(())
        } else {
            Err(ScriptingError::LoadFailed(rc))
        }
    }
}
