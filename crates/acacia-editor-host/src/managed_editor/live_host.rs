use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    path::Path,
    rc::{Rc, Weak},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    task::Waker,
};

use crate::{editor_services::EditorServices, render_coordinator::tick::EditorSurfaceMetrics};
use acacia_editor::host::EditorHost;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostResponse, callback::CallbackResponse};
mod rust;
pub(crate) use rust::{linked_dispatch, native_dispatch};

struct HostContext {
    services: Weak<EditorServices>,
    metrics: Rc<Cell<EditorSurfaceMetrics>>,
}

/// What a call into the editor host reaches on this thread.
#[derive(Default)]
enum HostState {
    /// No editor session runs on this thread.
    #[default]
    Absent,
    /// The code runs inside an editor call that holds the session.
    Detached,
    Entered(HostContext),
}

const ABSENT: &str = "The editor host is not available on this thread.";
const DETACHED: &str = "The editor host is detached: this code runs inside an editor call that holds the session, \
                        so a call back into the editor is refused instead of re-entering it.";

thread_local! {
    static HOST: RefCell<HostState> = const { RefCell::new(HostState::Absent) };
    static RESPONSE: CallbackResponse = Default::default();
}

/// The live session a call into the editor host reaches and its surface
/// metrics, or the response that refuses the call and says why.
fn entered() -> Result<(Rc<EditorServices>, EditorSurfaceMetrics), EditorHostResponse> {
    HOST.with(|host| match &*host.borrow() {
        HostState::Entered(context) => context
            .services
            .upgrade()
            .map(|services| (services, context.metrics.get()))
            .ok_or_else(|| EditorHostResponse::error(EditorHostErrorKind::MissingRoute, ABSENT)),
        HostState::Detached => Err(EditorHostResponse::error(EditorHostErrorKind::MissingRoute, DETACHED)),
        HostState::Absent => Err(EditorHostResponse::error(EditorHostErrorKind::MissingRoute, ABSENT)),
    })
}

pub(crate) struct HostScope {
    previous: HostState,
    _presentation: Option<crate::presentation::PresentationBinding>,
}

impl HostScope {
    pub(crate) fn enter(services: &Rc<EditorServices>, metrics: Rc<Cell<EditorSurfaceMetrics>>) -> Self {
        Self {
            previous: HOST.with(|host| {
                host.replace(HostState::Entered(HostContext {
                    services: Rc::downgrade(services),
                    metrics,
                }))
            }),
            _presentation: Some(services.presentation().bind()),
        }
    }
}

impl HostScope {
    /// Run without the editor host until the scope drops, for code called
    /// while the session is borrowed: a host call then fails instead of
    /// borrowing the session again.
    pub(crate) fn detach() -> Self {
        Self {
            previous: HOST.with(|host| host.replace(HostState::Detached)),
            _presentation: None,
        }
    }
}

impl Drop for HostScope {
    fn drop(&mut self) {
        HOST.with(|host| *host.borrow_mut() = std::mem::take(&mut self.previous));
        RESPONSE.with(CallbackResponse::clear);
    }
}

/// Cuts the live host off while a component editor hook runs inside a
/// session command. The session is borrowed for the command, so the hook's
/// calls back into the editor host are refused instead of re-entering it.
/// An outer callback's response may still be in flight, so it is left alone.
pub(super) struct DetachedHostScope(HostState);

impl DetachedHostScope {
    pub(super) fn enter() -> Self {
        Self(HOST.with(|host| host.replace(HostState::Detached)))
    }
}

impl Drop for DetachedHostScope {
    fn drop(&mut self) {
        HOST.with(|host| *host.borrow_mut() = std::mem::take(&mut self.0));
    }
}

/// Per-session-thread waker, refresh flag and subscribed event bitmask, keyed
/// by the token each thread hands the C# editor code it loads.
struct SessionChannel {
    waker: Option<Waker>,
    refresh_due: Arc<AtomicBool>,
    event_subscriptions: Arc<AtomicU32>,
}

