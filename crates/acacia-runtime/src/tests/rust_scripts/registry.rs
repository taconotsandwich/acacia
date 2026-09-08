//! What the host-side registry holds after wiring a real plugin dylib: the
//! manifest metadata that crossed the compilation-graph boundary, the shared
//! id-space claims wiring publishes, and the cross-language collision error.

#[cfg(any(feature = "acacia-input", feature = "scripting"))]
use acacia_app::App;
#[cfg(feature = "acacia-input")]
use acacia_scripting_core::field_tlv::AuthoredValue;
#[cfg(feature = "acacia-input")]
use acacia_scripting_core::time::TimeResource;
#[cfg(feature = "scripting")]
use acacia_scripting_core::{CallbackMask, ScriptTypeId, ScriptTypeMap};

#[cfg(feature = "acacia-input")]
use super::TRAIL;
#[cfg(any(feature = "acacia-input", feature = "scripting"))]
use super::{build_fixture, TICKER};
#[cfg(any(feature = "acacia-input", feature = "scripting"))]
use crate::rust_scripts::wire_native_rust_scripts;

/// The manifest metadata a real plugin dylib ships reaches the host registry
/// intact. This crosses a genuine compilation-graph boundary: `Ticker`'s
/// authored `execution_order`, the layout claim its `resource_read(TimeResource)`
/// declaration bakes (the *plugin's* `size_of`/`align_of` for the type - equal
/// to the host's here because both build from the same engine sources, which is
/// exactly the property the resolve-time handshake verifies), and the
/// `Default`-rendered field defaults for both fixture scripts, including
/// `Trail`'s hand-written `Default` putting a real element in `tags`.
#[cfg(feature = "acacia-input")]
#[test]
fn a_plugin_dylibs_manifest_metadata_reaches_the_host_registry() {
    use acacia_script_rs::{AccessAxis, DeclaredLayoutClaim, ScriptTypeId};

    let _fixture_guard = crate::tests::lock_native_plugin_fixture();
    let dylib = build_fixture("script-plugin");
    let mut app = App::new();
    app.load_dylib_plugin(&dylib)
        .expect("the script plugin should load through the native vehicle");
    wire_native_rust_scripts(&mut app, &[]).expect("wiring a valid script plugin should succeed");

    let registry = crate::rust_scripts::wiring::native_script_registry(&app)
        .expect("wiring a script-bearing plugin must store the registry handle");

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
            ("texture", Some(&AuthoredValue::Str(String::new()))),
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
#[cfg(feature = "acacia-input")]
#[test]
fn wiring_publishes_the_rust_script_claims_on_the_shared_id_space() {
    use acacia_script_rs::ScriptTypeId;
    use acacia_scripting_core::NativeScriptClaims;

    let _fixture_guard = crate::tests::lock_native_plugin_fixture();
    let dylib = build_fixture("script-plugin");
    let mut app = App::new();
    app.load_dylib_plugin(&dylib)
        .expect("the script plugin should load through the native vehicle");
    wire_native_rust_scripts(&mut app, &[]).expect("wiring a valid script plugin should succeed");

    let claims = app
        .world
        .get_resource::<NativeScriptClaims>()
        .expect("wiring a script-bearing plugin must publish its shared-space claims");
    assert_eq!(
        claims.claimant(ScriptTypeId::from_name(TICKER)),
        Some(TICKER)
    );
    assert_eq!(claims.claimant(ScriptTypeId::from_name(TRAIL)), Some(TRAIL));
    assert_eq!(
        claims.claimant(ScriptTypeId::from_name("script_plugin::Absent")),
        None
    );
}

/// A cross-language id collision is a hard boot error that names both offenders.
/// Seeds the shared script-identity table as if the C# host had already claimed
/// the id `Ticker` hashes to, then asserts wiring fails naming both.
#[cfg(feature = "scripting")]
#[test]
fn cross_language_id_collision_is_a_hard_boot_error() {
    // Serialize against the other script-plugin tests. This test never asserts the
    // fixture's counters, but it loads that same process-global resident library
    // and drops its `App` (a dlclose, since the failed wiring never leaks the lib
    // out of the session registry). Left unsynchronized, that load/drop races the
    // reset->read counter windows of the count-asserting tests under cargo's
    // parallel runner - the coverage hole that made those tests flake.
    let _fixture_guard = crate::tests::lock_native_plugin_fixture();
    let dylib = build_fixture("script-plugin");
    let mut app = App::new();
    app.load_dylib_plugin(&dylib)
        .expect("the script plugin should load");

    // Claim the SAME shared-space id as the Rust `Ticker`, under a C# name.
    let mut types = ScriptTypeMap::new();
    types.register(
        ScriptTypeId::from_name(TICKER),
        "Game.Ticker".to_owned(),
        1, // nonzero layout fingerprint (debug_assert in `register`)
        CallbackMask(0),
    );
    app.world.insert_resource(types);

    let err = wire_native_rust_scripts(&mut app, &[])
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
