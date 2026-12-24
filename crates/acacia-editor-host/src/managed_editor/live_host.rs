use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::{Rc, Weak},
};

use crate::{editor_services::EditorServices, render_coordinator::tick::EditorSurfaceMetrics};
use acacia_editor::host::EditorHost;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostResponse, callback::CallbackResponse};
mod rust;
pub(crate) use rust::{dispatch as rust_dispatch, linked_dispatch, native_dispatch};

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

/// The host dispatch callback the managed editor host calls.
type HostDispatchFn = unsafe extern "C" fn(*const u8, i32, *mut u8, i32) -> i32;
/// The report callback the managed editor reports call.
type HostReportFn = unsafe extern "C" fn(i32, *const u8, i32);
/// The reader the managed `PluginError` reads plugin errors through, since the
/// editor does not export the engine's symbols.
type PluginLastErrorFn = extern "C" fn() -> *const u8;
type PluginCheckExportFn = unsafe extern "C" fn(*const u8, usize, *const u8, usize, *const u8, usize) -> i32;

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
