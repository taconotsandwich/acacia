use std::{cell::Cell, fmt, ptr::NonNull, rc::Rc};

use acacia_editor_protocol::callback::{MAX_MESSAGE_BYTES, valid_exchange_buffers};
use serde_json::{Value, json};

use crate::{
    EditorDeclarationsError, EditorPluginSession, EditorSessionError, native::HostDispatch, plugins::PluginScope,
};

#[derive(Debug)]
enum PluginDispatchError {
    DecodeRequest(serde_json::Error),
    MissingOperation,
    Declarations(EditorDeclarationsError),
    DecodeDeclarations(serde_json::Error),
    MissingHost,
    AlreadyInitialized,
    SessionNotLoaded,
    EditorSession(EditorSessionError),
}

impl fmt::Display for PluginDispatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DecodeRequest(error) | Self::DecodeDeclarations(error) => fmt::Display::fmt(error, f),
            Self::MissingOperation => f.write_str("Missing Rust editor operation"),
            Self::Declarations(error) => fmt::Display::fmt(error, f),
            Self::MissingHost => f.write_str("Missing Rust editor host"),
            Self::AlreadyInitialized => f.write_str("The Rust editor session is already initialized"),
            Self::SessionNotLoaded => f.write_str("No Rust editor session is loaded"),
            Self::EditorSession(error) => fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for PluginDispatchError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::DecodeRequest(error) | Self::DecodeDeclarations(error) => Some(error),
            Self::Declarations(error) => Some(error),
            Self::EditorSession(error) => Some(error),
            Self::MissingOperation | Self::MissingHost | Self::AlreadyInitialized | Self::SessionNotLoaded => None,
        }
    }
}

impl From<EditorDeclarationsError> for PluginDispatchError {
    fn from(error: EditorDeclarationsError) -> Self {
        Self::Declarations(error)
    }
}

impl From<EditorSessionError> for PluginDispatchError {
    fn from(error: EditorSessionError) -> Self {
        Self::EditorSession(error)
    }
}

thread_local! {
    // Owning Rust TLS destructors pin a loaded image until thread exit.
    // These slots have no destructors: shutdown releases the session and
    // the response copy releases its buffer before the loader closes it.
    static SESSION: Cell<*const EditorPluginSession> = const { Cell::new(std::ptr::null()) };
    static RESPONSE: Cell<Option<NonNull<[u8]>>> = const { Cell::new(None) };
}

fn session() -> Option<Rc<EditorPluginSession>> {
    SESSION.with(|current| {
        let pointer = current.get();
        if pointer.is_null() {
            return None;
        }
        // SAFETY: The slot owns one Rc strong reference, installed by
        // initialize and removed by shutdown on this same thread.
        unsafe { Rc::increment_strong_count(pointer) };
        // SAFETY: The increment above supplies exactly this returned Rc.
        Some(unsafe { Rc::from_raw(pointer) })
    })
}

fn clear_session() {
    SESSION.with(|current| {
        let pointer = current.replace(std::ptr::null());
        if !pointer.is_null() {
            // SAFETY: This consumes the one Rc reference owned by the slot.
            drop(unsafe { Rc::from_raw(pointer) });
        }
    });
}

fn take_response() -> Option<Box<[u8]>> {
    RESPONSE.with(|response| {
        let pointer = response.take()?;
        // SAFETY: Each non-null pointer came from Box::into_raw below.
        // Taking it transfers its unique ownership here, including length.
        Some(unsafe { Box::from_raw(pointer.as_ptr()) })
    })
}

