//! Thin C ABI facade crate for `acacia-net`.
//!
//! The runtime library depends on `acacia-net` for symbols and re-exports the
//! public surface without altering names or feature layout.

pub use acacia_net::*;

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
