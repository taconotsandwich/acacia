//! Thin C ABI facade crate for `acacia-http`.
//!
//! The wrapper forwards `acacia-http` exports unchanged so native loaders see
//! the stable `libacacia_http` filename.

pub use acacia_http::*;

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
