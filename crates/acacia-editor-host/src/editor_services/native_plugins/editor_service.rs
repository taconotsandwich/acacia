//! The `acacia.editor` service: what a native plugin can do in the editor process.
//!
//! A plugin registers what it offers during `load`, and it stays registered until
//! the plugin unloads. It calls the editor once it runs, from an event or a command.
//! Everything else fails with a reason rather than reaching the editor from the wrong
//! moment or the wrong thread.

use std::{
    cell::RefCell,
    ffi::{CStr, CString, c_char, c_void},
    rc::Rc,
};

use acacia_dylib::{EDITOR_FAILED, EditorCommandFn, EditorEventFn, EditorService, PLUGIN_OK};
use acacia_editor_protocol::events::EditorEventKind;
use acacia_script_manifest::editor::{CommandDeclaration, ManagedEditorDeclarations, MenuItemDeclaration};

use crate::editor_events::EditorEvent;

static EDITOR: EditorService = EditorService {
    subscribe,
    add_command,
    call,
};

pub(super) fn offer() {
    acacia_dylib::register_service(
        acacia_dylib::EDITOR_SERVICE,
        acacia_dylib::EDITOR_SERVICE_VERSION,
        &EDITOR,
    );
}

struct Subscription {
    plugin: String,
    kind: String,
    callback: EditorEventFn,
    user: *mut c_void,
}

struct Command {
    plugin: String,
    id: String,
    menu_path: Option<String>,
    run: EditorCommandFn,
    user: *mut c_void,
}

#[derive(Default)]
struct Registrations {
    subscriptions: Vec<Subscription>,
    commands: Vec<Command>,
}

/// What the running plugins registered.
#[derive(Clone, Default)]
pub(crate) struct PluginCallbacks(Rc<RefCell<Registrations>>);

impl PluginCallbacks {
    pub(super) fn forget(&self, plugin: &str) {
        let mut registrations = self.0.borrow_mut();
        registrations
            .subscriptions
            .retain(|subscription| subscription.plugin != plugin);
        registrations.commands.retain(|command| command.plugin != plugin);
    }

    pub(crate) fn has_subscriptions(&self) -> bool {
        !self.0.borrow().subscriptions.is_empty()
    }

    pub(crate) fn has_subscribers(&self, kind: EditorEventKind) -> bool {
        let wire = kind.as_str();
        self.0
            .borrow()
            .subscriptions
            .iter()
            .any(|subscription| subscription.kind == wire)
    }

    /// Tell the plugins about `event`. A callback may call back into the editor, so
    /// nothing stays borrowed while it runs.
    pub(crate) fn raise(&self, event: &EditorEvent) {
        let callbacks: Vec<_> = self
            .0
            .borrow()
            .subscriptions
            .iter()
            .filter(|subscription| subscription.kind == event.kind())
            .map(|subscription| (subscription.callback, subscription.user))
            .collect();
        if callbacks.is_empty() {
            return;
        }
        let Ok(json) = CString::new(event.to_json()) else {
            return;
        };
        for (callback, user) in callbacks {
            // SAFETY: the plugin gave this callback and its pointer, and stays
            // loaded while it is registered.
            unsafe { callback(json.as_ptr(), user) };
        }
    }

    pub(super) fn has_command(&self, id: &str) -> bool {
        self.0.borrow().commands.iter().any(|command| command.id == id)
    }

    /// Run the command `id`, if a plugin added it.
    pub(super) fn run(&self, id: &str) -> bool {
        let command = self
            .0
            .borrow()
            .commands
            .iter()
            .find(|command| command.id == id)
            .map(|command| (command.run, command.user));
        let Some((run, user)) = command else {
            return false;
        };
        // SAFETY: the plugin gave this callback and its pointer, and stays loaded
        // while it is registered.
        unsafe { run(user) };
        true
    }

    /// One declaration document for each command, so that one that clashes with
    /// other editor code can be left out alone.
    pub(super) fn command_documents(&self) -> Vec<ManagedEditorDeclarations> {
        self.0
            .borrow()
            .commands
            .iter()
            .map(|command| {
                let display_name = command
                    .menu_path
                    .as_deref()
                    .and_then(|path| path.rsplit('/').next())
                    .unwrap_or(&command.id);
                ManagedEditorDeclarations {
                    commands: vec![CommandDeclaration {
                        id: command.id.clone(),
                        display_name: display_name.to_owned(),
                        category: command.plugin.clone(),
                        description: String::new(),
                    }],
                    menu_items: command
                        .menu_path
                        .iter()
                        .map(|path| MenuItemDeclaration {
                            path: path.clone(),
                            command_id: command.id.clone(),
                            order: 0,
                        })
                        .collect(),
                    ..Default::default()
                }
            })
            .collect()
    }
}

enum Lifecycle {
    Loading { plugin: String, callbacks: PluginCallbacks },
    Unloading,
}

thread_local! {
    /// The plugin whose `load` or `unload` is running on this thread.
    static LIFECYCLE: RefCell<Option<Lifecycle>> = const { RefCell::new(None) };
    static CALL_RESULT: RefCell<CString> = RefCell::new(CString::default());
}

/// A plugin's `load` or `unload` is running until this drops.
pub(super) struct LifecycleScope;

impl LifecycleScope {
    pub(super) fn loading(plugin: &str, callbacks: &PluginCallbacks) -> Self {
        Self::enter(Lifecycle::Loading {
            plugin: plugin.to_owned(),
            callbacks: callbacks.clone(),
        })
    }