/// # Safety
/// Non-null buffers must be readable/writable for the declared lengths;
/// `host` must implement the host exchange ABI for this loaded session.
pub unsafe fn dispatch(
    request: *const u8,
    length: i32,
    output: *mut u8,
    capacity: i32,
    host: Option<HostDispatch>,
) -> i32 {
    if !valid_exchange_buffers(request, length, output, capacity) {
        return -1;
    }
    acacia_ffi_abi::guard_or(
        || -3,
        || {
            if length > 0 {
                drop(take_response());
                // SAFETY: The caller supplies length readable bytes; null and
                // negative/oversized lengths were rejected above.
                let Ok(bytes) = (unsafe { acacia_ffi_abi::slice(request, length) }) else {
                    return -1;
                };
                let result = serde_json::from_slice(bytes)
                    .map_err(PluginDispatchError::DecodeRequest)
                    .and_then(|request| handle(request, host));
                let value = match result {
                    Ok(value) => json!({"value": value}),
                    Err(error) => json!({"error": error.to_string()}),
                };
                let bytes = serde_json::to_vec(&value)
                    .unwrap_or_else(|_| br#"{"error":"Could not encode the Rust editor response"}"#.to_vec());
                if bytes.len() > MAX_MESSAGE_BYTES {
                    return -2;
                }
                drop(take_response());
                RESPONSE.with(|response| response.set(NonNull::new(Box::into_raw(bytes.into_boxed_slice()))));
            }
            let Some(pointer) = RESPONSE.with(Cell::get) else {
                return -2;
            };
            let required = pointer.len();
            if required == 0 {
                drop(take_response());
                return -2;
            }
            if capacity as usize >= required {
                let response = take_response().expect("the response is owned on this thread");
                // SAFETY: The caller supplies capacity writable bytes, and
                // required <= capacity. The source is our separate owned box.
                unsafe { std::ptr::copy_nonoverlapping(response.as_ptr(), output, required) };
            }
            required as i32
        },
    )
}

/// Where this image's `acacia_dylib::plugin_function` finds the plugins the editor
/// runs. It answers only during a callback from the editor, on the editor's thread.
fn plugin_function_from_host(plugin: &str, function: &str) -> Option<acacia_dylib::ExportedFunction> {
    let export = crate::EditorContext::current()
        .ok()?
        .transport(crate::native::HostRequest::PluginFunction {
            plugin: plugin.to_owned(),
            function: function.to_owned(),
        })
        .ok()?;
    Some(acacia_dylib::ExportedFunction {
        address: usize::try_from(export["address"].as_u64()?).ok()?,
        signature: export["signature"].as_str().map(str::to_owned),
    })
}

fn handle(request: Value, host: Option<HostDispatch>) -> Result<Value, PluginDispatchError> {
    let operation = request["operation"]
        .as_str()
        .ok_or(PluginDispatchError::MissingOperation)?;
    match operation {
        "declarations" => {
            let text = crate::declarations()?;
            serde_json::from_str(&text).map_err(PluginDispatchError::DecodeDeclarations)
        }
        "initialize" => {
            let host = host.ok_or(PluginDispatchError::MissingHost)?;
            if session().is_some() {
                return Err(PluginDispatchError::AlreadyInitialized);
            }
            acacia_dylib::exports::connect_function_source(plugin_function_from_host);
            let arguments = &request["arguments"];
            let project = arguments["project"].as_str().map(std::path::Path::new);
            let session = EditorPluginSession::stage(
                PluginScope::default(),
                project,
                move |request| {
                    let request = serde_json::to_vec(&request).map_err(|error| error.to_string())?;
                    let dispatch = |request, length, output, capacity| {
                        // SAFETY: Exchange supplies valid, separate buffers to
                        // the loader's host callback for the duration of this call.
                        unsafe { host(request, length, output, capacity) }
                    };
                    // SAFETY: host implements the two-phase exchange ABI and
                    // retains its response until the following copy call.
                    let bytes = unsafe { super::exchange(&request, dispatch) }.map_err(|error| error.to_string())?;
                    let response: Value = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
                    if !response["error"].is_null() {
                        return Err(response["error"]["message"]
                            .as_str()
                            .unwrap_or("Editor host failed")
                            .to_owned());
                    }
                    Ok(response["value"].clone())
                },
                &arguments["state"],
            )?;
            SESSION.with(|current| current.set(Rc::into_raw(Rc::clone(&session))));
            Ok(json!(session.start()))
        }
        "shutdown" => {
            let failures = session().map_or_else(Vec::new, |session| session.shutdown());
            clear_session();
            Ok(json!(failures))
        }
        _ => {
            let session = session().ok_or(PluginDispatchError::SessionNotLoaded)?;
            Ok(session.call(operation, &request["arguments"])?)
        }
    }
}

#[cfg(test)]
#[path = "../tests/native/plugin/mod.rs"]
mod tests;