static SESSION_CHANNELS: Mutex<BTreeMap<u64, SessionChannel>> = Mutex::new(BTreeMap::new());

fn session_channels() -> MutexGuard<'static, BTreeMap<u64, SessionChannel>> {
    SESSION_CHANNELS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The number that names this thread to the C# editor code it loads, paired
/// with its refresh flag and event subscription bitmask. All go with the
/// thread when it ends.
struct SessionToken {
    id: u64,
    refresh_due: Arc<AtomicBool>,
    event_subscriptions: Arc<AtomicU32>,
}

impl SessionToken {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let refresh_due = Arc::new(AtomicBool::new(false));
        let event_subscriptions = Arc::new(AtomicU32::new(0));
        let replaced = session_channels().insert(
            id,
            SessionChannel {
                waker: None,
                refresh_due: Arc::clone(&refresh_due),
                event_subscriptions: Arc::clone(&event_subscriptions),
            },
        );
        drop(replaced);
        Self {
            id,
            refresh_due,
            event_subscriptions,
        }
    }
}

impl Drop for SessionToken {
    fn drop(&mut self) {
        // Taken out first, so the waker and flag are dropped with the map unlocked.
        let channel = session_channels().remove(&self.id);
        drop(channel);
    }
}

thread_local! {
    static SESSION_TOKEN: SessionToken = SessionToken::new();
}

fn session_token() -> u64 {
    SESSION_TOKEN.with(|token| token.id)
}

/// Whether C# editor code loaded by this thread recorded a write it served
/// itself since the last call, clearing the flag.
pub(crate) fn take_managed_refresh() -> bool {
    SESSION_TOKEN.with(|token| token.refresh_due.swap(false, Ordering::AcqRel))
}

/// Whether the active C# editor session on this thread currently has any
/// subscriber or open window listening for `kind`.
pub(crate) fn managed_event_subscribed(kind: acacia_editor_protocol::events::EditorEventKind) -> bool {
    SESSION_TOKEN.with(|token| (token.event_subscriptions.load(Ordering::Acquire) & kind.bit()) != 0)
}

#[cfg(test)]
pub(crate) fn notify_event_subscriptions_for_test(mask: u32) {
    set_event_subscriptions(session_token(), mask);
}

/// Have C# editor code this thread loads wake `waker` when it queues work
/// for the thread's next tick, so the thread need not tick to look for some.
pub(crate) fn set_session_waker(waker: Waker) {
    let token = session_token();
    let replaced = session_channels()
        .get_mut(&token)
        .and_then(|channel| channel.waker.replace(waker));
    drop(replaced);
}

/// The call C# editor code makes, from any thread, when it queued work for
/// the next tick of the session thread `session` names. A thread that set no
/// waker, or that ended, is not woken.
extern "C" fn wake_session(session: u64) {
    // The waker is copied out, so the wake runs with the map unlocked.
    let waker = session_channels()
        .get(&session)
        .and_then(|channel| channel.waker.clone());
    if let Some(waker) = waker {
        waker.wake();
    }
}

