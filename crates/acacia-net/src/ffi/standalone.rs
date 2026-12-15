use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use acacia_scripting_core::abi::{ArgError, Out};
#[cfg(feature = "quic")]
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::error_buffer::set_last_error;

use super::net_status;
#[cfg(feature = "quic")]
use super::quic::acacia_net_quic_listen_authenticated;
use super::support::{bad_arg, reject_managed_play_service_start, status_invalid, status_ok};
#[cfg(feature = "quic")]
use super::{FfiByteSlice, FfiJoinTicketValidator};

// ---------------------------------------------------------------------------
// W8.5 fix A2: standalone bootstrap
// ---------------------------------------------------------------------------
//
// Until W8.5, every FFI entry-point required the thread-local world pointer
// to be set by `acacia-runtime`. Tools / samples / integration tests that
// only want to exercise the networking surface had no way in -- the bare
// dotnet test host triggered `WorldUnavailable (111)` on every call.
//
// `acacia_net_standalone_create` builds a private `App` with `NetPlugin`,
// stores it in a creator-thread registry, sets the thread-local world pointer
// to its `World`, and returns a process-unique opaque registry ID.
// `acacia_net_standalone_tick` drives `App::update_guarded()`.
// `acacia_net_standalone_destroy` clears the thread-local pointer and drops
// the App only when called from the creator thread.
//
// The standalone session is intended for harnesses; production games
// continue to drive the engine runtime which manages the world pointer
// via its existing path.

use acacia_app::App;
use acacia_scripting_core::ffi::world_ptr::InstalledWorld;
use std::cell::RefCell;

mod teardown;

#[cfg(all(test, feature = "quic"))]
#[path = "../tests/ffi/standalone/mod.rs"]
mod tests;

pub use teardown::acacia_net_standalone_destroy;
pub(super) use teardown::stop_and_destroy_all_standalone_sessions;

/// Process-wide monotonically allocated registry identity. IDs are never raw
/// addresses and are never intentionally reused, so stale values cannot alias
/// a later allocation during a process lifetime.
pub(super) static NEXT_STANDALONE_SESSION_ID: AtomicU64 = AtomicU64::new(1);
pub(super) static ACTIVE_STANDALONE_SESSION_COUNT: AtomicU64 = AtomicU64::new(0);
pub(super) static STANDALONE_SESSION_INVARIANT_BROKEN: AtomicBool = AtomicBool::new(false);
pub(super) static STANDALONE_LIFECYCLE_GATE: Mutex<()> = Mutex::new(());

thread_local! {
    /// Standalone Apps are deliberately stored in a creator-thread registry.
    /// `App` need not be `Send`, arbitrary integers are only map keys, and a
    /// foreign thread can neither access nor free another thread's session.
    pub(super) static STANDALONE_SESSIONS: StandaloneSessionRegistry =
        StandaloneSessionRegistry::default();
}

#[derive(Default)]
pub(super) struct StandaloneSessionRegistry(RefCell<Option<(u64, StandaloneSession)>>);

impl std::ops::Deref for StandaloneSessionRegistry {
    type Target = RefCell<Option<(u64, StandaloneSession)>>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Drop for StandaloneSessionRegistry {
    fn drop(&mut self) {
        let Some((handle, session)) = self.0.get_mut().take() else {
            return;
        };
        let mut failures = Vec::new();
        shutdown_and_drop_standalone_session(handle, session, &mut failures);
        if !failures.is_empty() {
            tracing::error!(
                error = %failures.join("; "),
                "standalone sessions failed creator-thread exit cleanup"
            );
        }
    }
}

/// Registry-owned standalone `App` + thread-local world-pointer lifetime.
pub(super) struct StandaloneSession {
    /// The boxed App, installed so its world stays this thread's script world
    /// between FFI calls.
    pub(super) app: InstalledWorld<App>,
    pub(super) creator_thread: std::thread::ThreadId,
    /// A guarded tick panic leaves the world in an unspecified state. Keep the
    /// session registered for creator-thread teardown, but never drive it
    /// again after the first failure.
    pub(super) tick_failure: Option<String>,
    _active_lease: ActiveStandaloneSessionLease,
}

fn standalone_world(app: &mut App) -> &mut acacia_ecs::World {
    &mut app.world
}

impl StandaloneSession {
    pub(super) fn new(app: Box<App>) -> Result<Self, Box<App>> {
        let app = InstalledWorld::install(app, standalone_world)?;
        match ActiveStandaloneSessionLease::acquire() {
            Ok(active_lease) => Ok(Self::with_lease(app, active_lease)),
            Err(()) => Err(app
                .into_owner()
                .unwrap_or_else(|_| panic!("a just installed standalone world is unborrowed"))),
        }
    }

