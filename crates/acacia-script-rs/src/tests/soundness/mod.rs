//! The guard-laundering characterization suite and the provenance suite the
//! soundness lane fills.
//!
//! [`guard_laundering`] pins the four sites that take a checked borrow and
//! raw-pointer it; three still drop the guard before the deref, and the fourth
//! now holds it. The provenance suite arrives with the soundness lane's
//! `ScriptCtx::new` change.

mod guard_laundering;
