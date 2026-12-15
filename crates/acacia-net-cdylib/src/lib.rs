//! Thin C ABI facade crate for `acacia-net`.
//!
//! Links `acacia-net`'s C exports into the `acacia_net` dynamic library.

#![forbid(unsafe_code)]

#[used]
static RETAIN_NET_EXPORTS: fn() = acacia_net::retain_cdylib_exports;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
