//! Links `acacia-net-ffi`'s C exports into the `acacia_net` dynamic library.

#![forbid(unsafe_code)]

#[used]
static RETAIN_NET_EXPORTS: fn() = acacia_net_ffi::retain_domain_ffi_exports;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
