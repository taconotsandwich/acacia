use std::fmt;
use std::path::Path;
use std::{cell::Cell, marker::PhantomData, rc::Rc};

use acacia_dylib::{DynamicLibrary, DylibError};
use serde_json::{Value, json};

use crate::native::{ABI_VERSION, EditorExchangeError, HostDispatch, PluginDispatch, exchange};

/// Why loading or calling a compiled Rust editor plugin image failed.
#[derive(Debug)]
pub enum EditorImageError {
    LoadLibrary(DylibError),
    MissingSymbol {
        symbol: &'static str,
        source: DylibError,
    },
    UnsupportedAbi {
        actual: u32,
        expected: u32,
    },
    SessionAlreadyOwned,
    SessionNotInitialized,
    EncodeRequest(serde_json::Error),
    Exchange(EditorExchangeError),
    DecodeResponse(serde_json::Error),
    ImageReported(String),
}

impl fmt::Display for EditorImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LoadLibrary(error) => fmt::Display::fmt(error, f),
            Self::MissingSymbol { symbol, source } => {
                write!(f, "Rust editor image symbol '{symbol}' is unavailable: {source}")
            }
            Self::UnsupportedAbi { actual, expected } => {
                write!(
                    f,
                    "Rust editor image ABI: unsupported version {actual}; expected {expected}"
                )
            }
            Self::SessionAlreadyOwned => f.write_str("This Rust editor image already owns a session"),
            Self::SessionNotInitialized => f.write_str("This Rust editor image has no initialized session"),
            Self::EncodeRequest(error) => fmt::Display::fmt(error, f),
            Self::Exchange(error) => fmt::Display::fmt(error, f),
            Self::DecodeResponse(error) => fmt::Display::fmt(error, f),
            Self::ImageReported(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for EditorImageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::LoadLibrary(error) => Some(error),
            Self::MissingSymbol { source, .. } => Some(source),
            Self::EncodeRequest(error) | Self::DecodeResponse(error) => Some(error),
            Self::Exchange(error) => Some(error),
            Self::UnsupportedAbi { .. }
            | Self::SessionAlreadyOwned
            | Self::SessionNotInitialized
            | Self::ImageReported(_) => None,
        }
    }
}

impl From<EditorExchangeError> for EditorImageError {
    fn from(error: EditorExchangeError) -> Self {
        Self::Exchange(error)
    }
}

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
    pub unsafe fn load(path: &Path) -> Result<Self, EditorImageError> {
        // SAFETY: The caller guarantees a generated editor-only image.
        let library = unsafe { DynamicLibrary::load(path) }.map_err(|source| {
            EditorImageError::LoadLibrary(DylibError::LoadFailed {
                path: path.to_path_buf(),
                source,
            })
        })?;
        // SAFETY: The generated wrapper exports this exact version signature.
        let version = unsafe { library.symbol_value::<unsafe extern "C" fn() -> u32>(b"acacia_editor_plugin_abi\0") }
            .map_err(|source| EditorImageError::MissingSymbol {
                symbol: "acacia_editor_plugin_abi",
                source: DylibError::SymbolLookupFailed {
                    library: path.display().to_string(),
                    symbol: "acacia_editor_plugin_abi".to_owned(),
                    source,
                },
            })?;
        // SAFETY: The symbol's signature is fixed by the generated wrapper;
        // its library remains live in this scope.
        require_abi(unsafe { version() })?;
        // SAFETY: The checked ABI version defines PluginDispatch exactly.
        let dispatch = unsafe { library.symbol_value(b"acacia_editor_plugin_dispatch\0") }.map_err(|source| {
            EditorImageError::MissingSymbol {
                symbol: "acacia_editor_plugin_dispatch",
                source: DylibError::SymbolLookupFailed {
                    library: path.display().to_string(),
                    symbol: "acacia_editor_plugin_dispatch".to_owned(),
                    source,
                },
            }
        })?;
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
    ) -> Result<Value, EditorImageError> {
        match operation {
            "initialize" => {
                if self.session.get() != SessionState::Prepared {
                    return Err(EditorImageError::SessionAlreadyOwned);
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
                return Err(EditorImageError::SessionNotInitialized);
            }
            _ => {}
        }
        let result = self.exchange(operation, arguments, host.map(|callback| callback.0));
        if operation == "shutdown" || (operation == "initialize" && result.is_err()) {
            self.session.set(SessionState::Prepared);
        }
        result
    }

    fn exchange(&self, operation: &str, arguments: Value, host: Option<HostDispatch>) -> Result<Value, EditorImageError> {
        let request = serde_json::to_vec(&json!({"operation": operation, "arguments": arguments}))
            .map_err(EditorImageError::EncodeRequest)?;
        let dispatch = |request, length, output, capacity| {
            // SAFETY: exchange supplies valid request/output buffers. The
            // verified function pointer cannot outlive our retained library.
            unsafe { (self.dispatch)(request, length, output, capacity, host) }
        };
        // SAFETY: The generated dispatch implements the two-phase exchange
        // contract, and this image is confined to its owning thread.
        let response = unsafe { exchange(&request, dispatch) }?;
        let response: Value = serde_json::from_slice(&response).map_err(EditorImageError::DecodeResponse)?;
        match response["error"].as_str() {
            Some(error) => Err(EditorImageError::ImageReported(error.to_owned())),
            None => Ok(response["value"].clone()),
        }
    }
}

impl Drop for LoadedEditorImage {
    fn drop(&mut self) {
        let _ = self.call("shutdown", Value::Null, None);
    }
}

fn require_abi(actual: u32) -> Result<(), EditorImageError> {
    if actual != ABI_VERSION {
        return Err(EditorImageError::UnsupportedAbi {
            actual,
            expected: ABI_VERSION,
        });
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/host.rs"]
mod tests;
