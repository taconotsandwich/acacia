//! Shared evidence for Acacia video decode backends.
//!
//! The generator binary owns how fixtures are made. This library owns how a
//! backend is judged, so a backend implemented in another crate can use the
//! same fixtures, rav1d references, and verdicts as an in-tree backend.

pub mod conformance;
