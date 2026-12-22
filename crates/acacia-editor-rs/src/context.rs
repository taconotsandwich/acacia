use std::{
    cell::{Cell, RefCell},
    fmt,
    rc::Rc,
};

use acacia_editor_protocol::events::EditorEventKind;
use serde_json::Value;

/// Why subscribing to editor events failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorEventError {
    SessionUnloaded,
    SubscriptionLimitReached,
}

impl fmt::Display for EditorEventError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SessionUnloaded => f.write_str("The Rust editor session has unloaded"),
            Self::SubscriptionLimitReached => f.write_str("Too many editor event subscriptions"),
        }
    }
}

impl std::error::Error for EditorEventError {}

/// Why accessing the active [`EditorContext`] or invoking an editor route failed.
#[derive(Debug)]
pub enum EditorContextError {
    UnavailableOnThread,
    OutsideCallback,
    Events(EditorEventError),
    HostRejected(String),
    DecodeSnapSettings(Box<dyn std::error::Error + Send + Sync>),
    MissingCommandId,
    MissingCommandQuery,
    MissingWindowId,
    CommandNotExecutable { id: String },
    CommandCallback { id: String, detail: String },
    EncodeResponse(Box<dyn std::error::Error + Send + Sync>),
    WindowSessionUnavailable,
    WindowRetired,
}

impl fmt::Display for EditorContextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnavailableOnThread => f.write_str("The editor context is unavailable on this thread"),
            Self::OutsideCallback => f.write_str("The editor context is unavailable outside its callback"),
            Self::Events(error) => fmt::Display::fmt(error, f),
            Self::HostRejected(message) => f.write_str(message),
            Self::DecodeSnapSettings(error) => write!(f, "Invalid snap settings: {error}"),
            Self::MissingCommandId => f.write_str("Missing command id"),
            Self::MissingCommandQuery => f.write_str("Missing command query"),
            Self::MissingWindowId => f.write_str("Missing window id"),
            Self::CommandNotExecutable { id } => write!(f, "No executable Rust command handler for '{id}'"),
            Self::CommandCallback { id, detail } => write!(f, "Rust command '{id}' failed: {detail}"),
            Self::EncodeResponse(error) => fmt::Display::fmt(error, f),
            Self::WindowSessionUnavailable => f.write_str("The Rust window session is unavailable"),
            Self::WindowRetired => f.write_str("The Rust editor window has retired"),
        }
    }
}

impl std::error::Error for EditorContextError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Events(error) => Some(error),
            Self::DecodeSnapSettings(error) | Self::EncodeResponse(error) => Some(error.as_ref()),
            Self::UnavailableOnThread
            | Self::OutsideCallback
            | Self::HostRejected(_)
            | Self::MissingCommandId
            | Self::MissingCommandQuery
            | Self::MissingWindowId
            | Self::CommandNotExecutable { .. }
            | Self::CommandCallback { .. }
            | Self::WindowSessionUnavailable
            | Self::WindowRetired => None,
        }
    }
}

impl EditorContextError {
    pub(crate) fn from_decode_snap_settings(error: serde_json::Error) -> Self {
        Self::DecodeSnapSettings(Box::new(error))
    }

    #[cfg(feature = "plugin")]
    pub(crate) fn from_encode_response(error: serde_json::Error) -> Self {
        Self::EncodeResponse(Box::new(error))
    }
}

impl From<EditorEventError> for EditorContextError {
    fn from(error: EditorEventError) -> Self {
        Self::Events(error)
    }
}

pub struct EditorEvent {
    pub kind: EditorEventKind,
    pub(crate) data: Value,
}

impl EditorEvent {
    /// Read a string field from the event payload, when present.
    pub fn field_str(&self, name: &str) -> Option<&str> {
        self.data.get(name).and_then(Value::as_str)
    }
}

type Handler = Rc<dyn Fn(&EditorEvent)>;

struct EventState {
    active: bool,
    next_id: u64,
    handlers: Vec<(u64, EditorEventKind, Handler)>,
}

