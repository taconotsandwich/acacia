use super::runtime::ScriptingError;
use crate::data_dispatch::{DataDispatcher, DataEvictFn, DataLoadFn, DataReloadFn};
use crate::dispatch::{
    ManagedApplyProjectRendererFn, ManagedPlayDispatcher, ManagedPlayEnterFn, ManagedPlayExitFn,
    ManagedPlayFreeFn, ManagedScriptDispatchPacketFn, ScriptDispatcher,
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
pub const MANAGED_ABI_VERSION: i32 = 4;

/// Function pointer types for the managed native-plugin library registration
/// entry points. `nint` maps to a raw pointer and `int` to `i32`.
pub type RegisterPluginLibraryFn = unsafe extern "C" fn(*const u8, i32, *const u8, i32);
pub type UnregisterPluginLibraryFn = unsafe extern "C" fn(*const u8, i32);

fn validate_managed_abi_version(actual: i32) -> Result<(), ScriptingError> {
    if actual == MANAGED_ABI_VERSION {
        return Ok(());
    }
    Err(ScriptingError::ManagedLoadFailed(format!(
        "managed ABI version mismatch: expected {MANAGED_ABI_VERSION}, got {actual}"
    )))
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
    pub play_exit: ManagedPlayExitFn,
    pub play_free: ManagedPlayFreeFn,
    pub apply_project_renderer: Option<ManagedApplyProjectRendererFn>,
    pub register_plugin_library: Option<RegisterPluginLibraryFn>,
    pub unregister_plugin_library: Option<UnregisterPluginLibraryFn>,
}

impl NativeAotRuntime {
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
            exit: Some(self.play_exit),
            free: self.play_free,
            apply_project_renderer: self.apply_project_renderer,
        }
    }

    /// Call the managed init function and return a populated ScriptDispatcher.
    /// Returns Err if init returns non-zero.
    pub fn initialize(&self) -> Result<(ScriptDispatcher, DataDispatcher), ScriptingError> {
        let actual_version = unsafe { (self.version)() };
        validate_managed_abi_version(actual_version)?;
        // Safety: The function pointer was resolved from a valid NativeAOT build.
        let rc = unsafe { (self.init)() };
        if rc != 0 {
            return Err(ScriptingError::LoadFailed(rc));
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
    fn managed_abi_requires_version_four() {
        assert!(validate_managed_abi_version(4).is_ok());

        let error = validate_managed_abi_version(3).expect_err("ABI version 3 must be rejected");
        assert!(matches!(
            error,
            ScriptingError::ManagedLoadFailed(message)
                if message == "managed ABI version mismatch: expected 4, got 3"
        ));
    }

    #[test]
    fn dispatcher_from_mock_ptrs_all_some() {
        let d = ScriptDispatcher {
            dispatch_packet: Some(mock_dispatch_packet),
        };
        assert!(d.dispatch_packet.is_some());
    }
}
