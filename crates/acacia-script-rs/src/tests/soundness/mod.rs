//! The guard-laundering characterization suite and the provenance suite of
//! the soundness lane.
//!
//! [`guard_laundering`] pins the four sites that take a checked borrow and
//! raw-pointer it; three still drop the guard before the deref, and the fourth
//! now holds it. [`provenance`] pins the exclusive dispatch primitive: the
//! instance pointer and the context's world pointer derive from one shared
//! `WorldAccess`, and `ScriptCtx::new` takes that access, never `&mut World`.

mod guard_laundering;
mod provenance;
