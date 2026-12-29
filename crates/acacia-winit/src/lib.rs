#[cfg(feature = "accessibility")]
mod accessibility;
// Headless frame capture is native-only (PNG readback to a file). The web
// build renders to a live canvas and never compiles the capture path.
#[cfg(all(not(target_arch = "wasm32"), feature = "frame-capture"))]
mod capture;
pub mod event_loop;
#[cfg(all(not(target_arch = "wasm32"), feature = "frame-timing"))]
mod frame_timing_report;
pub mod plugin;
mod pointer;
mod window_input;

pub use event_loop::WinitError;
#[cfg(target_os = "android")]
pub use event_loop::runner::run_android;
#[cfg(target_arch = "wasm32")]
pub use event_loop::runner::run_web;
pub use plugin::WinitPlugin;
#[cfg(not(target_arch = "wasm32"))]
pub use plugin::run_winit;
pub use pointer::capabilities as pointer_capabilities;
#[cfg(target_os = "android")]
pub use winit::platform::android::activity::AndroidApp;
