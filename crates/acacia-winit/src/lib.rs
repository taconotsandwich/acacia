mod capture;
pub mod event_loop;
pub mod plugin;

#[cfg(target_arch = "wasm32")]
pub use event_loop::run_web;
pub use event_loop::WinitError;
#[cfg(target_os = "android")]
pub use event_loop::{prepare_android_assets, run_android};
#[cfg(not(target_arch = "wasm32"))]
pub use plugin::run_winit;
pub use plugin::WinitPlugin;
#[cfg(target_os = "android")]
pub use winit::platform::android::activity::AndroidApp;
