use acacia_editor_protocol::callback::{ExchangeError, exchange_bytes};
use serde_json::Value;

mod window_state;
pub use window_state::SavedWindow;

#[cfg(all(windows, target_env = "msvc"))]
#[doc(hidden)]
pub use acacia_ffi_abi::native_export;

pub const ABI_VERSION: u32 = 0;

/// The Rust image's host transport. Presentation carries canonical UI bytes;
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

#[doc(hidden)]
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum PresentationOperation {
    Execute { message: Vec<u8> },
    ReadActions { cursor: u64 },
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
) -> Result<Vec<u8>, String> {
    // SAFETY: Caller guarantees `dispatch` upholds the two-phase exchange contract.
    unsafe { exchange_bytes(request, dispatch) }.map_err(|error| match error {
        ExchangeError::RequestTooLarge => "Editor request is too large".into(),
        ExchangeError::InvalidSize(_) => "Editor callback returned an invalid response size".into(),
        ExchangeError::ChangedDuringCopy(_) => "Editor callback response changed during copy".into(),
    })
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
