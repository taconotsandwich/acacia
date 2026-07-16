//! Scheduling identity for the native Rust-script lifecycle systems.
//!
//! The attach router ([`crate::attach::attach_pending_native_scripts`]) and the
//! three per-stage runners ([`crate::runners`]) all run as world-exclusive
//! systems. This module fixes *where* each runs so the boot wiring (commit 8)
//! installs them in exactly one place with the right ordering, and so the
//! ordering contract is written down next to the constants that encode it.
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
//! # The stage-runner ordering contract (for commit 8)
//!
//! The three per-stage runners each run in their own phase, so intra-frame
//! ordering between them - and against the attach pass - is fixed by phase alone
//! (engine phase order: `EarlyUpdate` < `FixedUpdate` < `Update` < `LateUpdate`):
//!
//! - Attach: [`NATIVE_SCRIPT_ATTACH_PHASE`] = [`Phase::EarlyUpdate`].
//! - Fixed-update runner: [`NATIVE_SCRIPT_FIXED_UPDATE_PHASE`] = [`Phase::FixedUpdate`].
//! - Update runner (fused `Start`+`Update`): [`NATIVE_SCRIPT_UPDATE_PHASE`] = [`Phase::Update`].
//! - Late-update runner: [`NATIVE_SCRIPT_LATE_UPDATE_PHASE`] = [`Phase::LateUpdate`].
//!
//! Two consequences fall out of this order and mirror the managed runners
//! exactly (the managed lifecycle graph puts `PREPARE_UPDATE → Start →
//! START_CHECKPOINT → Update` all inside `Phase::Update`, `FixedUpdate` work in
//! `Phase::FixedUpdate`, and `LateUpdate` work in `Phase::LateUpdate`):
//!
//! - **`FixedUpdate` runs *before* `Update` within a frame.** A script attached
//!   this frame is still unstarted when the fixed-update runner sees it, so its
//!   first `FixedUpdate` is deferred to the next frame (it starts, and gets its
//!   first `Update`, in this frame's update runner).
//! - **`LateUpdate` runs *after* `Update`.** A script started in this frame's
//!   update runner is already started when the late runner sees it, so its first
//!   `LateUpdate` fires this same frame.
//!
//! Ordering **against the managed runners** (the same-phase interleave when a
//! world runs both native and C# scripts) is deliberately left to commit 8:
//! native and managed each install under a distinct node key
//! ([`NATIVE_SCRIPT_NODE_NAMESPACE`] vs the managed `ACMG*` namespaces), so the
//! two are orderable but not yet ordered. This module only pins the *phase* of
//! each native runner; commit 8 chooses the relative order (e.g. native-before-
//! managed, matching the attach pass) when it wires both into one schedule.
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

/// The node value for the native update runner ([`crate::runners::run_native_update`]).
pub const NATIVE_SCRIPT_UPDATE_NODE_VALUE: u64 = 1;

/// The node value for the native fixed-update runner
/// ([`crate::runners::run_native_fixed_update`]).
pub const NATIVE_SCRIPT_FIXED_UPDATE_NODE_VALUE: u64 = 2;

/// The node value for the native late-update runner
/// ([`crate::runners::run_native_late_update`]).
pub const NATIVE_SCRIPT_LATE_UPDATE_NODE_VALUE: u64 = 3;

/// The phase the native attach router runs in: [`Phase::EarlyUpdate`], strictly
/// before the managed attach pass at [`Phase::PostRender`].
pub const NATIVE_SCRIPT_ATTACH_PHASE: Phase = Phase::EarlyUpdate;

/// The phase the native update runner (fused `Start`+`Update`) runs in.
pub const NATIVE_SCRIPT_UPDATE_PHASE: Phase = Phase::Update;

/// The phase the native fixed-update runner runs in.
pub const NATIVE_SCRIPT_FIXED_UPDATE_PHASE: Phase = Phase::FixedUpdate;

/// The phase the native late-update runner runs in.
pub const NATIVE_SCRIPT_LATE_UPDATE_PHASE: Phase = Phase::LateUpdate;

/// The schedule node key for the native attach-router system.
pub const fn native_script_attach_key() -> ScheduleNodeKey {
    ScheduleNodeKey::new(
        NATIVE_SCRIPT_NODE_NAMESPACE,
        NATIVE_SCRIPT_ATTACH_NODE_VALUE,
    )
}

/// The schedule node key for the native update runner.
pub const fn native_script_update_key() -> ScheduleNodeKey {
    ScheduleNodeKey::new(
        NATIVE_SCRIPT_NODE_NAMESPACE,
        NATIVE_SCRIPT_UPDATE_NODE_VALUE,
    )
}