/// The call C# editor code makes, from any thread, when a write it serves
/// itself changes managed editor state: marks the session thread `session`
/// names for refresh and wakes it if it was sleeping.
extern "C" fn refresh_session(session: u64) {
    // Copied out first, so the store and wake run with the map unlocked.
    let target = session_channels()
        .get(&session)
        .map(|channel| (Arc::clone(&channel.refresh_due), channel.waker.clone()));
    if let Some((flag, waker)) = target {
        flag.store(true, Ordering::Release);
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

/// The call C# editor code makes when its subscribed editor event bitmask
/// changes (a handler subscribed/unsubscribed, an editor window opened/closed,
/// or the session started/retired).
extern "C" fn set_event_subscriptions(session: u64, mask: u32) {
    let target = session_channels()
        .get(&session)
        .map(|channel| (Arc::clone(&channel.event_subscriptions), channel.waker.clone()));
    let Some((subscriptions, waker)) = target else {
        return;
    };
    let console_bit = acacia_editor_protocol::events::EditorEventKind::ConsoleEntryReceived.bit();
    let had_console_subscriber = (mask & console_bit) != 0
        && session == session_token()
        && entered().ok().is_some_and(|(services, _)| {
            services.has_event_subscribers(acacia_editor_protocol::events::EditorEventKind::ConsoleEntryReceived)
        });
    let previous = subscriptions.swap(mask, Ordering::AcqRel);
    let added = mask & !previous;
    if added != 0
        && let Some(waker) = waker
    {
        waker.wake();
    }
    if session == session_token()
        && let Ok((services, _)) = entered()
    {
        if (added & console_bit) != 0 && !had_console_subscriber {
            services.seed_console_event_sequence();
        }
        if ((previous ^ mask) & acacia_editor_protocol::events::EditorEventKind::ProfilerFrameReceived.bit()) != 0 {
            services.sync_profiler_subscription();
        }
    }
}

/// The host dispatch callback the managed editor host calls.
type HostDispatchFn = unsafe extern "C" fn(*const u8, i32, *mut u8, i32) -> i32;
/// The report callback the managed editor reports call.
type HostReportFn = unsafe extern "C" fn(i32, *const u8, i32);
/// The reader the managed `PluginError` reads plugin errors through, since the
/// editor does not export the engine's symbols.
type PluginLastErrorFn = extern "C" fn() -> *const u8;
type PluginCheckExportFn = unsafe extern "C" fn(*const u8, usize, *const u8, usize, *const u8, usize) -> i32;
/// The call the managed session makes to wake or mark its session thread.
type SessionSignalFn = extern "C" fn(u64);
/// The call the managed session makes when its event subscription bitmask changes.
type SessionEventSubscriptionsFn = extern "C" fn(u64, u32);

pub(super) fn bind(
    runtime: &acacia_script_cs::hosting::runtime::CoreClrRuntime,
    assembly: &Path,
) -> Result<(), acacia_script_cs::hosting::runtime::ScriptingError> {
    let bootstrap = super::bootstrap::BOOTSTRAP_TYPE;
    // SAFETY: `EditorPluginBootstrap.BindStartupHost` takes the host dispatch
    // callback as a `delegate* unmanaged[Cdecl]` of exactly this signature.
    let bind: unsafe extern "C" fn(HostDispatchFn) =
        unsafe { runtime.get_function_pointer(assembly, bootstrap, "BindStartupHost") }?;
    // SAFETY: `dispatch` is the callback the managed host calls, with the
    // signature the binding declares.
    unsafe { bind(dispatch) };
    // SAFETY: `EditorPluginBootstrap.BindStartupWake` takes the wake and
    // refresh calls as `delegate* unmanaged[Cdecl]` of exactly this signature,
    // and the session they are called with.
    let bind_wake: unsafe extern "C" fn(SessionSignalFn, SessionSignalFn, u64) =
        unsafe { runtime.get_function_pointer(assembly, bootstrap, "BindStartupWake") }?;
    // SAFETY: `wake_session` and `refresh_session` match the signature the
    // binding declares; each takes any session token.
    unsafe { bind_wake(wake_session, refresh_session, session_token()) };
    // SAFETY: `EditorPluginBootstrap.BindStartupEventSubscriptions` takes the
    // subscription mask callback as a `delegate* unmanaged[Cdecl]` of this signature.
    let bind_subscriptions: unsafe extern "C" fn(SessionEventSubscriptionsFn) =
        unsafe { runtime.get_function_pointer(assembly, bootstrap, "BindStartupEventSubscriptions") }?;
    // SAFETY: `set_event_subscriptions` matches the signature the binding declares.
    unsafe { bind_subscriptions(set_event_subscriptions) };
    // SAFETY: `EditorPluginBootstrap.BindStartupReports` takes the report
    // callback as a `delegate* unmanaged[Cdecl]` of exactly this signature.
    let bind_reports: unsafe extern "C" fn(HostReportFn) =
        unsafe { runtime.get_function_pointer(assembly, bootstrap, "BindStartupReports") }?;
    // SAFETY: `report` is the callback the managed reports call, with the
    // signature the binding declares.
    unsafe { bind_reports(report) };
    // SAFETY: `EditorPluginBootstrap.BindPluginErrors` takes the plugin error
    // reader as a `delegate* unmanaged[Cdecl]` of exactly this signature.
    let bind_plugin_errors: unsafe extern "C" fn(PluginLastErrorFn) =
        unsafe { runtime.get_function_pointer(assembly, bootstrap, "BindPluginErrors") }?;
    // SAFETY: `acacia_plugin_last_error` is the reader the managed `PluginError`
    // calls, with the signature the binding declares.
    unsafe { bind_plugin_errors(acacia_dylib::acacia_plugin_last_error) };
    // SAFETY: `EditorPluginBootstrap.BindPluginSignatureCheck` takes the plugin
    // signature check as a `delegate* unmanaged[Cdecl]` of exactly this signature.
    let bind_signature_check: unsafe extern "C" fn(PluginCheckExportFn) =
        unsafe { runtime.get_function_pointer(assembly, bootstrap, "BindPluginSignatureCheck") }?;
    // SAFETY: `acacia_plugin_check_export` is the check the managed
    // `NativePluginSignatures` calls, with the signature the binding declares.
    unsafe { bind_signature_check(acacia_dylib::acacia_plugin_check_export) };
    Ok(())
}

/// The levels `EditorReports` sends.
const REPORT_WARNING: i32 = 1;
const REPORT_ERROR: i32 = 2;

/// What the editor code's sessions report, such as a failing hook or old
/// code that stayed loaded after a reload. It may come from any thread, so
/// it goes through the log capture, which puts it in the editor Console.
///
/// # Safety
///
/// When `message` is non-null and `length` is above zero, `message` must
/// point to `length` readable bytes that stay valid for the call. A negative
/// `length` is ignored, and a null `message` or a zero `length` reports an
/// empty message.
unsafe extern "C" fn report(level: i32, message: *const u8, length: i32) {
    let Ok(length) = usize::try_from(length) else {
        return;
    };
    let text = if message.is_null() || length == 0 {
        std::borrow::Cow::Borrowed("")
    } else {
        // SAFETY: `message` was checked non-null and `length` positive above, so this function's
        // `# Safety` contract makes `length` bytes readable for the call (`EditorReports` passes a
        // `fixed`-pinned UTF-8 array with its `Length`); they are copied out before returning.
        String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(message, length) })
    };
    if let Ok((services, _)) = entered()
        && let Ok(mut session) = services.session().try_borrow_mut()
    {
        let entry = if level == REPORT_WARNING {
            acacia_editor::state::ConsoleEntry::warn(text.into_owned(), "editor extensions")
        } else {
            acacia_editor::state::ConsoleEntry::error(text.into_owned(), "editor extensions")
        };
        session.push_console_entry(entry);
        session.publish_snapshot();
        return;
    }
    if level == REPORT_WARNING {
        tracing::warn!(target: "editor extensions", "{text}");
    } else {
        tracing::error!(target: "editor extensions", "{text}");
    }
}

/// The host dispatch callback the managed editor host calls.
///
/// # Safety
///
/// A non-null `request` must point to `length` readable bytes, and a non-null
/// `output` to `capacity` writable bytes, both valid for the call and not
/// overlapping. A negative size, or a null pointer with a nonzero size, is
/// refused with -1 before either buffer is touched.
pub(crate) unsafe extern "C" fn dispatch(request: *const u8, length: i32, output: *mut u8, capacity: i32) -> i32 {
    // SAFETY: the caller upholds this function's `# Safety` contract, which is the one `exchange`
    // requires: a readable `request` and a separate writable `output` when non-null.
    RESPONSE.with(|response| unsafe {
        response.exchange::<acacia_editor_protocol::EditorHostRequest>(request, length, output, capacity, |request| {
            match entered() {
                Ok((services, metrics)) => services.dispatch(&EditorHost, metrics, &request),
                Err(refused) => refused,
            }
        })
    })
}

#[cfg(test)]
#[path = "../tests/managed_editor/live_host.rs"]
mod tests;
