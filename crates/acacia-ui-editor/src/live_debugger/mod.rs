//! Editor Play UI Live Debugger model and managed window presentation.

#[cfg(feature = "host")]
pub mod model;
#[cfg(feature = "shell")]
pub mod window;

#[cfg(feature = "shell")]
pub use window::UiLiveDebuggerWindow;