    pub(super) fn unloading() -> Self {
        Self::enter(Lifecycle::Unloading)
    }

    fn enter(lifecycle: Lifecycle) -> Self {
        LIFECYCLE.with(|current| *current.borrow_mut() = Some(lifecycle));
        Self
    }
}

impl Drop for LifecycleScope {
    fn drop(&mut self) {
        LIFECYCLE.with(|current| *current.borrow_mut() = None);
    }
}

fn registering(register: impl FnOnce(&str, &PluginCallbacks) -> Result<(), String>) -> Result<(), String> {
    LIFECYCLE.with(|current| match &*current.borrow() {
        Some(Lifecycle::Loading { plugin, callbacks }) => register(plugin, callbacks),
        _ => Err(
            "A native plugin can only register with the editor during its load, on the editor's main thread".to_owned(),
        ),
    })
}

/// # Safety
/// `text` must be null or a valid NUL-terminated string.
unsafe fn text<'a>(text: *const c_char, what: &str) -> Result<&'a str, String> {
    if text.is_null() {
        return Err(format!("The {what} is missing"));
    }
    // SAFETY: the caller guarantees a valid NUL-terminated string.
    unsafe { CStr::from_ptr(text) }
        .to_str()
        .map_err(|_| format!("The {what} is not UTF-8"))
}

/// Run one registration, leaving no panic to cross into the plugin, and report what
/// went wrong the way a plugin reads it.
fn registration(register: impl FnOnce() -> Result<(), String>) -> i32 {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(register))
        .unwrap_or_else(|_| Err("The editor panicked during a native plugin's call".to_owned()));
    match result {
        Ok(()) => PLUGIN_OK,
        Err(error) => {
            acacia_dylib::set_last_error(error);
            EDITOR_FAILED
        }
    }
}

/// # Safety
/// `kind` must be null or a valid NUL-terminated string.
unsafe extern "C" fn subscribe(kind: *const c_char, callback: Option<EditorEventFn>, user: *mut c_void) -> i32 {
    registration(|| {
        // SAFETY: the plugin's contract for this call.
        let kind = unsafe { text(kind, "event kind") }?;
        if EditorEventKind::from_wire(kind).is_none() {
            return Err(format!("'{kind}' is not an editor event"));
        }
        let callback = callback.ok_or("The event callback is missing")?;
        registering(|plugin, callbacks| {
            callbacks.0.borrow_mut().subscriptions.push(Subscription {
                plugin: plugin.to_owned(),
                kind: kind.to_owned(),
                callback,
                user,
            });
            Ok(())
        })
    })
}

/// # Safety
/// `id` must be a valid NUL-terminated string, and `menu_path` null or one.
unsafe extern "C" fn add_command(
    id: *const c_char,
    menu_path: *const c_char,
    run: Option<EditorCommandFn>,
    user: *mut c_void,
) -> i32 {
    registration(|| {
        // SAFETY: the plugin's contract for this call.
        let id = unsafe { text(id, "command id") }?;
        let menu_path = if menu_path.is_null() {
            None
        } else {
            // SAFETY: the plugin's contract for this call.
            Some(unsafe { text(menu_path, "menu path") }?.to_owned())
        };
        let run = run.ok_or("The command callback is missing")?;
        registering(|plugin, callbacks| {
            if callbacks.has_command(id) {
                return Err(format!("The command '{id}' was already added"));
            }
            callbacks.0.borrow_mut().commands.push(Command {
                plugin: plugin.to_owned(),
                id: id.to_owned(),
                menu_path,
                run,
                user,
            });
            Ok(())
        })
    })
}

/// # Safety
/// `api` must be a valid NUL-terminated string, `arguments_json` null or one, and
/// `out_json` null or writable.
unsafe extern "C" fn call(api: *const c_char, arguments_json: *const c_char, out_json: *mut *const c_char) -> i32 {
    if out_json.is_null() {
        return EDITOR_FAILED;
    }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: the plugin's contract for this call.
        unsafe { run_call(api, arguments_json) }
    }))
    .unwrap_or_else(|_| Err("The editor panicked during a native plugin's call".to_owned()));
    let (status, text) = match result {
        Ok(value) => (PLUGIN_OK, value),
        Err(error) => (EDITOR_FAILED, error),
    };
    let text = CString::new(text.replace('\0', "")).unwrap_or_default();
    CALL_RESULT.with(|slot| {
        *slot.borrow_mut() = text;
        // SAFETY: `out_json` was checked, and the plugin's contract says it is
        // writable. The text stays in place until the next call on this thread.
        unsafe { *out_json = slot.borrow().as_ptr() };
    });
    status
}

/// # Safety
/// `api` must be null or a valid NUL-terminated string, and `arguments_json` too.
unsafe fn run_call(api: *const c_char, arguments_json: *const c_char) -> Result<String, String> {
    if LIFECYCLE.with(|current| current.borrow().is_some()) {
        return Err(
            "A native plugin cannot call the editor during its load or unload; call it from an event or a command"
                .to_owned(),
        );
    }
    // SAFETY: the caller's contract.
    let api = unsafe { text(api, "API name") }?.to_owned();
    let arguments = if arguments_json.is_null() {
        serde_json::Value::Object(Default::default())
    } else {
        // SAFETY: the caller's contract.
        serde_json::from_str(unsafe { text(arguments_json, "arguments") }?)
            .map_err(|error| format!("The arguments are not JSON: {error}"))?
    };
    crate::managed_editor::live_host::native_dispatch(api, arguments).map(|value| value.to_string())
}
