use super::runtime::ScriptingError;
use crate::data_dispatch::{DataDispatcher, DataEvictFn, DataLoadFn, DataReloadFn};
use crate::dispatch::{
    DispatchBatchFn, ManagedApplyProjectRendererFn, ManagedPlayDispatcher, ManagedPlayEnterFn,
    ManagedPlayExitFn, ManagedPlayFreeFn, OnAwakeFn, OnCollision2DFn, OnCollision3DFn, OnDestroyFn,
    OnDisableFn, OnEnableFn, OnReferencesCollectedFn, OnTrigger2DFn, OnTrigger3DFn,
    ScriptDispatcher, ScriptFrameFn, SwapEventsFn,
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
pub const MANAGED_ABI_VERSION: i32 = 2;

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
    pub dispatch_batch: DispatchBatchFn,
    pub on_destroy: OnDestroyFn,
    pub on_references_collected: OnReferencesCollectedFn,
    pub on_awake: OnAwakeFn,
    pub begin_script_frame: ScriptFrameFn,
    pub end_script_frame: ScriptFrameFn,
    pub on_enable: OnEnableFn,
    pub on_disable: OnDisableFn,
    pub on_collision_3d: Option<OnCollision3DFn>,
    pub on_trigger_3d: Option<OnTrigger3DFn>,
    pub on_collision_2d: Option<OnCollision2DFn>,
    pub on_trigger_2d: Option<OnTrigger2DFn>,
    pub swap_events: SwapEventsFn,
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
                dispatch_batch: Some(self.dispatch_batch),
                on_destroy: Some(self.on_destroy),
                on_references_collected: Some(self.on_references_collected),
                on_awake: Some(self.on_awake),
                begin_script_frame: Some(self.begin_script_frame),
                end_script_frame: Some(self.end_script_frame),
                on_enable: Some(self.on_enable),
                on_disable: Some(self.on_disable),
                on_collision_3d: self.on_collision_3d,
                on_trigger_3d: self.on_trigger_3d,
                on_collision_2d: self.on_collision_2d,
                on_trigger_2d: self.on_trigger_2d,
                swap_events: Some(self.swap_events),
                ..ScriptDispatcher::new()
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

    unsafe extern "C" fn mock_dispatch_batch(
        _entries: *const crate::dispatch::ScriptBatchEntry,
        _count: i32,
        _phase: u32,
        _dt: f32,
    ) {
    }
    unsafe extern "C" fn mock_destroy(_gc: u64, _e: u64) {}
    unsafe extern "C" fn mock_awake(_gc: u64, _e: u64) {}
    unsafe extern "C" fn mock_script_frame() {}
    unsafe extern "C" fn mock_enable(_gc: u64, _e: u64) {}
    unsafe extern "C" fn mock_disable(_gc: u64, _e: u64) {}
    unsafe extern "C" fn mock_collision_3d(
        _gc: u64,
        _e: u64,
        _other: u64,
        _kind: u8,
        _contacts: *const u8,
        _len: i32,
        _impulse: f32,
    ) {
    }
    unsafe extern "C" fn mock_collision_2d(
        _gc: u64,
        _e: u64,
        _other: u64,
        _kind: u8,
        _contacts: *const u8,
        _len: i32,
        _normal_impulse: f32,
        _tangent_impulse: f32,
    ) {
    }
    unsafe extern "C" fn mock_trigger_3d(_gc: u64, _e: u64, _other: u64, _kind: u8) {}
    unsafe extern "C" fn mock_trigger_2d(_gc: u64, _e: u64, _other: u64, _kind: u8) {}

    #[test]
    fn managed_abi_requires_version_two() {
        assert!(validate_managed_abi_version(2).is_ok());

        let error = validate_managed_abi_version(1).expect_err("ABI version 1 must be rejected");
        assert!(matches!(
            error,
            ScriptingError::ManagedLoadFailed(message)
                if message == "managed ABI version mismatch: expected 2, got 1"
        ));
    }

    #[test]
    fn dispatcher_from_mock_ptrs_all_some() {
        let d = ScriptDispatcher {
            dispatch_batch: Some(mock_dispatch_batch),
            on_destroy: Some(mock_destroy),
            on_awake: Some(mock_awake),
            begin_script_frame: Some(mock_script_frame),
            end_script_frame: Some(mock_script_frame),
            on_enable: Some(mock_enable),
            on_disable: Some(mock_disable),
            on_collision_3d: Some(mock_collision_3d),
            on_trigger_3d: Some(mock_trigger_3d),
            on_collision_2d: Some(mock_collision_2d),
            on_trigger_2d: Some(mock_trigger_2d),
            ..ScriptDispatcher::new()
        };
        assert!(d.dispatch_batch.is_some());
        assert!(d.on_destroy.is_some());
        assert!(d.on_awake.is_some());
        assert!(d.begin_script_frame.is_some());
        assert!(d.end_script_frame.is_some());
        assert!(d.on_enable.is_some());
        assert!(d.on_disable.is_some());
        assert!(d.on_collision_3d.is_some());
        assert!(d.on_trigger_3d.is_some());
        assert!(d.on_collision_2d.is_some());
        assert!(d.on_trigger_2d.is_some());
    }
}
