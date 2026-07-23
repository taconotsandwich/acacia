//! Scheduling identity for the three native Rust-script lifecycle runners.
//!
//! The three per-stage runners each run in their own phase, so intra-frame
//! ordering between them is fixed by phase alone:
//!
//! - Fixed-update runner: [`NATIVE_SCRIPT_FIXED_UPDATE_PHASE`] = [`Phase::FixedUpdate`].
//! - Update runner (fused `Start`+`Update`): [`NATIVE_SCRIPT_UPDATE_PHASE`] = [`Phase::Update`].
//! - Late-update runner: [`NATIVE_SCRIPT_LATE_UPDATE_PHASE`] = [`Phase::LateUpdate`].

use acacia_ecs::{Phase, ScheduleNodeKey};

/// The [`ScheduleNodeKey`] namespace for native Rust-script scheduling nodes.
pub const NATIVE_SCRIPT_NODE_NAMESPACE: u64 = u64::from_be_bytes(*b"ACRSRUNR");

/// The node value for the native update runner ([`crate::runners::run_native_update`]).
pub const NATIVE_SCRIPT_UPDATE_NODE_VALUE: u64 = 0;

/// The node value for the native fixed-update runner
/// ([`crate::runners::run_native_fixed_update`]).
pub const NATIVE_SCRIPT_FIXED_UPDATE_NODE_VALUE: u64 = 1;

/// The node value for the native late-update runner
/// ([`crate::runners::run_native_late_update`]).
pub const NATIVE_SCRIPT_LATE_UPDATE_NODE_VALUE: u64 = 2;

/// The phase the native update runner (fused `Start`+`Update`) runs in.
pub const NATIVE_SCRIPT_UPDATE_PHASE: Phase = Phase::Update;

/// The phase the native fixed-update runner runs in.
pub const NATIVE_SCRIPT_FIXED_UPDATE_PHASE: Phase = Phase::FixedUpdate;

/// The phase the native late-update runner runs in.
pub const NATIVE_SCRIPT_LATE_UPDATE_PHASE: Phase = Phase::LateUpdate;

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

// --- Declared-access parallel nodes --------------------------------------
//
// A *declared* script (one that carries a resolved `Access`) runs as its own
// per-type, per-stage `Access`-carrying node the scheduler can dispatch
// concurrently with any non-conflicting system - unlike the exclusive runners
// above, which are full world barriers. Each declared node needs a unique
// `ScheduleNodeKey`. Because a script type id is globally unique, one namespace
// per stage keyed by the raw type id is collision-free (two nodes collide only
// if same stage *and* same type). The namespaces spell readable ASCII, disjoint
// from the exclusive `ACRSRUNR` namespace and the managed `ACMG*` ones.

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
    fn namespace_is_disjoint_ascii() {
        assert_eq!(&NATIVE_SCRIPT_NODE_NAMESPACE.to_be_bytes(), b"ACRSRUNR");
    }

    #[test]
    fn runner_keys_are_stable_and_distinct() {
        let keys = [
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
            ScheduleNodeKey::new(NATIVE_SCRIPT_NODE_NAMESPACE, 0),
        );
        assert_eq!(
            native_script_fixed_update_key(),
            ScheduleNodeKey::new(NATIVE_SCRIPT_NODE_NAMESPACE, 1),
        );
        assert_eq!(
            native_script_late_update_key(),
            ScheduleNodeKey::new(NATIVE_SCRIPT_NODE_NAMESPACE, 2),
        );
    }

    #[test]
    fn runner_phases_match_the_managed_intra_frame_order() {
        // FixedUpdate before Update before LateUpdate: the engine phase order the
        // runner semantics (first-Fixed-next-frame, first-Late-same-frame) rely
        // on, mirroring the managed lifecycle graph's phase placement.
        assert!(NATIVE_SCRIPT_FIXED_UPDATE_PHASE < NATIVE_SCRIPT_UPDATE_PHASE);
        assert!(NATIVE_SCRIPT_UPDATE_PHASE < NATIVE_SCRIPT_LATE_UPDATE_PHASE);
    }
}