    fn with_lease(app: InstalledWorld<App>, active_lease: ActiveStandaloneSessionLease) -> Self {
        Self {
            app,
            creator_thread: std::thread::current().id(),
            tick_failure: None,
            _active_lease: active_lease,
        }
    }
}

struct ActiveStandaloneSessionLease;

impl ActiveStandaloneSessionLease {
    fn acquire() -> Result<Self, ()> {
        if STANDALONE_SESSION_INVARIANT_BROKEN.load(Ordering::SeqCst) {
            return Err(());
        }
        if ACTIVE_STANDALONE_SESSION_COUNT
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |active| active.checked_add(1))
            .is_err()
        {
            STANDALONE_SESSION_INVARIANT_BROKEN.store(true, Ordering::SeqCst);
            return Err(());
        }
        Ok(Self)
    }
}

impl Drop for ActiveStandaloneSessionLease {
    fn drop(&mut self) {
        if ACTIVE_STANDALONE_SESSION_COUNT
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |active| active.checked_sub(1))
            .is_err()
        {
            STANDALONE_SESSION_INVARIANT_BROKEN.store(true, Ordering::SeqCst);
            tracing::error!("standalone network session count invariant was violated");
        }
    }
}

pub(super) fn next_standalone_session_id() -> u64 {
    loop {
        let id = NEXT_STANDALONE_SESSION_ID.fetch_add(1, Ordering::Relaxed);
        if id != 0 {
            return id;
        }
    }
}

fn take_standalone_session(handle: u64) -> Result<StandaloneSession, u32> {
    if handle == 0 {
        return Err(status_invalid("standalone: session handle is zero"));
    }
    STANDALONE_SESSIONS.with(|sessions| {
        let mut session = sessions.borrow_mut();
        if session
            .as_ref()
            .is_some_and(|(registered_handle, _)| *registered_handle == handle)
        {
            return Ok(session.take().expect("matching standalone session exists").1);
        }
        Err(status_invalid(
            "standalone: unknown, stale, or non-creator-thread session handle",
        ))
    })
}

pub(super) fn restore_standalone_session(handle: u64, session: StandaloneSession) {
    STANDALONE_SESSIONS.with(|sessions| {
        let previous = sessions.borrow_mut().replace((handle, session));
        debug_assert!(previous.is_none());
    });
}

pub(super) fn begin_managed_play_session() -> Result<bool, acacia_scripting_core::ManagedPlayError> {
    let _lifecycle = STANDALONE_LIFECYCLE_GATE.lock().map_err(|_| {
        acacia_scripting_core::ManagedPlayError::HookFailed("standalone network lifecycle gate is poisoned".to_string())
    })?;
    if STANDALONE_SESSION_INVARIANT_BROKEN.load(Ordering::SeqCst) {
        return Err(acacia_scripting_core::ManagedPlayError::HookFailed(
            "standalone network session accounting invariant is broken".to_string(),
        ));
    }
    let previously_blocked = acacia_scripting_core::dispatch::try_begin_managed_play_and_block_service_starts()
        .ok_or(acacia_scripting_core::ManagedPlayError::GenerationAlreadyActive)?;
    let active = ACTIVE_STANDALONE_SESSION_COUNT.load(Ordering::SeqCst);
    if STANDALONE_SESSION_INVARIANT_BROKEN.load(Ordering::SeqCst) {
        acacia_scripting_core::dispatch::cancel_managed_play_start(previously_blocked);
        return Err(acacia_scripting_core::ManagedPlayError::HookFailed(
            "standalone network session accounting invariant is broken".to_string(),
        ));
    }
    if active == 0 {
        Ok(previously_blocked)
    } else {
        acacia_scripting_core::dispatch::cancel_managed_play_start(previously_blocked);
        Err(acacia_scripting_core::ManagedPlayError::HookFailed(format!(
            "managed play cannot begin while {active} standalone network session(s) are active"
        )))
    }
}

pub(super) fn finish_managed_play_session() {
    let _lifecycle = STANDALONE_LIFECYCLE_GATE
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    acacia_scripting_core::dispatch::finish_managed_play();
}

/// Makes managed play and standalone sessions mutually exclusive: managed play
/// admission and teardown go through the standalone session accounting.
pub fn register() {
    acacia_scripting_core::dispatch::install_managed_play_hooks(acacia_scripting_core::dispatch::ManagedPlayHooks {
        begin: begin_managed_play_session,
        finish: finish_managed_play_session,
        stop_sessions: stop_and_destroy_all_standalone_sessions,
    });
}

