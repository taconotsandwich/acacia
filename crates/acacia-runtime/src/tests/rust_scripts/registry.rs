//! What the host-side registry holds after wiring this binary's linked-in
//! records: the metadata the derives baked, the shared id-space claims wiring
//! publishes, and the cross-language collision error.

use acacia_scripting_core::field_tlv::AuthoredValue;
use acacia_scripting_core::time::TimeResource;
#[cfg(feature = "scripting")]
use acacia_scripting_core::{CallbackMask, ScriptTypeId, ScriptTypeMap};

use super::fixtures::{TICKER, TRAIL};
use crate::rust_scripts::wire_native_rust_scripts;

/// Everything the `#[script]` derive bakes into a record reaches the host
/// registry: `Ticker`'s authored `execution_order`, the layout claim its
/// `resource_read(TimeResource)` declaration carries (the size and align the
/// resolve-time handshake verifies), and the `Default`-rendered field defaults
/// for both fixture scripts, including `Trail`'s hand-written `Default` putting
/// a real element in `tags`.
#[test]
fn linked_script_metadata_reaches_the_host_registry() {
    use acacia_script_rs::{AccessAxis, DeclaredLayoutClaim, ScriptTypeId};

    let mut app = super::fixture_app();
    wire_native_rust_scripts(&mut app).expect("wiring the linked-in scripts should succeed");

    let registry = crate::rust_scripts::wiring::native_script_registry(&app)
        .expect("wiring linked-in scripts must store the registry handle");

    let ticker = registry
        .get(ScriptTypeId::from_name(TICKER))
        .expect("Ticker must be registered");
    assert_eq!(ticker.execution_order(), -8);
    assert_eq!(
        ticker.layout_claims(),
        [DeclaredLayoutClaim {
            name: "TimeResource".to_owned(),
            axis: AccessAxis::ResourceRead,
            size: std::mem::size_of::<TimeResource>(),
            align: std::mem::align_of::<TimeResource>(),
        }]
    );
    let ticker_defaults: Vec<(&str, Option<&AuthoredValue>)> = ticker
        .fields()
        .iter()
        .map(|f| (f.name.as_str(), f.default.as_ref()))
        .collect();
    assert_eq!(
        ticker_defaults,
        [
            ("speed", Some(&AuthoredValue::Integer(0))),
            ("label", Some(&AuthoredValue::Str(String::new()))),
            ("target", Some(&AuthoredValue::Str(String::new()))),
        ]
    );

    let trail = registry
        .get(ScriptTypeId::from_name(TRAIL))
        .expect("Trail must be registered");
    assert_eq!(trail.execution_order(), 0, "unattributed scripts stay at 0");
    assert!(trail.layout_claims().is_empty());
    let trail_defaults: Vec<(&str, Option<&AuthoredValue>)> = trail
        .fields()
        .iter()
        .map(|f| (f.name.as_str(), f.default.as_ref()))
        .collect();
    assert_eq!(
        trail_defaults,
        [
            ("weights", Some(&AuthoredValue::Array(Vec::new()))),
            (
                "tags",
                Some(&AuthoredValue::Array(vec![AuthoredValue::Str(
                    "unauthored".to_owned()
                )]))
            ),
            ("targets", Some(&AuthoredValue::Array(Vec::new()))),
        ]
    );
}

/// Wiring publishes every Rust script id into the shared-space claims resource,
/// which is what a *later* managed registration checks itself against. Without
/// it the editor Play order (native wires before the C# host registers anything)
/// leaves the collision seam blind in that direction.
#[test]
fn wiring_publishes_the_rust_script_claims_on_the_shared_id_space() {
    use acacia_script_rs::ScriptTypeId;
    use acacia_scripting_core::NativeScriptClaims;

    let mut app = super::fixture_app();
    wire_native_rust_scripts(&mut app).expect("wiring the linked-in scripts should succeed");

    let claims = app
        .world
        .get_resource::<NativeScriptClaims>()
        .expect("wiring linked-in scripts must publish their shared-space claims");
    assert_eq!(
        claims.claimant(ScriptTypeId::from_name(TICKER)),
        Some(TICKER)
    );
    assert_eq!(claims.claimant(ScriptTypeId::from_name(TRAIL)), Some(TRAIL));
    assert_eq!(
        claims.claimant(ScriptTypeId::from_name("acacia_runtime::Absent")),
        None
    );
}

/// A cross-language id collision is a hard boot error that names both offenders.
/// Seeds the shared script-identity table as if the C# host had already claimed
/// the id `Ticker` hashes to, then asserts wiring fails naming both.
#[cfg(feature = "scripting")]
#[test]
fn cross_language_id_collision_is_a_hard_boot_error() {
    let mut app = super::fixture_app();

    // Claim the SAME shared-space id as the Rust `Ticker`, under a C# name.
    let mut types = ScriptTypeMap::new();
    types.register(
        ScriptTypeId::from_name(TICKER),
        "Game.Ticker".to_owned(),
        1, // nonzero layout fingerprint (debug_assert in `register`)
        CallbackMask(0),
    );
    app.world.insert_resource(types);

    let err = wire_native_rust_scripts(&mut app)
        .expect_err("a cross-language id collision must be a hard boot error");
    assert!(
        err.contains(TICKER),
        "the error must name the Rust script: {err}"
    );
    assert!(
        err.contains("Game.Ticker"),
        "the error must name the colliding C# script: {err}"
    );
    assert!(
        err.contains("C#"),
        "the error must name the foreign language: {err}"
    );
}
