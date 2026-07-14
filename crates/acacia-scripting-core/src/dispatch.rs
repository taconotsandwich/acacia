use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex, MutexGuard,
};

use acacia_ecs::{resource::Resource, World};

static MANAGED_PLAY_SERVICE_STARTS_BLOCKED: AtomicBool = AtomicBool::new(false);
static MANAGED_PLAY_ACTIVE: AtomicBool = AtomicBool::new(false);
static MANAGED_PLAY_SERVICE_START_GATE: Mutex<()> = Mutex::new(());

pub struct ManagedPlayServiceStartAdmission {
    _guard: MutexGuard<'static, ()>,
}

pub fn enter_managed_play_service_start() -> Result<ManagedPlayServiceStartAdmission, String> {
    let guard = MANAGED_PLAY_SERVICE_START_GATE
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    if MANAGED_PLAY_SERVICE_STARTS_BLOCKED.load(Ordering::SeqCst) {
        return Err("service starts are blocked during managed play administration".to_string());
    }
    Ok(ManagedPlayServiceStartAdmission { _guard: guard })
}

pub fn try_begin_managed_play_and_block_service_starts() -> Option<bool> {
    let _guard = MANAGED_PLAY_SERVICE_START_GATE
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    if MANAGED_PLAY_ACTIVE
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return None;
    }
    let previously_blocked = MANAGED_PLAY_SERVICE_STARTS_BLOCKED.swap(true, Ordering::SeqCst);
    Some(previously_blocked)
}

pub fn cancel_managed_play_start(previously_blocked: bool) {
    let _guard = MANAGED_PLAY_SERVICE_START_GATE
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    MANAGED_PLAY_ACTIVE.store(false, Ordering::SeqCst);
    MANAGED_PLAY_SERVICE_STARTS_BLOCKED.store(previously_blocked, Ordering::SeqCst);
}

pub fn block_managed_play_service_starts() {
    let _guard = MANAGED_PLAY_SERVICE_START_GATE
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    MANAGED_PLAY_SERVICE_STARTS_BLOCKED.store(true, Ordering::SeqCst);
}

pub fn allow_managed_play_service_starts() {
    let _guard = MANAGED_PLAY_SERVICE_START_GATE
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    MANAGED_PLAY_SERVICE_STARTS_BLOCKED.store(false, Ordering::SeqCst);
}

pub fn managed_play_service_starts_blocked() -> bool {
    MANAGED_PLAY_SERVICE_STARTS_BLOCKED.load(Ordering::SeqCst)
}

pub fn finish_managed_play() {
    let _guard = MANAGED_PLAY_SERVICE_START_GATE
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    MANAGED_PLAY_ACTIVE.store(false, Ordering::SeqCst);
}

pub fn managed_play_active() -> bool {
    MANAGED_PLAY_ACTIVE.load(Ordering::SeqCst)
}

pub type ScriptDispatchScopeFn = fn(&mut World, &mut dyn FnMut(&mut World)) -> bool;

#[derive(Clone, Copy)]
pub struct ScriptDispatchScope {
    run: ScriptDispatchScopeFn,
}

impl ScriptDispatchScope {
    pub const fn new(run: ScriptDispatchScopeFn) -> Self {
        Self { run }
    }

    pub fn run(self, world: &mut World, callback: &mut dyn FnMut(&mut World)) -> bool {
        (self.run)(world, callback)
    }
}

impl Resource for ScriptDispatchScope {}

/// The one native-to-managed script crossing.
///
/// `packet_ptr` addresses one bounded little-endian script packet and
/// `packet_len` is its full writable capacity. The callback consumes either a
/// `DISPATCH_PHASE` or `DISPATCH_CONTROL` request and overwrites the same buffer
/// with a response. Its return value must equal the response header status.
pub type ManagedScriptDispatchPacketFn =
    unsafe extern "C" fn(packet_ptr: *mut u8, packet_len: u32) -> u32;

/// Callback invoked once after node load to instantiate managed scripts authored
/// in scene/node data.
pub type ManagedPlayEnterFn = unsafe extern "C" fn(
    buf_ptr: *const u8,
    buf_len: i32,
    out_buf_ptr: *mut *mut u8,
    out_buf_len: *mut i32,
) -> i32;

/// Callback invoked when the runtime exits play mode.
pub type ManagedPlayExitFn = unsafe extern "C" fn() -> i32;

pub type ManagedPlayBeginExitFn = unsafe extern "C" fn() -> i32;

pub type ManagedPlayBeginGenerationFn = unsafe extern "C" fn() -> i32;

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
    pub begin_generation: ManagedPlayBeginGenerationFn,
    pub begin_exit: ManagedPlayBeginExitFn,
    pub exit: ManagedPlayExitFn,
    pub free: ManagedPlayFreeFn,
    /// Present for CoreCLR/NativeAOT play sessions. Explicitly `None` only for
    /// hosts that do not own native project-renderer merging, such as web glue
    /// and minimal test dispatchers.
    pub apply_project_renderer: Option<ManagedApplyProjectRendererFn>,
}

impl Resource for ManagedPlayDispatcher {}

/// Holds managed-side callback function pointers. Set once during plugin
/// initialisation by the managed runtime.
pub struct ScriptDispatcher {
    /// The single reverse packet crossing for every phase and control event.
    pub dispatch_packet: Option<ManagedScriptDispatchPacketFn>,
}

impl ScriptDispatcher {
    pub fn new() -> Self {
        Self {
            dispatch_packet: None,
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
        assert!(d.dispatch_packet.is_none());
    }

    #[test]
    fn dispatcher_default_matches_new() {
        let d: ScriptDispatcher = Default::default();
        assert!(d.dispatch_packet.is_none());
    }

    #[test]
    fn dispatcher_can_set_callbacks() {
        unsafe extern "C" fn dummy_packet(_packet: *mut u8, _packet_len: u32) -> u32 {
            0
        }
        let mut d = ScriptDispatcher::new();
        d.dispatch_packet = Some(dummy_packet);

        assert!(d.dispatch_packet.is_some());
    }
}
