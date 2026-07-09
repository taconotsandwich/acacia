use acacia_ecs::resource::Resource;

/// Callback invoked by the engine on a script instance's first enabled update.
pub type OnStartFn = unsafe extern "C" fn(gc_handle: u64, entity_bits: u64);

/// Callback invoked every regular update frame for each enabled, started script.
pub type OnUpdateFn = unsafe extern "C" fn(gc_handle: u64, entity_bits: u64, delta_time: f32);

/// Callback invoked every fixed-timestep update for each enabled, started script.
pub type OnFixedUpdateFn =
    unsafe extern "C" fn(gc_handle: u64, entity_bits: u64, fixed_delta_time: f32);

/// Callback invoked every late-update frame for each enabled, started script.
pub type OnLateUpdateFn = unsafe extern "C" fn(gc_handle: u64, entity_bits: u64, delta_time: f32);

/// Callback invoked when a script is destroyed (entity despawned or script detached).
pub type OnDestroyFn = unsafe extern "C" fn(gc_handle: u64, entity_bits: u64);

/// Callback invoked immediately when a script is attached to an entity.
pub type OnAwakeFn = unsafe extern "C" fn(gc_handle: u64, entity_bits: u64);

/// Callback invoked when a script transitions from disabled to enabled.
pub type OnEnableFn = unsafe extern "C" fn(gc_handle: u64, entity_bits: u64);

/// Callback invoked when a script transitions from enabled to disabled.
pub type OnDisableFn = unsafe extern "C" fn(gc_handle: u64, entity_bits: u64);

/// Callback invoked when a 3D collision event occurs on a script's entity.
///
/// `contacts_ptr` points to an array of `FfiContactPoint3D` structs, with
/// `contacts_len` elements. `kind` encodes the collision phase: 0 = Enter,
/// 1 = Stay, 2 = Exit.
pub type OnCollision3DFn = unsafe extern "C" fn(
    gc_handle: u64,
    entity_bits: u64,
    other_entity_bits: u64,
    kind: u8,
    contacts_ptr: *const u8,
    contacts_len: i32,
    total_impulse: f32,
);

/// Callback invoked when a 2D collision event occurs on a script's entity.
///
/// `contacts_ptr` points to an array of `FfiContactPoint2D` structs, with
/// `contacts_len` elements. `kind` encodes the collision phase: 0 = Enter,
/// 1 = Stay, 2 = Exit.
pub type OnCollision2DFn = unsafe extern "C" fn(
    gc_handle: u64,
    entity_bits: u64,
    other_entity_bits: u64,
    kind: u8,
    contacts_ptr: *const u8,
    contacts_len: i32,
    total_normal_impulse: f32,
    total_tangent_impulse: f32,
);

/// Callback invoked when a 3D trigger event occurs on a script's entity.
///
/// `kind` encodes the trigger phase: 0 = Enter, 1 = Stay, 2 = Exit.
pub type OnTrigger3DFn =
    unsafe extern "C" fn(gc_handle: u64, entity_bits: u64, other_entity_bits: u64, kind: u8);

/// Callback invoked when a 2D trigger event occurs on a script's entity.
///
/// `kind` encodes the trigger phase: 0 = Enter, 1 = Stay, 2 = Exit.
pub type OnTrigger2DFn =
    unsafe extern "C" fn(gc_handle: u64, entity_bits: u64, other_entity_bits: u64, kind: u8);

/// Callback invoked before a lifecycle callback to sync the ECS field blob
/// (user serialized fields) into managed fields.
pub type OnSyncFromEcsFn =
    unsafe extern "C" fn(gc_handle: u64, blob_ptr: *const u8, blob_size: u32);

/// Callback invoked after a lifecycle callback to sync managed fields back into
/// the ECS field blob (user serialized fields).
pub type OnSyncToEcsFn = unsafe extern "C" fn(gc_handle: u64, blob_ptr: *mut u8, blob_size: u32);

/// Callback invoked once per frame to pump managed global work such as event
/// buffer swaps, input callback drains, networking, async saves, and
/// continuations.
pub type SwapEventsFn = unsafe extern "C" fn();

/// Callback invoked before and after a native-owned managed script phase.
pub type ScriptFrameFn = unsafe extern "C" fn();

/// Callback invoked once after node load to instantiate managed scripts authored
/// in scene/node data.
pub type ManagedPlayEnterFn = unsafe extern "C" fn(
    buf_ptr: *const u8,
    buf_len: i32,
    out_buf_ptr: *mut *mut u8,
    out_buf_len: *mut i32,
) -> i32;

/// Callback invoked when the runtime exits play mode.
pub type ManagedPlayExitFn = unsafe extern "C" fn();

/// Callback invoked by native code to free buffers allocated by play mode enter.
pub type ManagedPlayFreeFn = unsafe extern "C" fn(ptr: *mut u8);

/// Callback invoked once at startup to merge the project's authored renderer
/// asset additively onto the plugin-assembled pipeline. Returns 0 on success
/// (including the no-renderer no-op) and non-zero on failure.
///
/// The argument is the managed `AcaciaRenderSourceKind` numeric value:
/// `0 = Camera3D`, `1 = Camera2D`.
pub type ManagedApplyProjectRendererFn = unsafe extern "C" fn(source_kind: i32) -> i32;