fn standalone_panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&'static str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "panic with non-string payload".to_string()
    }
}

pub(super) fn shutdown_and_drop_standalone_session(
    handle: u64,
    mut session: StandaloneSession,
    failures: &mut Vec<String>,
) {
    if !session.app.try_uninstall() {
        failures.push(format!(
            "standalone session {handle} world context remained borrowed during terminal cleanup"
        ));
        STANDALONE_SESSION_INVARIANT_BROKEN.store(true, Ordering::SeqCst);
        std::mem::forget(session);
        return;
    }
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        session
            .app
            .with_owner(|app| app.shutdown())
            .expect("an uninstalled standalone App is lent at once")
    })) {
        Ok(Ok(())) => {}
        Ok(Err(error)) => failures.push(format!("standalone session {handle} App shutdown failed: {error}")),
        Err(payload) => failures.push(format!(
            "standalone session {handle} App shutdown panicked: {}",
            standalone_panic_message(payload)
        )),
    }
    if let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(session))) {
        failures.push(format!(
            "standalone session {handle} App drop panicked: {}",
            standalone_panic_message(payload)
        ));
    }
}

/// Bootstrap an idle standalone networking session. On success returns a
/// handle via `out_handle` and sets the thread-local world pointer. Call an
/// authenticated QUIC entry point to start its client or server transport.
///
/// Calling this from a thread that already has a world pointer installed
/// returns `net_status::Conflict` and does not allocate.
///
/// A returned non-zero handle may subsequently be used only on the thread that
/// made this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_standalone_create(out_handle: Out<'_, u64>) -> u32 {
    acacia_scripting_core::abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if out_handle.is_null() {
                return bad_arg("out_handle", ArgError::Null { len: None });
            }
            let mut out_handle = out_handle;
            out_handle.reborrow().write(0);
            let _lifecycle = match STANDALONE_LIFECYCLE_GATE.lock() {
                Ok(guard) => guard,
                Err(_) => return status_invalid("standalone network lifecycle gate is poisoned"),
            };
            if acacia_scripting_core::dispatch::managed_play_active() {
                set_last_error("standalone network sessions are unavailable during managed play");
                return net_status::Conflict;
            }
            if let Some(code) = reject_managed_play_service_start() {
                return code;
            }
            use crate::core::plugin::NetPlugin;

            let plugin = NetPlugin::new().same_thread();
            let mut app = Box::new(App::new());
            app.add_plugin(plugin);

            let session = match StandaloneSession::new(app) {
                Ok(session) => session,
                Err(mut app) => {
                    let mut cleanup_failures = Vec::new();
                    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.shutdown())) {
                        Ok(Ok(())) => {}
                        Ok(Err(error)) => {
                            cleanup_failures.push(format!("App shutdown failed: {error}"));
                        }
                        Err(payload) => cleanup_failures
                            .push(format!("App shutdown panicked: {}", standalone_panic_message(payload))),
                    }
                    if let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(app))) {
                        cleanup_failures.push(format!("App drop panicked: {}", standalone_panic_message(payload)));
                    }
                    let accounting_broken = STANDALONE_SESSION_INVARIANT_BROKEN.load(Ordering::SeqCst);
                    let failure = if accounting_broken {
                        "standalone network session accounting invariant is broken"
                    } else {
                        "standalone: thread-local world pointer is already active"
                    };
                    if cleanup_failures.is_empty() {
                        set_last_error(failure);
                        return if accounting_broken {
                            net_status::Transport
                        } else {
                            net_status::Conflict
                        };
                    }
                    set_last_error(&format!(
                        "{failure}; failed-create cleanup: {}",
                        cleanup_failures.join("; ")
                    ));
                    return net_status::Transport;
                }
            };

            let handle = next_standalone_session_id();
            STANDALONE_SESSIONS.with(|sessions| {
                let previous = sessions.borrow_mut().replace((handle, session));
                debug_assert!(previous.is_none());
            });
            out_handle.write(handle);
            status_ok()
        },
    )
}

/// The two outputs of a standalone QUIC server bootstrap.
#[cfg(feature = "quic")]
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FfiStandaloneQuicServer {
    /// The standalone session ID, zero when no session is owned.
    pub handle: u64,
    /// The validator lease ID, zero when no lease is held.
    pub validator_lease: u64,
}

