//! Scheduling identity for the native Rust-script attach router.
//!
//! The router ([`crate::attach::attach_pending_native_scripts`]) runs as a
//! world-exclusive system. This module fixes *where* it runs so the boot wiring
//! (commit 8) installs it in exactly one place with the right ordering, and so
//! the ordering contract is written down next to the constants that encode it.
//!
//! # The ordering contract (for commit 8)
//!
//! The native attach pass must run **before** the managed (C#) attach pass every
//! frame, because the two share one [`PendingScriptFields`] map per entity and
//! the router is *single-owner*: it removes each native name from the map as it
//! attaches, so the managed pass never sees (and never tries to attach) a name a
//! native script already claimed.
//!
//! - The managed pass is a world-exclusive system at [`Phase::PostRender`]
//!   (`acacia-runtime`'s `install_pending_managed_script_attach_pass`).
//! - The native pass runs at [`NATIVE_SCRIPT_ATTACH_PHASE`] =
//!   [`Phase::EarlyUpdate`], which is ordered strictly before `PostRender`, so
//!   within any frame native-before-managed holds by phase alone.
//! - It is installed under a *distinct* [`ScheduleNodeKey`] namespace
//!   ([`NATIVE_SCRIPT_NODE_NAMESPACE`]) from the managed lifecycle graph's
//!   namespaces, so the two never share a node identity.
//! - **Boot** also runs a one-time managed attach directly (not through the
//!   schedule) in `project_boot`. Commit 8 must run the native attach pass over
//!   the startup world *before* that boot-time managed attach, for the same
//!   single-owner reason.
//!
//! Installing the system (marker + `upsert_exclusive_system`) and threading the
//! [`NativeScriptRegistry`](crate::registry::NativeScriptRegistry) into it is
//! commit 8's job; this module only supplies the identity and the phase.
//!
//! [`PendingScriptFields`]: acacia_scripting_core::PendingScriptFields

use acacia_ecs::{Phase, ScheduleNodeKey};

/// The [`ScheduleNodeKey`] namespace for native Rust-script scheduling nodes.
///
/// The value spells `ACRSATCH` in ASCII bytes ("ACacia Rust Scripts ATtaCH"),
/// matching the engine convention of readable-ASCII schedule namespaces and
/// staying disjoint from the managed lifecycle graph's `ACMG*` namespaces.
pub const NATIVE_SCRIPT_NODE_NAMESPACE: u64 = 0x4143_5253_4154_4348;

/// The node value for the single native attach-router system within
/// [`NATIVE_SCRIPT_NODE_NAMESPACE`].
pub const NATIVE_SCRIPT_ATTACH_NODE_VALUE: u64 = 0;

/// The phase the native attach router runs in: [`Phase::EarlyUpdate`], strictly
/// before the managed attach pass at [`Phase::PostRender`].
pub const NATIVE_SCRIPT_ATTACH_PHASE: Phase = Phase::EarlyUpdate;

/// The schedule node key for the native attach-router system.
pub const fn native_script_attach_key() -> ScheduleNodeKey {
    ScheduleNodeKey::new(
        NATIVE_SCRIPT_NODE_NAMESPACE,
        NATIVE_SCRIPT_ATTACH_NODE_VALUE,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attach_runs_before_managed_post_render() {
        // The contract's load-bearing fact: EarlyUpdate is ordered before
        // PostRender, so the native pass precedes the managed pass by phase.
        assert!(NATIVE_SCRIPT_ATTACH_PHASE < Phase::PostRender);
    }

    #[test]
    fn namespace_is_disjoint_ascii() {
        // `ACRSATCH` - distinct from the managed `ACMGBASE` / `ACMGTYPE`.
        assert_eq!(&NATIVE_SCRIPT_NODE_NAMESPACE.to_be_bytes(), b"ACRSATCH");
    }

    #[test]
    fn attach_key_is_stable() {
        let key = native_script_attach_key();
        assert_eq!(key, ScheduleNodeKey::new(NATIVE_SCRIPT_NODE_NAMESPACE, 0));
    }
}