/// The schedule node key for the native fixed-update runner.
pub const fn native_script_fixed_update_key() -> ScheduleNodeKey {
    ScheduleNodeKey::new(
        NATIVE_SCRIPT_NODE_NAMESPACE,
        NATIVE_SCRIPT_FIXED_UPDATE_NODE_VALUE,
    )
}

/// The schedule node key for the native late-update runner.
pub const fn native_script_late_update_key() -> ScheduleNodeKey {
    ScheduleNodeKey::new(
        NATIVE_SCRIPT_NODE_NAMESPACE,
        NATIVE_SCRIPT_LATE_UPDATE_NODE_VALUE,
    )
}

// --- Declared-access parallel nodes (commit 12) --------------------------
//
// A *declared* script (one that carries a resolved `Access`) runs as its own
// per-type, per-stage `Access`-carrying node the scheduler can dispatch
// concurrently with any non-conflicting system - unlike the exclusive runners
// above, which are full world barriers. Each declared node needs a unique
// `ScheduleNodeKey`. Because a script type id is globally unique, one namespace
// per stage keyed by the raw type id is collision-free (two nodes collide only
// if same stage *and* same type). The namespaces spell readable ASCII, disjoint
// from the exclusive `ACRSATCH` namespace and the managed `ACMG*` ones.

/// Namespace for declared-script **update** nodes ("ACacia Rust Scripts
/// Declared UPdate").
pub const NATIVE_SCRIPT_DECLARED_UPDATE_NAMESPACE: u64 = u64::from_be_bytes(*b"ACRSDCUP");

/// Namespace for declared-script **fixed-update** nodes.
pub const NATIVE_SCRIPT_DECLARED_FIXED_NAMESPACE: u64 = u64::from_be_bytes(*b"ACRSDCFX");

/// Namespace for declared-script **late-update** nodes.
pub const NATIVE_SCRIPT_DECLARED_LATE_NAMESPACE: u64 = u64::from_be_bytes(*b"ACRSDCLT");

/// The update-stage node key for the declared script with raw type id `type_id`.
pub const fn declared_script_update_key(type_id: u64) -> ScheduleNodeKey {
    ScheduleNodeKey::new(NATIVE_SCRIPT_DECLARED_UPDATE_NAMESPACE, type_id)
}

/// The fixed-update-stage node key for the declared script with raw type id
/// `type_id`.
pub const fn declared_script_fixed_update_key(type_id: u64) -> ScheduleNodeKey {
    ScheduleNodeKey::new(NATIVE_SCRIPT_DECLARED_FIXED_NAMESPACE, type_id)
}

/// The late-update-stage node key for the declared script with raw type id
/// `type_id`.
pub const fn declared_script_late_update_key(type_id: u64) -> ScheduleNodeKey {
    ScheduleNodeKey::new(NATIVE_SCRIPT_DECLARED_LATE_NAMESPACE, type_id)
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

    #[test]
    fn runner_keys_are_stable_and_distinct() {
        // Each lifecycle system has its own node value within the one namespace;
        // no two collide, so commit 8 installs four distinct schedule nodes.
        let keys = [
            native_script_attach_key(),
            native_script_update_key(),
            native_script_fixed_update_key(),
            native_script_late_update_key(),
        ];
        for (i, a) in keys.iter().enumerate() {
            for b in &keys[i + 1..] {
                assert_ne!(a, b, "runner node keys must be distinct");
            }
        }
        assert_eq!(
            native_script_update_key(),
            ScheduleNodeKey::new(NATIVE_SCRIPT_NODE_NAMESPACE, 1),
        );
        assert_eq!(
            native_script_fixed_update_key(),
            ScheduleNodeKey::new(NATIVE_SCRIPT_NODE_NAMESPACE, 2),
        );
        assert_eq!(
            native_script_late_update_key(),
            ScheduleNodeKey::new(NATIVE_SCRIPT_NODE_NAMESPACE, 3),
        );
    }

    #[test]
    fn runner_phases_match_the_managed_intra_frame_order() {
        // FixedUpdate before Update before LateUpdate: the engine phase order the
        // runner semantics (first-Fixed-next-frame, first-Late-same-frame) rely
        // on, mirroring the managed lifecycle graph's phase placement.
        assert!(NATIVE_SCRIPT_FIXED_UPDATE_PHASE < NATIVE_SCRIPT_UPDATE_PHASE);
        assert!(NATIVE_SCRIPT_UPDATE_PHASE < NATIVE_SCRIPT_LATE_UPDATE_PHASE);
        // Attach precedes them all within the frame.
        assert!(NATIVE_SCRIPT_ATTACH_PHASE < NATIVE_SCRIPT_FIXED_UPDATE_PHASE);
    }
}
