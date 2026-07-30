use super::runtime::ScriptingError;
use crate::data_dispatch::{DataDispatcher, DataEvictFn, DataLoadFn, DataReloadFn};
use crate::dispatch::{
    ManagedPlayBeginExitFn, ManagedPlayBeginGenerationFn, ManagedPlayDispatcher,
    ManagedPlayEnterFn, ManagedPlayExitFn, ManagedPlayFreeFn, ManagedScriptDispatchPacketFn,
    ScriptDispatcher,
};

#[cfg(not(target_os = "ios"))]
#[path = "nativeaot/dlopen.rs"]
mod dlopen;
#[cfg(target_os = "ios")]
#[path = "nativeaot/static_link.rs"]
mod static_link;

/// Function pointer type for the NativeAOT managed init entry point.
pub type ManagedInitFn = unsafe extern "C" fn() -> i32;
pub type ManagedVersionFn = unsafe extern "C" fn() -> i32;
pub const MANAGED_ABI_V1: i32 = 1;

/// Function pointer types for the managed native-plugin library registration
/// entry points. `nint` maps to a raw pointer and `int` to `i32`.
pub type RegisterPluginLibraryFn = unsafe extern "C" fn(*const u8, i32, *const u8, i32);
pub type UnregisterPluginLibraryFn = unsafe extern "C" fn(*const u8, i32);

fn validate_managed_abi_version(actual: i32) -> Result<(), ScriptingError> {
    if actual == MANAGED_ABI_V1 {
        return Ok(());
    }
    Err(ScriptingError::ManagedLoadFailed(format!(
        "managed ABI version mismatch: expected v1, got {actual}"
    )))
}

fn managed_bootstrap_error(rc: i32) -> ScriptingError {
    let detail = std::env::var("ACACIA_MANAGED_BOOTSTRAP_ERROR")
        .ok()
        .map(|detail| detail.trim().to_owned())
        .filter(|detail| !detail.is_empty());
    match detail {
        Some(detail) => {
            std::env::remove_var("ACACIA_MANAGED_BOOTSTRAP_ERROR");
            ScriptingError::ManagedLoadFailed(detail)
        }
        None => ScriptingError::LoadFailed(rc),
    }
}

/// A NativeAOT runtime. On most targets it is loaded from a pre-compiled shared
/// library; on iOS, where `dlopen` of an app-private library is not available,
/// it is bound to the managed archive statically linked into the app binary.
pub struct NativeAotRuntime {
    /// Keeps the loaded shared library mapped for the lifetime of the runtime.
    /// iOS links the managed runtime into the executable, so there is no
    /// library handle to retain there.
    #[cfg(not(target_os = "ios"))]
    _library: std::mem::ManuallyDrop<acacia_dylib::DynamicLibrary>,
    pub init: ManagedInitFn,
    pub version: ManagedVersionFn,
    pub dispatch_packet: ManagedScriptDispatchPacketFn,
    pub data_load: DataLoadFn,
    pub data_evict: DataEvictFn,
    pub data_reload: DataReloadFn,
    pub play_enter: ManagedPlayEnterFn,
    pub play_begin_generation: ManagedPlayBeginGenerationFn,
    pub play_begin_exit: ManagedPlayBeginExitFn,
    pub play_exit: ManagedPlayExitFn,
    pub play_free: ManagedPlayFreeFn,
    pub register_plugin_library: Option<RegisterPluginLibraryFn>,
    pub unregister_plugin_library: Option<UnregisterPluginLibraryFn>,
}

impl NativeAotRuntime {
    pub fn validate_abi(&self) -> Result<(), ScriptingError> {
        let actual_version = unsafe { (self.version)() };
        validate_managed_abi_version(actual_version)
    }

    /// Return the managed plugin-library registration hooks resolved at load
    /// time. Both are `None` only on platforms without dynamic plugin loading.
    pub fn plugin_library_hooks(
        &self,
    ) -> (
        Option<RegisterPluginLibraryFn>,
        Option<UnregisterPluginLibraryFn>,
    ) {
        (self.register_plugin_library, self.unregister_plugin_library)
    }

    pub fn play_dispatcher(&self) -> ManagedPlayDispatcher {
        ManagedPlayDispatcher {
            enter: self.play_enter,
            begin_generation: self.play_begin_generation,
            begin_exit: self.play_begin_exit,
            exit: self.play_exit,
            free: self.play_free,
        }
    }

    /// Call the managed init function and return a populated ScriptDispatcher.
    /// Returns Err if init returns non-zero.
    pub fn initialize(&self) -> Result<(ScriptDispatcher, DataDispatcher), ScriptingError> {
        self.validate_abi()?;
        // Safety: The function pointer was resolved from a valid NativeAOT build.
        let rc = unsafe { (self.init)() };
        if rc != 0 {
            return Err(managed_bootstrap_error(rc));
        }
        Ok((
            ScriptDispatcher {
                dispatch_packet: Some(self.dispatch_packet),
            },
            DataDispatcher {
                load: Some(self.data_load),
                evict: Some(self.data_evict),
                reload: Some(self.data_reload),
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn mock_dispatch_packet(_packet: *mut u8, _len: u32) -> u32 {
        0
    }
    #[test]
    fn managed_abi_requires_v1() {
        assert!(validate_managed_abi_version(MANAGED_ABI_V1).is_ok());

        let error = validate_managed_abi_version(i32::MAX)
            .expect_err("unsupported ABI versions must be rejected");
        assert!(matches!(
            error,
            ScriptingError::ManagedLoadFailed(message)
                if message == format!(
                    "managed ABI version mismatch: expected v1, got {}",
                    i32::MAX
                )
        ));
    }

    #[test]
    fn bootstrap_failure_reports_managed_exception_text_once() {
        std::env::remove_var("ACACIA_MANAGED_BOOTSTRAP_ERROR");
        assert!(matches!(
            managed_bootstrap_error(-1),
            ScriptingError::LoadFailed(-1)
        ));

        std::env::set_var(
            "ACACIA_MANAGED_BOOTSTRAP_ERROR",
            "  System.TypeInitializationException: registration failed\n   at Register()  ",
        );
        assert!(matches!(
            managed_bootstrap_error(-1),
            ScriptingError::ManagedLoadFailed(detail)
                if detail == "System.TypeInitializationException: registration failed\n   at Register()"
        ));
        assert!(std::env::var_os("ACACIA_MANAGED_BOOTSTRAP_ERROR").is_none());
    }

    #[test]
    fn dispatcher_from_mock_ptrs_all_some() {
        let d = ScriptDispatcher {
            dispatch_packet: Some(mock_dispatch_packet),
        };
        assert!(d.dispatch_packet.is_some());
    }
}