#[derive(Clone)]
pub struct EditorEvents(Rc<RefCell<EventState>>);

impl EditorEvents {
    #[cfg(feature = "plugin")]
    pub(crate) fn new() -> Self {
        Self(Rc::new(RefCell::new(EventState {
            active: true,
            next_id: 0,
            handlers: Vec::new(),
        })))
    }
}

impl EditorEvents {
    pub fn subscribe(
        &self,
        kind: EditorEventKind,
        handler: impl Fn(&EditorEvent) + 'static,
    ) -> Result<u64, EditorEventError> {
        let mut state = self.0.borrow_mut();
        if !state.active {
            return Err(EditorEventError::SessionUnloaded);
        }
        let id = state.next_id;
        state.next_id = id.checked_add(1).ok_or(EditorEventError::SubscriptionLimitReached)?;
        state.handlers.push((id, kind, Rc::new(handler)));
        Ok(id)
    }

    pub fn unsubscribe(&self, id: u64) {
        let removed = {
            let mut state = self.0.borrow_mut();
            state
                .handlers
                .iter()
                .position(|(candidate, _, _)| *candidate == id)
                .map(|index| state.handlers.remove(index))
        };
        drop(removed);
    }

    #[cfg(feature = "plugin")]
    pub(crate) fn raise(&self, event: &EditorEvent) -> Vec<String> {
        let handlers: Vec<_> = self
            .0
            .borrow()
            .handlers
            .iter()
            .filter(|(_, kind, _)| *kind == event.kind)
            .map(|(_, _, handler)| Rc::clone(handler))
            .collect();
        handlers
            .into_iter()
            .filter_map(|handler| {
                let active = self.0.borrow().active;
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if active {
                        handler(event);
                    }
                    drop(handler);
                }))
                .err()
                .map(|_| "Rust editor event handler panicked".to_owned())
            })
            .collect()
    }

    #[cfg(feature = "plugin")]
    pub(crate) fn clear(&self) -> Vec<String> {
        let handlers = {
            let mut state = self.0.borrow_mut();
            state.active = false;
            std::mem::take(&mut state.handlers)
        };
        handlers
            .into_iter()
            .filter_map(|handler| {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(handler)))
                    .err()
                    .map(|_| "Dropping a Rust editor event handler panicked".to_owned())
            })
            .collect()
    }
}

pub(crate) type Host = Rc<dyn Fn(crate::native::HostRequest) -> Result<Value, String>>;

#[derive(Clone)]
pub struct EditorContext {
    pub events: EditorEvents,
    host: Host,
    #[cfg(feature = "plugin")]
    windows: Rc<RefCell<std::rc::Weak<crate::window::Windows>>>,
    #[cfg(feature = "plugin")]
    panels: Rc<RefCell<std::rc::Weak<crate::panels::Panels>>>,
    #[cfg(feature = "plugin")]
    plugins: crate::plugins::PluginScope,
    project: Option<Rc<std::path::Path>>,
}

thread_local! {
    // Destructor-free TLS lets a retired editor image unload before this
    // thread exits. The active scope owns the pointed-to box.
    static CURRENT: Cell<*const EditorContext> = const { Cell::new(std::ptr::null()) };
}

impl EditorContext {
    pub fn set_section_enabled(&self, node: &str, section: &str, enabled: bool) -> Result<(), EditorContextError> {
        self.invoke(
            acacia_editor_protocol::routes::api::EDITOR_SESSION_INSPECTOR_SET_SECTION_ENABLED,
            serde_json::json!({"node": node, "section": section, "enabled": enabled}),
        )?;
        Ok(())
    }

    /// The root directory of the project the editor has open, or `None`
    /// when it has none.
    pub fn project_root(&self) -> Option<&std::path::Path> {
        self.project.as_deref()
    }

    pub fn current() -> Result<Self, EditorContextError> {
        CURRENT
            .with(|current| {
                let pointer = current.get();
                // SAFETY: ContextScope owns this box until it restores the
                // previous pointer, on this same thread. Null means no scope.
                unsafe { pointer.as_ref() }.cloned()
            })
            .ok_or(EditorContextError::UnavailableOnThread)
    }

