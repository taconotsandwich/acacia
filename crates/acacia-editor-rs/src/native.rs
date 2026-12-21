use std::fmt;

use acacia_editor_protocol::callback::{ExchangeError, exchange_bytes};
use serde_json::Value;

mod dom_op;
mod window_state;
pub use dom_op::{EditorDomOp, EditorDrawItem};
pub use window_state::{SavedWindow, SavedWindowError};

/// Why a two-phase native byte exchange across the editor image ABI failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorExchangeError {
    RequestTooLarge,
    InvalidResponseSize(i32),
    ResponseChangedDuringCopy(i32),
}

impl fmt::Display for EditorExchangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RequestTooLarge => f.write_str("Editor request is too large"),
            Self::InvalidResponseSize(size) => write!(f, "Editor callback returned an invalid response size ({size})"),
            Self::ResponseChangedDuringCopy(size) => {
                write!(f, "Editor callback response changed during copy ({size})")
            }
        }
    }
}

impl std::error::Error for EditorExchangeError {}

impl From<ExchangeError> for EditorExchangeError {
    fn from(error: ExchangeError) -> Self {
        match error {
            ExchangeError::RequestTooLarge => Self::RequestTooLarge,
            ExchangeError::InvalidSize(size) => Self::InvalidResponseSize(size),
            ExchangeError::ChangedDuringCopy(size) => Self::ResponseChangedDuringCopy(size),
        }
    }
}

#[cfg(all(windows, target_env = "msvc"))]
#[doc(hidden)]
pub use acacia_ffi_abi::native_export;

pub const ABI_VERSION: u32 = 0;

/// The Rust image's host transport. Presentation carries typed DOM operations;
/// editor requests keep the common editor route envelope unchanged.
#[doc(hidden)]
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum HostRequest {
    Editor {
        api: String,
        arguments: Value,
    },
    ClaimToken,
    Presentation {
        owner: GuiTarget,
        instance: u64,
        canvas: u64,
        operation: PresentationOperation,
    },
    /// A separately compiled image holds its own empty table of plugin exports, so
    /// it asks the editor for a function's address and signature.
    PluginFunction {
        plugin: String,
        function: String,
    },
}

#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum GuiTarget {
    Window { id: String },
    Overlay { viewport: String, id: String },
    SettingsPage { path: String },
    Inspector { section: String },
}

/// One wire-encoded UI event forwarded from the host presentation proxy.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PresentationUIEvent {
    pub frame: u64,
    pub sequence: u64,
    pub wire: Vec<u8>,
}

#[cfg(feature = "plugin")]
impl PresentationUIEvent {
    /// Decode the canonical `[FfiUIEvent][tail]` bytes for a canvas entity
    /// encoded as raw bits.
    pub fn decode(&self, canvas_bits: u64) -> Result<acacia_ui_api::UIEvent, acacia_ui_api::UICodecError> {
        let canvas = acacia_core::Entity::new(canvas_bits as u32, (canvas_bits >> 32) as u32);
        acacia_ui_api::event_codec::decode_ui_event(&self.wire, Some(canvas), Some(self.frame), Some(self.sequence))
    }
}

#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum PresentationOperation {
    DocumentInstance,
    Root,
    GetElement { element: u64 },
    GetElementById { id: String },
    ResolveState { name: String },
    Apply { op: EditorDomOp },
    TakeEvents,
}

pub type HostDispatch = unsafe extern "C" fn(*const u8, i32, *mut u8, i32) -> i32;
pub type PluginDispatch = unsafe extern "C" fn(*const u8, i32, *mut u8, i32, Option<HostDispatch>) -> i32;

/// Calls a two-phase byte exchange once, then copies its retained response.
///
/// # Safety
/// `dispatch` must implement the plugin exchange ABI and keep its response
/// alive until its next invocation on this thread.
pub unsafe fn exchange(
    request: &[u8],
    dispatch: impl Fn(*const u8, i32, *mut u8, i32) -> i32,
) -> Result<Vec<u8>, EditorExchangeError> {
    // SAFETY: Caller guarantees `dispatch` upholds the two-phase exchange contract.
    unsafe { exchange_bytes(request, dispatch) }.map_err(EditorExchangeError::from)
}

#[cfg(feature = "plugin")]
mod plugin;
#[cfg(feature = "plugin")]
pub use plugin::dispatch;

#[macro_export]
macro_rules! export_editor_plugin {
    () => {
        #[cfg_attr(all(windows, target_env = "msvc"), $crate::native::native_export)]
        #[unsafe(no_mangle)]
        pub extern "C" fn acacia_editor_plugin_abi() -> u32 {
            $crate::native::ABI_VERSION
        }

        /// # Safety
        /// Buffers must reference the number of bytes named by their lengths.
        #[cfg_attr(all(windows, target_env = "msvc"), $crate::native::native_export)]
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn acacia_editor_plugin_dispatch(
            request: *const u8,
            length: i32,
            output: *mut u8,
            capacity: i32,
            host: Option<$crate::native::HostDispatch>,
        ) -> i32 {
            // SAFETY: The exported entry inherits the native buffer and host
            // callback contract documented above; dispatch validates lengths.
            unsafe { $crate::native::dispatch(request, length, output, capacity, host) }
        }
    };
}
