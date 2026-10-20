use std::{cell::Cell, ptr::NonNull, rc::Rc};

use serde_json::{json, Value};

use crate::{
    native::{HostDispatch, MAX_MESSAGE_BYTES},
    EditorPluginSession,
};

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
    if length < 0
        || capacity < 0
        || length as usize > MAX_MESSAGE_BYTES
        || capacity as usize > MAX_MESSAGE_BYTES
        || (length > 0 && request.is_null())
        || (capacity > 0 && output.is_null())
    {
        return -1;
    }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if length > 0 {
            drop(take_response());
            // SAFETY: The caller supplies length readable bytes; null and
            // negative/oversized lengths were rejected above.
            let bytes = unsafe { std::slice::from_raw_parts(request, length as usize) };
            let result = serde_json::from_slice(bytes)
                .map_err(|error| error.to_string())
                .and_then(|request| handle(request, host));
            let value = match result {
                Ok(value) => json!({"value": value}),
                Err(error) => json!({"error": error}),
            };
            let bytes = serde_json::to_vec(&value).unwrap_or_else(|_| {
                br#"{"error":"Could not encode the Rust editor response"}"#.to_vec()
            });
            if bytes.len() > MAX_MESSAGE_BYTES {
                return -2;
            }
            drop(take_response());
            RESPONSE.with(|response| {
                response.set(NonNull::new(Box::into_raw(bytes.into_boxed_slice())))
            });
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
    }))
    .unwrap_or(-3)
}

fn handle(request: Value, host: Option<HostDispatch>) -> Result<Value, String> {
    let operation = request["operation"]
        .as_str()
        .ok_or("Missing Rust editor operation")?;
    match operation {
        "declarations" => {
            serde_json::from_str(&crate::declarations()?).map_err(|error| error.to_string())
        }
        "initialize" => {
            let host = host.ok_or("Missing Rust editor host")?;
            if session().is_some() {
                return Err("The Rust editor session is already initialized".into());
            }
            let session = Rc::new(EditorPluginSession::with_transport(move |request| {
                let request = serde_json::to_vec(&request).map_err(|error| error.to_string())?;
                let dispatch = |request, length, output, capacity| {
                    // SAFETY: Exchange supplies valid, separate buffers to
                    // the loader's host callback for the duration of this call.
                    unsafe { host(request, length, output, capacity) }
                };
                // SAFETY: host implements the two-phase exchange ABI and
                // retains its response until the following copy call.
                let bytes = unsafe { super::exchange(&request, dispatch) }?;
                let response: Value =
                    serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
                if !response["error"].is_null() {
                    return Err(response["error"]["message"]
                        .as_str()
                        .unwrap_or("Editor host failed")
                        .to_owned());
                }
                Ok(response["value"].clone())
            }));
            session.call("windowStage", &request["arguments"])?;
            SESSION.with(|current| current.set(Rc::into_raw(Rc::clone(&session))));
            let mut failures = session.run_hooks("codeLoaded");
            let restored = session.call("windowRestore", &Value::Null);
            match restored {
                Ok(value) => failures.extend(
                    serde_json::from_value::<Vec<String>>(value)
                        .unwrap_or_else(|error| vec![error.to_string()]),
                ),
                Err(error) => failures.push(error),
            }
            failures.extend(session.run_hooks("codeInitializing"));
            match session.call("windowResume", &Value::Null) {
                Ok(value) => failures.extend(
                    serde_json::from_value::<Vec<String>>(value)
                        .unwrap_or_else(|error| vec![error.to_string()]),
                ),
                Err(error) => failures.push(error),
            }
            failures.extend(session.enable_tools());
            Ok(json!(failures))
        }
        "shutdown" => {
            let failures = session().map_or_else(Vec::new, |session| session.shutdown());
            clear_session();
            Ok(json!(failures))
        }
        _ => {
            let session = session().ok_or("No Rust editor session is loaded")?;
            session.call(operation, &request["arguments"])
        }
    }
}

#[cfg(test)]
#[path = "../tests/native/plugin/mod.rs"]
mod tests;