/// Bootstrap a standalone QUIC server with an explicit DER identity.
///
/// `out_server` is required. It is zeroed first and then receives the session
/// handle and the validator lease. When the listen fails after the session
/// was created, the session is destroyed and the handle stays non-zero only
/// if that cleanup failed.
///
/// # Safety
///
/// All pointers, lengths, the validator callback, and its context follow
/// [`acacia_net_quic_listen_authenticated`].
#[cfg(feature = "quic")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_standalone_create_quic_server_authenticated(
    addr_ptr: *const u8,
    addr_len: i32,
    certificates: *const FfiByteSlice,
    certificate_count: i32,
    private_key_ptr: *const u8,
    private_key_len: i32,
    validator: Option<FfiJoinTicketValidator>,
    validator_context: usize,
    out_server: Out<'_, FfiStandaloneQuicServer>,
) -> u32 {
    acacia_scripting_core::abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if out_server.is_null() {
                return bad_arg("out_server", ArgError::Null { len: None });
            }
            let mut out_server = out_server;
            out_server.reborrow().write(FfiStandaloneQuicServer::default());
            let mut handle = 0;
            let create_status = acacia_net_standalone_create(Out::from(&mut handle));
            if create_status != status_ok() {
                return create_status;
            }
            let mut validator_lease = 0;
            // SAFETY: the inputs follow the listen contract, forwarded from this
            // function's own.
            let listen_status = unsafe {
                acacia_net_quic_listen_authenticated(
                    addr_ptr,
                    addr_len,
                    certificates,
                    certificate_count,
                    private_key_ptr,
                    private_key_len,
                    validator,
                    validator_context,
                    Out::from(&mut validator_lease),
                )
            };
            if listen_status != status_ok() {
                let listen_error = peek_last_error();
                let destroy_status = acacia_net_standalone_destroy(Some(&mut handle));
                let destroy_error = peek_last_error();
                if destroy_status == status_ok() {
                    if listen_error.is_empty() {
                        set_last_error(&format!("standalone QUIC listen failed with status {listen_status}"));
                    } else {
                        set_last_error(&listen_error);
                    }
                } else {
                    let listen_detail = if listen_error.is_empty() {
                        format!("status {listen_status}")
                    } else {
                        listen_error
                    };
                    let destroy_detail = if destroy_error.is_empty() {
                        format!("status {destroy_status}")
                    } else {
                        destroy_error
                    };
                    set_last_error(&format!(
                        "standalone QUIC listen failed: {listen_detail}; standalone cleanup failed: {destroy_detail}"
                    ));
                }
            }
            out_server.write(FfiStandaloneQuicServer {
                handle,
                validator_lease,
            });
            listen_status
        },
    )
}

/// Drive one schedule tick on a standalone session.
///
/// This function accepts a non-zero session ID returned by
/// [`acacia_net_standalone_create`] or
/// `acacia_net_standalone_create_quic_server_authenticated` on the current
/// thread, provided it has not been destroyed. No raw pointer is dereferenced.
/// Unknown, stale, random, and foreign-thread registry IDs are rejected with
/// `InvalidArgument`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_standalone_tick(handle: u64) -> u32 {
    acacia_scripting_core::abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            let mut session = match take_standalone_session(handle) {
                Ok(session) => session,
                Err(code) => return code,
            };
            debug_assert_eq!(session.creator_thread, std::thread::current().id());
            if let Some(error) = session.tick_failure.clone() {
                restore_standalone_session(handle, session);
                set_last_error(&error);
                return net_status::Transport;
            }
            // The world pointer is already set; App::update_guarded will see NetworkSession via
            // the TLS path the rest of the FFI uses and prevents a system panic from
            // unwinding across `extern "C"`.
            let Some(update) = session.app.with_owner(|app| app.update_guarded()) else {
                restore_standalone_session(handle, session);
                set_last_error("standalone tick found its world borrowed");
                return net_status::Conflict;
            };
            match update {
                Ok(()) => {
                    restore_standalone_session(handle, session);
                    status_ok()
                }
                Err(panic) => {
                    let mut error = format!("standalone tick failed: {panic}");
                    if error.len() > crate::core::net::NET_EVENT_DETAIL_CAPACITY {
                        let mut end = crate::core::net::NET_EVENT_DETAIL_CAPACITY;
                        while !error.is_char_boundary(end) {
                            end -= 1;
                        }
                        error.truncate(end);
                    }
                    session.tick_failure = Some(error.clone());
                    restore_standalone_session(handle, session);
                    set_last_error(&error);
                    net_status::Transport
                }
            }
        },
    )
}