/// Holds managed play-mode callback function pointers. The regular lifecycle
/// callbacks still flow through [`ScriptDispatcher`].
#[derive(Clone, Copy)]
pub struct ManagedPlayDispatcher {
    pub enter: ManagedPlayEnterFn,
    pub exit: Option<ManagedPlayExitFn>,
    pub free: ManagedPlayFreeFn,
    /// Present for CoreCLR/NativeAOT play sessions. Explicitly `None` only for
    /// hosts that do not own native project-renderer merging, such as web glue
    /// and minimal test dispatchers.
    pub apply_project_renderer: Option<ManagedApplyProjectRendererFn>,
}

impl Resource for ManagedPlayDispatcher {}

/// Holds managed-side callback function pointers. Set once during plugin
/// initialisation by the managed runtime. All fields are `Option` so that
/// individual lifecycle phases can be left unimplemented.
pub struct ScriptDispatcher {
    pub on_start: Option<OnStartFn>,
    pub on_update: Option<OnUpdateFn>,
    pub on_fixed_update: Option<OnFixedUpdateFn>,
    pub on_late_update: Option<OnLateUpdateFn>,
    pub on_destroy: Option<OnDestroyFn>,
    pub on_awake: Option<OnAwakeFn>,
    pub on_enable: Option<OnEnableFn>,
    pub on_disable: Option<OnDisableFn>,
    pub on_collision_3d: Option<OnCollision3DFn>,
    pub on_trigger_3d: Option<OnTrigger3DFn>,
    pub on_collision_2d: Option<OnCollision2DFn>,
    pub on_trigger_2d: Option<OnTrigger2DFn>,
    pub on_sync_from_ecs: Option<OnSyncFromEcsFn>,
    pub on_sync_to_ecs: Option<OnSyncToEcsFn>,
    pub swap_events: Option<SwapEventsFn>,
    pub begin_script_frame: Option<ScriptFrameFn>,
    pub end_script_frame: Option<ScriptFrameFn>,
}

impl ScriptDispatcher {
    pub fn new() -> Self {
        Self {
            on_start: None,
            on_update: None,
            on_fixed_update: None,
            on_late_update: None,
            on_destroy: None,
            on_awake: None,
            on_enable: None,
            on_disable: None,
            on_collision_3d: None,
            on_trigger_3d: None,
            on_collision_2d: None,
            on_trigger_2d: None,
            on_sync_from_ecs: None,
            on_sync_to_ecs: None,
            swap_events: None,
            begin_script_frame: None,
            end_script_frame: None,
        }
    }
}

impl Default for ScriptDispatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for ScriptDispatcher {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatcher_starts_with_all_none() {
        let d = ScriptDispatcher::new();
        assert!(d.on_start.is_none());
        assert!(d.on_update.is_none());
        assert!(d.on_fixed_update.is_none());
        assert!(d.on_late_update.is_none());
        assert!(d.on_destroy.is_none());
        assert!(d.on_awake.is_none());
        assert!(d.on_enable.is_none());
        assert!(d.on_disable.is_none());
        assert!(d.on_collision_3d.is_none());
        assert!(d.on_trigger_3d.is_none());
        assert!(d.on_collision_2d.is_none());
        assert!(d.on_trigger_2d.is_none());
        assert!(d.on_sync_from_ecs.is_none());
        assert!(d.on_sync_to_ecs.is_none());
        assert!(d.swap_events.is_none());
        assert!(d.begin_script_frame.is_none());
        assert!(d.end_script_frame.is_none());
    }

    #[test]
    fn dispatcher_default_matches_new() {
        let d: ScriptDispatcher = Default::default();
        assert!(d.on_start.is_none());
        assert!(d.on_update.is_none());
        assert!(d.on_awake.is_none());
        assert!(d.on_enable.is_none());
        assert!(d.on_disable.is_none());
        assert!(d.on_collision_3d.is_none());
        assert!(d.on_trigger_3d.is_none());
        assert!(d.on_collision_2d.is_none());
        assert!(d.on_trigger_2d.is_none());
        assert!(d.on_sync_from_ecs.is_none());
        assert!(d.on_sync_to_ecs.is_none());
        assert!(d.swap_events.is_none());
        assert!(d.begin_script_frame.is_none());
        assert!(d.end_script_frame.is_none());
    }

    #[test]
    fn dispatcher_can_set_callbacks() {
        unsafe extern "C" fn dummy_start(_gc: u64, _e: u64) {}
        unsafe extern "C" fn dummy_update(_gc: u64, _e: u64, _dt: f32) {}
        unsafe extern "C" fn dummy_collision_3d(
            _gc: u64,
            _e: u64,
            _other: u64,
            _kind: u8,
            _contacts: *const u8,
            _len: i32,
            _impulse: f32,
        ) {
        }
        unsafe extern "C" fn dummy_collision_2d(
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
        unsafe extern "C" fn dummy_trigger_3d(_gc: u64, _e: u64, _other: u64, _kind: u8) {}
        unsafe extern "C" fn dummy_trigger_2d(_gc: u64, _e: u64, _other: u64, _kind: u8) {}

        let mut d = ScriptDispatcher::new();
        d.on_start = Some(dummy_start);
        d.on_update = Some(dummy_update);
        d.on_collision_3d = Some(dummy_collision_3d);
        d.on_trigger_3d = Some(dummy_trigger_3d);
        d.on_collision_2d = Some(dummy_collision_2d);
        d.on_trigger_2d = Some(dummy_trigger_2d);

        assert!(d.on_start.is_some());
        assert!(d.on_update.is_some());
        assert!(d.on_collision_3d.is_some());
        assert!(d.on_trigger_3d.is_some());
        assert!(d.on_collision_2d.is_some());
        assert!(d.on_trigger_2d.is_some());
    }
}
