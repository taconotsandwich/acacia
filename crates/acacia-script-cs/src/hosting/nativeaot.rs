use super::abi::{ManagedHostKind, validate_managed_abi};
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

/// Function pointer type for the NativeAOT managed init entry point. It takes
/// the UTF-8 path of the staged field map, with a length of zero for none.
pub type ManagedInitFn = unsafe extern "C" fn(*const u8, i32) -> i32;
pub type ManagedVersionFn = unsafe extern "C" fn() -> i32;
pub type ManagedTestDispatchFn = unsafe extern "C" fn(*const u8, i32, *mut u8, i32) -> i32;

/// Function pointer types for the managed native-plugin library registration
/// entry points. `nint` maps to a raw pointer and `int` to `i32`.
pub type RegisterPluginLibraryFn = unsafe extern "C" fn(*const u8, i32, *const u8, i32);
pub type UnregisterPluginLibraryFn = unsafe extern "C" fn(*const u8, i32);

/// The failure the managed init reported before it returned `rc`, or the bare
/// code when it reported none.
fn managed_bootstrap_error(rc: i32) -> ScriptingError {
    match acacia_scripting_core::bootstrap_error::take() {
        Some(detail) => ScriptingError::ManagedLoadFailed(detail),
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
    pub fn validate_abi(&self, host: ManagedHostKind) -> Result<(), ScriptingError> {
        // SAFETY: `version` is the `acacia_managed_version` export (`NativeEntry.GetVersion`, an
        // argument-free `[UnmanagedCallersOnly]` method returning `int`), bound by `load` from the
        // library this runtime keeps in a never-dropped `ManuallyDrop`, or by `from_static` to the
        // linked symbol on iOS. The call passes no pointers.
        let actual = unsafe { (self.version)() };
        validate_managed_abi(actual, host)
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
    ///
    /// `field_map` is the ECS field map the host staged with the scripts. The
    /// managed side cannot find it on its own when the library is not
    /// co-located with it: NativeAOT has no `Assembly.Location`, the Android
    /// `.so` loads from the read-only library directory, and a macOS .app
    /// stages scripts in `Contents/Resources`, away from the executable.
    pub fn initialize(
        &self,
        host: ManagedHostKind,
        field_map: Option<&std::path::Path>,
    ) -> Result<(ScriptDispatcher, DataDispatcher), ScriptingError> {
        self.validate_abi(host)?;
        let field_map = match field_map {
            Some(path) => path.to_str().map(str::as_bytes).ok_or_else(|| {
                ScriptingError::ManagedLoadFailed(format!(
                    "the field map path is not UTF-8: {}",
                    path.display()
                ))
            })?,
            None => &[],
        };
        let field_map_len = i32::try_from(field_map.len()).map_err(|_| {
            ScriptingError::ManagedLoadFailed("the field map path is too long".to_string())
        })?;
        // A message left by an earlier init belongs to that failure, not this one.
        acacia_scripting_core::bootstrap_error::take();
        // SAFETY: the function pointer was resolved from a NativeAOT build whose
        // init has this signature, and `field_map` is a live buffer of
        // `field_map_len` bytes for the whole call.
        let rc = unsafe { (self.init)(field_map.as_ptr(), field_map_len) };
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
#[path = "../tests/hosting/nativeaot/mod.rs"]
mod tests;
