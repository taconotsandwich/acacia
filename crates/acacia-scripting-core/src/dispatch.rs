use std::sync::{
    Mutex, MutexGuard, OnceLock,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use acacia_ecs::{World, resource::Resource};

static MANAGED_PLAY_SERVICE_STARTS_BLOCKED: AtomicBool = AtomicBool::new(false);
static MANAGED_PLAY_ACTIVE: AtomicBool = AtomicBool::new(false);
static MANAGED_PLAY_SERVICE_START_GATE: Mutex<()> = Mutex::new(());

/// Error returned by managed-play admission and session-stop hooks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManagedPlayError {
    ServiceStartsBlocked,
    GenerationAlreadyActive,
    HookFailed(String),
}

impl core::fmt::Display for ManagedPlayError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::ServiceStartsBlocked => f.write_str("service starts are blocked during managed play administration"),
            Self::GenerationAlreadyActive => f.write_str("a managed play generation is already active"),
            Self::HookFailed(detail) => f.write_str(detail),
        }
    }
}

impl core::error::Error for ManagedPlayError {}

pub struct ManagedPlayServiceStartAdmission {
    _guard: MutexGuard<'static, ()>,
}

pub fn enter_managed_play_service_start() -> Result<ManagedPlayServiceStartAdmission, ManagedPlayError> {
    let guard = MANAGED_PLAY_SERVICE_START_GATE
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    if MANAGED_PLAY_SERVICE_STARTS_BLOCKED.load(Ordering::SeqCst) {
        return Err(ManagedPlayError::ServiceStartsBlocked);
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

/// Managed play admission for a package whose own sessions must never overlap
/// managed play. `begin` claims the generation through
/// `try_begin_managed_play_and_block_service_starts` and returns whether
/// service starts were already blocked; `finish` releases it through
/// `finish_managed_play`; `stop_sessions` stops and destroys those sessions.
#[derive(Clone, Copy)]
pub struct ManagedPlayHooks {
    pub begin: fn() -> Result<bool, ManagedPlayError>,
    pub finish: fn(),
    pub stop_sessions: fn(Duration) -> Result<(), ManagedPlayError>,
}

static MANAGED_PLAY_HOOKS: OnceLock<ManagedPlayHooks> = OnceLock::new();

/// Installs the hooks once per process; later installs keep the first.
pub fn install_managed_play_hooks(hooks: ManagedPlayHooks) {
    MANAGED_PLAY_HOOKS.get_or_init(|| hooks);
}

pub fn begin_managed_play_session() -> Result<bool, ManagedPlayError> {
    match MANAGED_PLAY_HOOKS.get() {
        Some(hooks) => (hooks.begin)(),
        None => try_begin_managed_play_and_block_service_starts().ok_or(ManagedPlayError::GenerationAlreadyActive),
    }
}

pub fn finish_managed_play_session() {
    match MANAGED_PLAY_HOOKS.get() {
        Some(hooks) => (hooks.finish)(),
        None => finish_managed_play(),
    }
}

pub fn stop_managed_play_sessions(timeout: Duration) -> Result<(), ManagedPlayError> {
    MANAGED_PLAY_HOOKS
        .get()
        .map_or(Ok(()), |hooks| (hooks.stop_sessions)(timeout))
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
pub type ManagedScriptDispatchPacketFn = unsafe extern "C" fn(packet_ptr: *mut u8, packet_len: u32) -> u32;

/// Callback invoked once after node load to instantiate managed scripts authored
/// in scene/node data.
pub type ManagedPlayEnterFn =
    unsafe extern "C" fn(buf_ptr: *const u8, buf_len: i32, out_buf_ptr: *mut *mut u8, out_buf_len: *mut i32) -> i32;

/// Callback invoked when the runtime exits play mode.
pub type ManagedPlayExitFn = extern "C" fn() -> i32;

pub type ManagedPlayBeginExitFn = extern "C" fn() -> i32;

pub type ManagedPlayBeginGenerationFn = extern "C" fn() -> i32;

/// Callback invoked by native code to free buffers allocated by play mode enter.
pub type ManagedPlayFreeFn = unsafe extern "C" fn(ptr: *mut u8);

/// Holds managed play-mode callback function pointers. The regular lifecycle
/// callbacks still flow through [`ScriptDispatcher`].
#[derive(Clone, Copy)]
pub struct ManagedPlayDispatcher {
    pub enter: ManagedPlayEnterFn,
    pub begin_generation: ManagedPlayBeginGenerationFn,
    pub begin_exit: ManagedPlayBeginExitFn,
    pub exit: ManagedPlayExitFn,
    pub free: ManagedPlayFreeFn,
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
        Self { dispatch_packet: None }
    }
}

impl Default for ScriptDispatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for ScriptDispatcher {}

#[cfg(test)]
#[path = "tests/dispatch/mod.rs"]
mod tests;
