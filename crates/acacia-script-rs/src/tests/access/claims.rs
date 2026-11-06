//! The layout-claim handshake at access resolution: a claimed size/align that
//! matches the host's resolves cleanly on every axis, and a mismatch is a hard
//! [`AccessResolveError::LayoutMismatch`] naming both sides.
//!
//! Registration-time claim validation (well-formedness, axis, orphans,
//! duplicates) lives in the registry tests; this file covers the compare
//! against real host layouts.

use core::mem::{align_of, size_of};

use acacia_scripting_core::ScriptTypeId;

use super::*;
use crate::registry::records::{
    AccessName, CLAIM_AXIS_COMPONENT_WRITE, CLAIM_AXIS_EVENT_READ, CLAIM_AXIS_RESOURCE_READ,
    LayoutClaim, ScriptRecord,
};

/// [`record_ev`] plus a layout-claim list (the derive emits claims the same
/// way: names that also appear on the matching declared-access axis).
fn record_claims<T: Default + Clone + Send + Sync + 'static>(
    name: &'static str,
    cw: &[AccessName],
    rr: &[AccessName],
    er: &[AccessName],
    claims: &[LayoutClaim],
) -> ScriptRecord {
    ScriptRecord {
        layout_claims: Vec::leak(claims.to_vec()),
        ..record_ev::<T>(name, &[], cw, rr, &[], er)
    }
}

fn claim(name: &'static str, axis: usize, size: usize, align: usize) -> LayoutClaim {
    LayoutClaim {
        name,
        axis,
        size,
        align,
    }
}

#[test]
fn matching_layout_claims_resolve_cleanly() {
    let cw = ["Health"];
    let rr = ["TimeRes"];
    let er = ["Bumped"];
    let claims = [
        claim(
            "Health",
            CLAIM_AXIS_COMPONENT_WRITE,
            size_of::<Health>(),
            align_of::<Health>(),
        ),
        claim(
            "TimeRes",
            CLAIM_AXIS_RESOURCE_READ,
            size_of::<TimeRes>(),
            align_of::<TimeRes>(),
        ),
        claim(
            "Bumped",
            CLAIM_AXIS_EVENT_READ,
            size_of::<Bumped>(),
            align_of::<Bumped>(),
        ),
    ];
    let records = [record_claims::<Alpha>(
        "test_game::Alpha",
        &cw,
        &rr,
        &er,
        &claims,
    )];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    resolve_access(&world, &mut registry).expect("matching claims resolve");
    assert!(
        resolved(&registry, "test_game::Alpha")
            .component_writes()
            .contains(&cid(&world, "Health"))
    );
}

#[test]
fn a_component_layout_claim_mismatch_is_a_hard_error() {
    let cw = ["Health"];
    let claims = [claim("Health", CLAIM_AXIS_COMPONENT_WRITE, 64, 16)];
    let records = [record_claims::<Alpha>(
        "test_game::Alpha",
        &cw,
        &[],
        &[],
        &claims,
    )];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    let err = resolve_access(&world, &mut registry).unwrap_err();
    assert_eq!(
        err,
        AccessResolveError::LayoutMismatch {
            script: "test_game::Alpha".to_owned(),
            axis: AccessAxis::ComponentWrite,
            name: "Health".to_owned(),
            declared_size: 64,
            declared_align: 16,
            host_size: size_of::<Health>(),
            host_align: align_of::<Health>(),
        }
    );
    assert!(
        err.to_string()
            .contains("rebuild it against the running engine")
    );
    // All-or-nothing: the failed pass stored no Access.
    assert!(
        registry
            .get(ScriptTypeId::from_name("test_game::Alpha"))
            .unwrap()
            .resolved_access()
            .is_none()
    );
}

#[test]
fn a_resource_layout_claim_mismatch_is_a_hard_error() {
    let rr = ["TimeRes"];
    let claims = [claim("TimeRes", CLAIM_AXIS_RESOURCE_READ, 24, 8)];
    let records = [record_claims::<Alpha>(
        "test_game::Alpha",
        &[],
        &rr,
        &[],
        &claims,
    )];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    let err = resolve_access(&world, &mut registry).unwrap_err();
    assert_eq!(
        err,
        AccessResolveError::LayoutMismatch {
            script: "test_game::Alpha".to_owned(),
            axis: AccessAxis::ResourceRead,
            name: "TimeRes".to_owned(),
            declared_size: 24,
            declared_align: 8,
            host_size: size_of::<TimeRes>(),
            host_align: align_of::<TimeRes>(),
        }
    );
}

#[test]
fn an_event_layout_claim_mismatch_is_a_hard_error() {
    let er = ["Bumped"];
    let claims = [claim("Bumped", CLAIM_AXIS_EVENT_READ, 8, 8)];
    let records = [record_claims::<Alpha>(
        "test_game::Alpha",
        &[],
        &[],
        &er,
        &claims,
    )];
    let mut registry = registry_of(&records);
    let world = world_with(&mut registry);
    let err = resolve_access(&world, &mut registry).unwrap_err();
    assert_eq!(
        err,
        AccessResolveError::LayoutMismatch {
            script: "test_game::Alpha".to_owned(),
            axis: AccessAxis::EventRead,
            name: "Bumped".to_owned(),
            declared_size: 8,
            declared_align: 8,
            host_size: size_of::<Bumped>(),
            host_align: align_of::<Bumped>(),
        }
    );
}
