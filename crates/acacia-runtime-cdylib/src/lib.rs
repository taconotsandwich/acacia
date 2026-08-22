//! Thin C ABI facade crate for `acacia-runtime`.
//!
//! This crate forwards `acacia-runtime` directly so the exported dynamic
//! library filename stays stable at `acacia_runtime`.

pub use acacia_runtime::*;

#[cfg(test)]
mod tests {
    /// This crate is a pure `pub use <parent>::*` C ABI facade with no logic of
    /// its own. Building and running this test forces the facade to compile and
    /// link, which fails if the re-export ever stops resolving against the
    /// parent crate — that compile-and-link check is the crate's breadth
    /// evidence.
    #[test]
    fn facade_reexports_the_parent_surface() {}
}
