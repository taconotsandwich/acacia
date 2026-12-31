//! Scheduling identity for the four native Rust-script lifecycle runners.
//!
//! Each tick runner runs in its own phase and the application-signal runner
//! runs at frame end, so intra-frame ordering between them is fixed by phase
//! and frame-end execution alone:
//!
//! - Fixed-update runner: [`NATIVE_SCRIPT_FIXED_UPDATE_PHASE`] = [`Phase::FixedUpdate`].
//! - Update runner (fused `Start`+`Update`): [`NATIVE_SCRIPT_UPDATE_PHASE`] = [`Phase::Update`].
//! - Late-update runner: [`NATIVE_SCRIPT_LATE_UPDATE_PHASE`] = [`Phase::LateUpdate`].
//! - Application-signal runner: keyed by [`native_script_application_signal_key`]
//!   and installed as a frame-end system ([`acacia_ecs::Schedule::upsert_frame_end_system`]),
//!   running in [`Phase::PostRender`] on rendered frames and via
//!   [`acacia_ecs::Schedule::end_unrendered_frame`] on unrendered frames so a
//!   signal raised during the frame is delivered before the frame ends and
//!   every script alive this frame has already started. See
//!   [`crate::application`].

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

/// The node value for the native application-signal runner
/// ([`crate::application::run_native_application_signal`]).
pub const NATIVE_SCRIPT_APPLICATION_SIGNAL_NODE_VALUE: u64 = 3;

/// The phase the native update runner (fused `Start`+`Update`) runs in.
pub const NATIVE_SCRIPT_UPDATE_PHASE: Phase = Phase::Update;

/// The phase the native fixed-update runner runs in.
pub const NATIVE_SCRIPT_FIXED_UPDATE_PHASE: Phase = Phase::FixedUpdate;

/// The phase the native late-update runner runs in.
pub const NATIVE_SCRIPT_LATE_UPDATE_PHASE: Phase = Phase::LateUpdate;

/// The schedule node key for the native update runner.
pub const fn native_script_update_key() -> ScheduleNodeKey {
    ScheduleNodeKey::new(NATIVE_SCRIPT_NODE_NAMESPACE, NATIVE_SCRIPT_UPDATE_NODE_VALUE)
}

/// The schedule node key for the native fixed-update runner.
pub const fn native_script_fixed_update_key() -> ScheduleNodeKey {
    ScheduleNodeKey::new(NATIVE_SCRIPT_NODE_NAMESPACE, NATIVE_SCRIPT_FIXED_UPDATE_NODE_VALUE)
}

/// The schedule node key for the native late-update runner.
pub const fn native_script_late_update_key() -> ScheduleNodeKey {
    ScheduleNodeKey::new(NATIVE_SCRIPT_NODE_NAMESPACE, NATIVE_SCRIPT_LATE_UPDATE_NODE_VALUE)
}

/// The schedule node key for the native application-signal runner.
pub const fn native_script_application_signal_key() -> ScheduleNodeKey {
    ScheduleNodeKey::new(
        NATIVE_SCRIPT_NODE_NAMESPACE,
        NATIVE_SCRIPT_APPLICATION_SIGNAL_NODE_VALUE,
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
#[path = "tests/schedule/mod.rs"]
mod tests;
