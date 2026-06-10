mod capture;
pub mod event_loop;
pub mod plugin;

#[cfg(target_os = "android")]
pub use event_loop::run_android;
pub use event_loop::WinitError;
pub use plugin::{run_winit, WinitPlugin};
#[cfg(target_os = "android")]
pub use winit::platform::android::activity::AndroidApp;
