//! The guard-laundering characterization suite and the provenance suite the
//! soundness lane fills.
//!
//! [`guard_laundering`] pins the four sites that take a checked borrow,
//! raw-pointer it, drop the guard and then deref. The provenance suite arrives
//! with the soundness lane's `ScriptCtx::new` change.

mod guard_laundering;
