use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::{Rc, Weak},
};

use crate::{editor_services::EditorServices, render_coordinator::tick::EditorSurfaceMetrics};
use acacia_editor::host::EditorHost;
use acacia_editor_protocol::{callback::CallbackResponse, EditorHostErrorKind, EditorHostResponse};

#[derive(Clone)]
struct HostContext {
    services: Weak<EditorServices>,
    metrics: Rc<Cell<EditorSurfaceMetrics>>,
}

thread_local! {
    static HOST: RefCell<Option<HostContext>> = const { RefCell::new(None) };
    static RESPONSE: CallbackResponse = Default::default();
}

pub(crate) struct HostScope(Option<HostContext>);

impl HostScope {
    pub(crate) fn enter(
        services: &Rc<EditorServices>,
        metrics: Rc<Cell<EditorSurfaceMetrics>>,
    ) -> Self {
        Self(HOST.with(|host| {
            host.replace(Some(HostContext {
                services: Rc::downgrade(services),
                metrics,
            }))
        }))
    }
}

impl HostScope {
    /// Run without the editor host until the scope drops, for code called
    /// while the session is borrowed: a host call then fails instead of
    /// borrowing the session again.
    pub(crate) fn detach() -> Self {
        Self(HOST.with(|host| host.replace(None)))
    }
}

impl Drop for HostScope {
    fn drop(&mut self) {
        HOST.with(|host| *host.borrow_mut() = self.0.take());
        RESPONSE.with(CallbackResponse::clear);
    }
}

/// Cuts the live host off while a component editor hook runs inside a
/// session command. The session is borrowed for the command, so the hook's
/// calls back into the editor host are refused instead of re-entering it.
/// An outer callback's response may still be in flight, so it is left alone.
pub(super) struct DetachedHostScope(Option<HostContext>);

impl DetachedHostScope {
    pub(super) fn enter() -> Self {
        Self(HOST.with(|host| host.borrow_mut().take()))
    }
}

impl Drop for DetachedHostScope {
    fn drop(&mut self) {
        HOST.with(|host| *host.borrow_mut() = self.0.take());
    }
}

pub(super) fn bind(
    runtime: &acacia_script_cs::hosting::runtime::CoreClrRuntime,
    assembly: &Path,
) -> Result<(), acacia_script_cs::hosting::runtime::ScriptingError> {
    let bind = super::bootstrap::resolve_callback::<unsafe extern "C" fn(usize)>(
        runtime,
        assembly,
        "BindStartupHost",
    )?;
    unsafe { bind(dispatch as *const () as usize) };
    Ok(())
}

unsafe extern "C" fn dispatch(
    request: *const u8,
    length: i32,
    output: *mut u8,
    capacity: i32,
) -> i32 {
    RESPONSE.with(|response| unsafe {
        response.exchange(request, length, output, capacity, |request| {
            let context = HOST.with(|host| host.borrow().clone());
            let Some((services, metrics)) = context.and_then(|context| {
                context
                    .services
                    .upgrade()
                    .map(|services| (services, context.metrics.get()))
            }) else {
                return EditorHostResponse::error(
                    EditorHostErrorKind::MissingRoute,
                    "The editor host is not available on this thread.",
                );
            };
            services.dispatch(&EditorHost, metrics, &request)
        })
    })
}

#[cfg(test)]
#[path = "../tests/managed_editor/live_host.rs"]
mod tests;
