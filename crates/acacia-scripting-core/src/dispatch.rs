use acacia_ecs::resource::Resource;

/// One script's record in a phase dispatch batch, ordered by execution order.
///
/// # Layout and lifetime contract
///
/// `#[repr(C)]` and mirrored byte-for-byte by the managed `ScriptBatchEntry`
/// struct. The array passed to [`DispatchBatchFn`] is owned by the Rust caller
/// (the dispatch scratch buffer) and is valid only for the duration of the
/// single crossing; the managed side must not retain the pointer.
///
/// `blob_ptr` is the script's ECS field-blob component pointer, pre-resolved
/// on the Rust side before the crossing. It cannot dangle mid-batch because
/// the crossing runs inside the deferred-dispatch window: every structural
/// world change requested by a script callback (spawn/despawn/attach/detach)
/// is queued as a command and applied only after the crossing returns, so
/// component storage never moves while the batch is being walked. Null when
/// the script has no field blob (`flags` then carries no sync bits).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ScriptBatchEntry {
    pub gc_handle: u64,
    pub entity_bits: u64,
    pub blob_ptr: *mut u8,
    pub blob_size: u32,
    /// Bitwise OR of the `BATCH_FLAG_*` constants.
    pub flags: u32,
}

// SAFETY: `blob_ptr` is only produced and dereferenced on the single script
// dispatch thread, inside the deferred-dispatch window of one phase; the
// reusable scratch buffer holding entries is cleared before it is parked back
// in the world, so no live pointer ever crosses a thread boundary.
unsafe impl Send for ScriptBatchEntry {}
unsafe impl Sync for ScriptBatchEntry {}

/// Entry wants ECS -> managed field sync before any callback in the phase.
pub const BATCH_FLAG_SYNC_IN: u32 = 1 << 0;
/// Entry wants `Start` fired this phase (Update phase only).
pub const BATCH_FLAG_START: u32 = 1 << 1;
/// Entry wants the phase lifecycle callback (Update/FixedUpdate/LateUpdate).
pub const BATCH_FLAG_INVOKE: u32 = 1 << 2;
/// Entry wants managed -> ECS field sync after all callbacks in the phase.
pub const BATCH_FLAG_SYNC_OUT: u32 = 1 << 3;

/// `phase` discriminants for [`DispatchBatchFn`].
pub const BATCH_PHASE_UPDATE: u32 = 0;
pub const BATCH_PHASE_FIXED_UPDATE: u32 = 1;
pub const BATCH_PHASE_LATE_UPDATE: u32 = 2;

/// The single managed crossing for one script dispatch phase.
///
/// The callee walks the ordered entry array in four passes (sync-in, start,
/// phase callback, sync-out), isolates each script with the per-callback
/// guard (ordinary exceptions are logged and contained; an
/// `EngineAccessException` is reported on the fatal channel and stops the
/// batch), sets the ambient script per iteration, and brackets the whole call
/// with the managed entity frame cache. The caller brackets the crossing with
/// the deferred-dispatch window and checks the fatal channel afterwards.
pub type DispatchBatchFn =
    unsafe extern "C" fn(entries: *const ScriptBatchEntry, count: i32, phase: u32, delta_time: f32);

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
    /// The single batched crossing that carries Start/Update/FixedUpdate/
    /// LateUpdate and the per-phase field-blob sync for every live script.
    pub dispatch_batch: Option<DispatchBatchFn>,
    pub on_destroy: Option<OnDestroyFn>,
    pub on_awake: Option<OnAwakeFn>,
    pub on_enable: Option<OnEnableFn>,
    pub on_disable: Option<OnDisableFn>,
    pub on_collision_3d: Option<OnCollision3DFn>,
    pub on_trigger_3d: Option<OnTrigger3DFn>,
    pub on_collision_2d: Option<OnCollision2DFn>,
    pub on_trigger_2d: Option<OnTrigger2DFn>,
    /// Per-script ECS -> managed field sync, used outside the batched phases
    /// (script attach hydrates freshly-created managed shells).
    pub on_sync_from_ecs: Option<OnSyncFromEcsFn>,
    pub swap_events: Option<SwapEventsFn>,
    pub begin_script_frame: Option<ScriptFrameFn>,
    pub end_script_frame: Option<ScriptFrameFn>,
}

