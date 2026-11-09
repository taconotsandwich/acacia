use std::path::Path;
use std::{cell::Cell, marker::PhantomData, rc::Rc};

use acacia_dylib::DynamicLibrary;
use serde_json::{Value, json};

use crate::native::{ABI_VERSION, HostDispatch, PluginDispatch, exchange};

#[derive(Clone, Copy)]
pub struct EditorHostCallback(HostDispatch);

impl EditorHostCallback {
    /// # Safety
    /// The callback must implement the two-phase host exchange ABI, never
    /// unwind, and remain callable until every session using it shuts down.
    pub unsafe fn new(callback: HostDispatch) -> Self {
        Self(callback)
    }
}

pub struct LoadedEditorImage {
    dispatch: PluginDispatch,
    _library: DynamicLibrary,
    _thread: PhantomData<Rc<()>>,
    session: Cell<SessionState>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SessionState {
    Prepared,
    Running,
    Stopping,
}

impl LoadedEditorImage {
    /// # Safety
    /// The path must name an editor-only image built and validated by the
    /// project editor builder, with no game or arbitrary native library.
    pub unsafe fn load(path: &Path) -> Result<Self, String> {
        // SAFETY: The caller guarantees a generated editor-only image.
        let library = unsafe { DynamicLibrary::load(path) }.map_err(|error| error.to_string())?;
        // SAFETY: The generated wrapper exports this exact version signature.
        let version = unsafe {
            library.symbol_value::<unsafe extern "C" fn() -> u32>(b"acacia_editor_plugin_abi\0")
        }
        .map_err(|error| error.to_string())?;
        // SAFETY: The symbol's signature is fixed by the generated wrapper;
        // its library remains live in this scope.
        require_abi(unsafe { version() })?;
        // SAFETY: The checked ABI version defines PluginDispatch exactly.
        let dispatch = unsafe { library.symbol_value(b"acacia_editor_plugin_dispatch\0") }
            .map_err(|error| error.to_string())?;
        Ok(Self {
            dispatch,
            _library: library,
            _thread: PhantomData,
            session: Cell::new(SessionState::Prepared),
        })
    }

    pub fn call(
        &self,
        operation: &str,
        arguments: Value,
        host: Option<EditorHostCallback>,
    ) -> Result<Value, String> {
        match operation {
            "initialize" => {
                if self.session.get() != SessionState::Prepared {
                    return Err("This Rust editor image already owns a session".into());
                }
                self.session.set(SessionState::Running);
            }
            "shutdown" => {
                if self.session.get() != SessionState::Running {
                    return Ok(json!([]));
                }
                self.session.set(SessionState::Stopping);
            }
            "declarations" => {}
            _ if self.session.get() == SessionState::Prepared => {
                return Err("This Rust editor image has no initialized session".into());
            }
            _ => {}
        }
        let result = self.exchange(operation, arguments, host.map(|callback| callback.0));
        if operation == "shutdown" || (operation == "initialize" && result.is_err()) {
            self.session.set(SessionState::Prepared);
        }
        result
    }

    fn exchange(
        &self,
        operation: &str,
        arguments: Value,
        host: Option<HostDispatch>,
    ) -> Result<Value, String> {
        let request = serde_json::to_vec(&json!({"operation": operation, "arguments": arguments}))
            .map_err(|error| error.to_string())?;
        let dispatch = |request, length, output, capacity| {
            // SAFETY: exchange supplies valid request/output buffers. The
            // verified function pointer cannot outlive our retained library.
            unsafe { (self.dispatch)(request, length, output, capacity, host) }
        };
        // SAFETY: The generated dispatch implements the two-phase exchange
        // contract, and this image is confined to its owning thread.
        let response = unsafe { exchange(&request, dispatch) }?;
        let response: Value =
            serde_json::from_slice(&response).map_err(|error| error.to_string())?;
        match response["error"].as_str() {
            Some(error) => Err(error.to_owned()),
            None => Ok(response["value"].clone()),
        }
    }
}

impl Drop for LoadedEditorImage {
    fn drop(&mut self) {
        let _ = self.call("shutdown", Value::Null, None);
    }
}

fn require_abi(actual: u32) -> Result<(), String> {
    if actual != ABI_VERSION {
        return Err(format!(
            "Rust editor image ABI: unsupported version {actual}; expected {ABI_VERSION}"
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/host.rs"]
mod tests;
