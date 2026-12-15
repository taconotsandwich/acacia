//! Thin C ABI facade crate for `acacia-runtime`.
//!
//! Links `acacia-runtime`'s entry points and managed P/Invoke exports into the
//! `acacia_runtime` dynamic and static libraries.

#![forbid(unsafe_code)]

#[used]
static RETAIN_RUNTIME_EXPORTS: fn() = acacia_runtime::retain_cdylib_exports;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
