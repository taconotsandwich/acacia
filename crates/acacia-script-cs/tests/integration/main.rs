//! The crate's one integration test binary.

mod ffi_safety;
#[cfg(feature = "dotnet")]
mod nativeaot_hosting;
mod parity;
