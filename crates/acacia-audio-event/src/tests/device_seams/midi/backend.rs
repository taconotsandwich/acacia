#[cfg(test)]
#[cfg(target_os = "android")]
#[path = "backend/android.rs"]
mod android;
#[cfg(test)]
#[cfg(any(
    target_os = "linux",
    target_os = "windows",
    target_os = "macos",
    target_os = "ios"
))]
#[cfg(test)]
#[cfg(target_arch = "wasm32")]
#[path = "backend/web.rs"]
mod web;