impl ScriptDispatcher {
    pub fn new() -> Self {
        Self {
            dispatch_batch: None,
            on_destroy: None,
            on_awake: None,
            on_enable: None,
            on_disable: None,
            on_collision_3d: None,
            on_trigger_3d: None,
            on_collision_2d: None,
            on_trigger_2d: None,
            on_sync_from_ecs: None,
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
        assert!(d.dispatch_batch.is_none());
        assert!(d.on_destroy.is_none());
        assert!(d.on_awake.is_none());
        assert!(d.on_enable.is_none());
        assert!(d.on_disable.is_none());
        assert!(d.on_collision_3d.is_none());
        assert!(d.on_trigger_3d.is_none());
        assert!(d.on_collision_2d.is_none());
        assert!(d.on_trigger_2d.is_none());
        assert!(d.on_sync_from_ecs.is_none());
        assert!(d.swap_events.is_none());
        assert!(d.begin_script_frame.is_none());
        assert!(d.end_script_frame.is_none());
    }

    #[test]
    fn dispatcher_default_matches_new() {
        let d: ScriptDispatcher = Default::default();
        assert!(d.dispatch_batch.is_none());
        assert!(d.on_awake.is_none());
        assert!(d.on_enable.is_none());
        assert!(d.on_disable.is_none());
        assert!(d.on_collision_3d.is_none());
        assert!(d.on_trigger_3d.is_none());
        assert!(d.on_collision_2d.is_none());
        assert!(d.on_trigger_2d.is_none());
        assert!(d.on_sync_from_ecs.is_none());
        assert!(d.swap_events.is_none());
        assert!(d.begin_script_frame.is_none());
        assert!(d.end_script_frame.is_none());
    }

    #[test]
    fn batch_entry_layout_is_ffi_stable() {
        use std::mem::{align_of, offset_of, size_of};
        // The managed ScriptBatchEntry mirrors this layout field-for-field;
        // any change here must be mirrored in dotnet/Acacia/Engine/ScriptBridge.cs.
        assert_eq!(offset_of!(ScriptBatchEntry, gc_handle), 0);
        assert_eq!(offset_of!(ScriptBatchEntry, entity_bits), 8);
        assert_eq!(offset_of!(ScriptBatchEntry, blob_ptr), 16);
        assert_eq!(
            offset_of!(ScriptBatchEntry, blob_size),
            16 + size_of::<*mut u8>()
        );
        assert_eq!(
            offset_of!(ScriptBatchEntry, flags),
            20 + size_of::<*mut u8>()
        );
        assert_eq!(align_of::<ScriptBatchEntry>(), 8);
    }

    #[test]
    fn dispatcher_can_set_callbacks() {
        unsafe extern "C" fn dummy_batch(
            _entries: *const ScriptBatchEntry,
            _count: i32,
            _phase: u32,
            _dt: f32,
        ) {
        }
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
        d.dispatch_batch = Some(dummy_batch);
        d.on_collision_3d = Some(dummy_collision_3d);
        d.on_trigger_3d = Some(dummy_trigger_3d);
        d.on_collision_2d = Some(dummy_collision_2d);
        d.on_trigger_2d = Some(dummy_trigger_2d);

        assert!(d.dispatch_batch.is_some());
        assert!(d.on_collision_3d.is_some());
        assert!(d.on_trigger_3d.is_some());
        assert!(d.on_collision_2d.is_some());
        assert!(d.on_trigger_2d.is_some());
    }
}