    pub fn invoke(&self, route: &str, arguments: Value) -> Result<Value, EditorContextError> {
        self.check_active()?;
        #[cfg(feature = "plugin")]
        if let Some(result) = crate::session::commands::dispatch(&self.plugins, route, &arguments) {
            return result;
        }
        #[cfg(feature = "plugin")]
        if let Some(result) = crate::window::dispatch(route, &arguments) {
            return result;
        }
        self.transport(crate::native::HostRequest::Editor {
            api: route.into(),
            arguments,
        })
    }

    /// Subscribe `handler` to the session's events of `kind`. Like
    /// [`Self::invoke`], it only works inside this context's editor callback.
    pub fn subscribe(
        &self,
        kind: EditorEventKind,
        handler: impl Fn(&EditorEvent) + 'static,
    ) -> Result<u64, EditorContextError> {
        self.check_active()?;
        Ok(self.events.subscribe(kind, handler)?)
    }

    pub(crate) fn transport(&self, request: crate::native::HostRequest) -> Result<Value, EditorContextError> {
        self.check_active()?;
        (self.host)(request).map_err(EditorContextError::HostRejected)
    }

    pub(crate) fn check_active(&self) -> Result<(), EditorContextError> {
        let active = Self::current()
            .ok()
            .is_some_and(|context| Rc::ptr_eq(&context.events.0, &self.events.0));
        if !active || !self.events.0.borrow().active {
            return Err(EditorContextError::OutsideCallback);
        }
        Ok(())
    }

    #[cfg(feature = "plugin")]
    pub(crate) fn scoped(host: Host, plugins: crate::plugins::PluginScope, project: Option<&std::path::Path>) -> Self {
        Self {
            events: EditorEvents::new(),
            host,
            windows: Default::default(),
            panels: Default::default(),
            plugins,
            project: project.map(Rc::from),
        }
    }

    /// The plugins this context's session runs.
    #[cfg(feature = "plugin")]
    pub(crate) fn plugins(&self) -> &crate::plugins::PluginScope {
        &self.plugins
    }

    #[cfg(feature = "plugin")]
    pub(crate) fn set_windows(&self, windows: std::rc::Weak<crate::window::Windows>) {
        *self.windows.borrow_mut() = windows;
    }

    #[cfg(feature = "plugin")]
    pub(crate) fn set_panels(&self, panels: std::rc::Weak<crate::panels::Panels>) {
        *self.panels.borrow_mut() = panels;
    }
    #[cfg(feature = "plugin")]
    pub(crate) fn panels(&self) -> Result<Rc<crate::panels::Panels>, crate::EditorOverlayError> {
        self.check_active()?;
        self.panels
            .borrow()
            .upgrade()
            .ok_or(crate::EditorOverlayError::PanelSessionUnavailable)
    }

    #[cfg(feature = "plugin")]
    pub(crate) fn windows(&self) -> Result<Rc<crate::window::Windows>, crate::EditorWindowError> {
        self.check_active()?;
        self.windows
            .borrow()
            .upgrade()
            .ok_or(crate::EditorWindowError::SessionUnavailable)
    }

    #[cfg(feature = "plugin")]
    pub(crate) fn with<R>(&self, callback: impl FnOnce() -> R) -> R {
        let context = Box::new(self.clone());
        let previous = CURRENT.with(|current| current.replace(&*context));
        let _scope = ContextScope {
            previous,
            _context: context,
        };
        callback()
    }
}

#[cfg(feature = "plugin")]
// Only with() creates this private guard, so nested scopes are always dropped
// in call-stack order. Callers cannot retain or reorder the guards.
struct ContextScope {
    previous: *const EditorContext,
    _context: Box<EditorContext>,
}

#[cfg(feature = "plugin")]
impl Drop for ContextScope {
    fn drop(&mut self) {
        // Restore before dropping our box. An outer scope still owns its
        // previous context; no pointer escapes this thread.
        CURRENT.with(|current| current.set(self.previous));
    }
}
