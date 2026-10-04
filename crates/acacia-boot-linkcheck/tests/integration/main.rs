//! The crate's one integration test binary.

mod bare_link;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod desktop_probe;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod qemu_boot;
mod support;
