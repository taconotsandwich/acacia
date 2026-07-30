use std::path::{Path, PathBuf};

use acacia_dylib::DynamicLibrary;
use acacia_script_rs::{NativeScriptRegistry, ScriptsManifestFn, SCRIPTS_MANIFEST_SYMBOL};

const PROBE_RESET_SYMBOL: &[u8] = b"acacia_acceptance_native_script_probe_reset\0";
const PROBE_TRACE_EVENT_SYMBOL: &[u8] = b"acacia_acceptance_native_script_probe_trace_event\0";
const PROBE_TRACE_LEN_SYMBOL: &[u8] = b"acacia_acceptance_native_script_probe_trace_len\0";
const MAX_TRACE_EVENTS: usize = 32;

pub(in crate::scenario) const PROBE_SCRIPT_NAME: &str =
    "acacia_acceptance_native_script_probe::LifecycleProbe";
pub(in crate::scenario) const TRACE_ATTACH: u8 = 1;
pub(in crate::scenario) const TRACE_UPDATE_1: u8 = 2;
pub(in crate::scenario) const TRACE_UPDATE_2: u8 = 3;
pub(in crate::scenario) const TRACE_DESTROY: u8 = 4;

pub(in crate::scenario) struct NativeScriptProbeLibrary {
    library: DynamicLibrary,
    path: PathBuf,
}

impl std::fmt::Debug for NativeScriptProbeLibrary {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NativeScriptProbeLibrary")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl NativeScriptProbeLibrary {
    pub(in crate::scenario) fn load(path: &Path) -> Result<Self, String> {
        let path = path
            .canonicalize()
            .map_err(|error| format!("canonicalize native-script probe: {error}"))?;
        // SAFETY: the caller supplies the exact acceptance-owned probe retained
        // and hosted by NativeFfiFixture. This handle owns the code while any
        // resolved function or manifest thunk can be invoked.
        let library = unsafe { DynamicLibrary::load(&path) }
            .map_err(|error| format!("load native-script probe {}: {error}", path.display()))?;
        Ok(Self { library, path })
    }

    pub(in crate::scenario) fn reset(&self) -> Result<(), String> {
        // SAFETY: the fixture exports this exact zero-argument reset function.
        let reset = unsafe {
            self.library
                .symbol_value::<extern "C" fn()>(PROBE_RESET_SYMBOL)
        }
        .map_err(|error| format!("resolve native-script probe reset: {error}"))?;
        reset();
        Ok(())
    }

    pub(in crate::scenario) fn trace(&self) -> Result<Vec<u8>, String> {
        // SAFETY: both signatures exactly match the checked-in fixture exports.
        let len = unsafe {
            self.library
                .symbol_value::<extern "C" fn() -> usize>(PROBE_TRACE_LEN_SYMBOL)
        }
        .map_err(|error| format!("resolve native-script probe trace length: {error}"))?;
        let event = unsafe {
            self.library
                .symbol_value::<extern "C" fn(usize) -> u8>(PROBE_TRACE_EVENT_SYMBOL)
        }
        .map_err(|error| format!("resolve native-script probe trace event: {error}"))?;
        let len = len();
        if len > MAX_TRACE_EVENTS {
            return Err(format!(
                "native-script probe published {len} events beyond the {MAX_TRACE_EVENTS}-event \
                 bound"
            ));
        }
        Ok((0..len).map(|index| event(index)).collect())
    }

    pub(in crate::scenario) fn register_manifest(
        &self,
        registry: &mut NativeScriptRegistry,
    ) -> Result<(), String> {
        // SAFETY: `_acacia_scripts` is emitted by `export_scripts!` with the
        // declared `ScriptsManifestFn` ABI. The loaded library outlives the
        // registry and every thunk invocation in the controlled execution.
        let getter = unsafe {
            self.library
                .symbol_value::<ScriptsManifestFn>(SCRIPTS_MANIFEST_SYMBOL)
        }
        .map_err(|error| format!("resolve native-script probe manifest: {error}"))?;
        // SAFETY: the derive-emitted getter returns its static manifest.
        let manifest = unsafe { getter() };
        if manifest.is_null() {
            return Err("native-script probe manifest is null".to_owned());
        }
        // SAFETY: the pointer references the fixture's static manifest and this
        // wrapper keeps the library loaded throughout registry use.
        unsafe { registry.register_manifest(&*manifest, None) }
            .map_err(|error| format!("register native-script probe manifest: {error}"))
    }
}

pub(in crate::scenario) fn trace_projection(events: &[u8]) -> String {
    events
        .iter()
        .map(|event| match *event {
            TRACE_ATTACH => "Attach".to_owned(),
            TRACE_UPDATE_1 => "Update(1)".to_owned(),
            TRACE_UPDATE_2 => "Update(2)".to_owned(),
            TRACE_DESTROY => "Destroy".to_owned(),
            other => format!("Unknown({other})"),
        })
        .collect::<Vec<_>>()
        .join(", ")
}
