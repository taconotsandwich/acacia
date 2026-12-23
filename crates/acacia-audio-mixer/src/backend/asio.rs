//! ASIO through the pure Rust `azo` bindings, as a cpal custom host.
//!
//! `driver` is the only part that touches a driver, and builds for Windows
//! alone. The rest sees drivers through the traits in `session`.

mod buffer;
#[cfg(all(target_os = "windows", feature = "asio"))]
mod driver;
#[cfg(test)]
#[path = "../tests/backend/asio/fake.rs"]
mod fake;
mod host;
mod realtime;
mod sample;
mod session;

/// The ASIO host of this process. Every call shares the one loaded driver.
#[cfg(all(target_os = "windows", feature = "asio"))]
pub(super) fn host() -> cpal::Host {
    let host = host::Host::new(driver::registry().clone(), cpal::HostId::Custom);
    cpal::platform::CustomHost::from_host(host).into()
}
