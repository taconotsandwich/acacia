//! What the host-side registry holds after wiring this binary's linked-in
//! records: the metadata the derives baked, the shared id-space claims wiring
//! publishes, and the cross-language collision error.

use acacia_app::Time;
use acacia_binary::Value;
#[cfg(feature = "scripting")]
use acacia_scripting_core::{CallbackMask, ScriptTypeId, ScriptTypeMap};

use super::fixtures::{TICKER, TRAIL};
use crate::rust_scripts::wire_native_rust_scripts;

/// Everything the `#[script]` derive bakes into a record reaches the host
/// registry: `Ticker`'s authored `execution_order`, the layout claim its
/// `resource_read(Time)` declaration carries (the size and align the
/// resolve-time handshake verifies), and the `Default`-rendered field defaults
/// for both fixture scripts, including `Trail`'s hand-written `Default` putting
/// a real element in `tags`.
#[test]
fn linked_script_metadata_reaches_the_host_registry() {
    use acacia_script_host::{access::AccessAxis, registry::DeclaredLayoutClaim};
    use acacia_scripting_core::ScriptTypeId;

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
            name: "Time".to_owned(),
            axis: AccessAxis::ResourceRead,
            size: std::mem::size_of::<Time>(),
            align: std::mem::align_of::<Time>(),
        }]
    );
    let ticker_defaults: Vec<(&str, Option<&Value>)> = ticker
        .fields()
        .iter()
        .map(|f| (f.name.as_str(), f.default.as_ref()))
        .collect();
    assert_eq!(
        ticker_defaults,
        [
            ("speed", Some(&Value::Integer(0))),
            ("label", Some(&Value::String(String::new()))),
            ("target", Some(&Value::String(String::new()))),
        ]
    );

    let trail = registry
        .get(ScriptTypeId::from_name(TRAIL))
        .expect("Trail must be registered");
    assert_eq!(trail.execution_order(), 0, "unattributed scripts stay at 0");
    assert!(trail.layout_claims().is_empty());
    let trail_defaults: Vec<(&str, Option<&Value>)> = trail
        .fields()
        .iter()
        .map(|f| (f.name.as_str(), f.default.as_ref()))
        .collect();
    assert_eq!(
        trail_defaults,
        [
            ("weights", Some(&Value::Array(Vec::new()))),
            (
                "tags",
                Some(&Value::Array(vec![Value::String("unauthored".to_owned())]))
            ),
            ("targets", Some(&Value::Array(Vec::new()))),
        ]
    );
}

/// Wiring publishes every Rust script id into the shared-space claims resource,
/// which is what a *later* managed registration checks itself against. Without
/// it the editor Play order (native wires before the C# host registers anything)
/// leaves the collision seam blind in that direction.
#[test]
fn wiring_publishes_the_rust_script_claims_on_the_shared_id_space() {
    use acacia_scripting_core::NativeScriptClaims;
    use acacia_scripting_core::ScriptTypeId;

    let mut app = super::fixture_app();
    wire_native_rust_scripts(&mut app).expect("wiring the linked-in scripts should succeed");

    let claims = app
        .world
        .get_resource::<NativeScriptClaims>()
        .expect("wiring linked-in scripts must publish their shared-space claims");
    assert_eq!(claims.claimant(ScriptTypeId::from_name(TICKER)), Some(TICKER));
    assert_eq!(claims.claimant(ScriptTypeId::from_name(TRAIL)), Some(TRAIL));
    assert_eq!(claims.claimant(ScriptTypeId::from_name("acacia_runtime::Absent")), None);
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

    let err = wire_native_rust_scripts(&mut app).expect_err("a cross-language id collision must be a hard boot error");
    assert!(
        matches!(
            err,
            crate::rust_scripts::NativeScriptHostError::Registration(
                acacia_script_host::registry::RegistryError::ForeignCollision {
                    id,
                    ref rust_name,
                    ref foreign_name,
                    foreign_language: "C#",
                }
            ) if id == ScriptTypeId::from_name(TICKER)
                && rust_name == TICKER
                && foreign_name == "Game.Ticker"
        ),
        "unexpected error: {err}"
    );
}

#[test]
fn event_access_registry_resolves_all_registered_domains() {
    use std::any::TypeId;

    let events = crate::rust_scripts::wiring::build_event_access_registry();

    let engine = events.resolve("EngineEvent").expect("EngineEvent must be registered");
    assert_eq!(engine.type_id(), TypeId::of::<acacia_events::EngineEvent>());
    assert_eq!(engine.size(), size_of::<acacia_events::EngineEvent>());

    let quit = events
        .resolve("ApplicationQuitEvent")
        .expect("ApplicationQuitEvent must resolve");
    assert_eq!(quit.type_id(), TypeId::of::<acacia_app::app::ApplicationQuitEvent>());
    let focus = events
        .resolve("ApplicationFocusEvent")
        .expect("ApplicationFocusEvent must resolve");
    assert_eq!(focus.type_id(), TypeId::of::<acacia_app::app::ApplicationFocusEvent>());

    #[cfg(feature = "acacia-window")]
    assert_eq!(
        events
            .resolve("MonitorsChangedEvent")
            .map(|monitors| monitors.type_id()),
        Some(TypeId::of::<acacia_window::MonitorsChangedEvent>())
    );

    #[cfg(feature = "acacia-physics2d")]
    for (name, id, size, align) in [
        (
            "CollisionEvent2D",
            TypeId::of::<acacia_physics2d::events::CollisionEvent2D>(),
            size_of::<acacia_physics2d::events::CollisionEvent2D>(),
            align_of::<acacia_physics2d::events::CollisionEvent2D>(),
        ),
        (
            "TriggerEvent2D",
            TypeId::of::<acacia_physics2d::events::TriggerEvent2D>(),
            size_of::<acacia_physics2d::events::TriggerEvent2D>(),
            align_of::<acacia_physics2d::events::TriggerEvent2D>(),
        ),
        (
            "JointBrokenEvent2D",
            TypeId::of::<acacia_physics2d::events::JointBrokenEvent2D>(),
            size_of::<acacia_physics2d::events::JointBrokenEvent2D>(),
            align_of::<acacia_physics2d::events::JointBrokenEvent2D>(),
        ),
    ] {
        let resolved = events.resolve(name).expect("Physics2D event must resolve");
        assert_eq!(
            (resolved.type_id(), resolved.size(), resolved.align()),
            (id, size, align)
        );
    }

    #[cfg(feature = "acacia-physics3d")]
    for (name, id, size, align) in [
        (
            "CollisionEvent3D",
            TypeId::of::<acacia_physics3d::events::CollisionEvent3D>(),
            size_of::<acacia_physics3d::events::CollisionEvent3D>(),
            align_of::<acacia_physics3d::events::CollisionEvent3D>(),
        ),
        (
            "TriggerEvent3D",
            TypeId::of::<acacia_physics3d::events::TriggerEvent3D>(),
            size_of::<acacia_physics3d::events::TriggerEvent3D>(),
            align_of::<acacia_physics3d::events::TriggerEvent3D>(),
        ),
        (
            "JointBrokenEvent3D",
            TypeId::of::<acacia_physics3d::events::JointBrokenEvent3D>(),
            size_of::<acacia_physics3d::events::JointBrokenEvent3D>(),
            align_of::<acacia_physics3d::events::JointBrokenEvent3D>(),
        ),
    ] {
        let resolved = events.resolve(name).expect("Physics3D event must resolve");
        assert_eq!(
            (resolved.type_id(), resolved.size(), resolved.align()),
            (id, size, align)
        );
    }

    #[cfg(feature = "acacia-tweening")]
    {
        assert!(events.resolve("TweenCompleted").is_some());
        assert!(events.resolve("TweenTerminated").is_some());
    }
    #[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
    {
        let tag = events
            .resolve("AnimationTagEvent")
            .expect("AnimationTagEvent must resolve");
        assert_eq!(tag.type_id(), TypeId::of::<acacia_animation_core::AnimationTagEvent>());
        assert_eq!(tag.size(), size_of::<acacia_animation_core::AnimationTagEvent>());
    }
    #[cfg(feature = "acacia-animation2d")]
    assert!(events.resolve("SpriteAnimatorFinishedEvent").is_some());
    #[cfg(feature = "acacia-audio")]
    for name in [
        "AudioConcurrencyDecision",
        "AudioMarkerCrossed",
        "AudioBeatEvent",
        "AudioBarEvent",
        "AudioSubdivisionEvent",
        "AudioProgrammerRequest",
        "AudioEventStopped",
        "AudioDeviceListChange",
        "AudioInputDeviceLost",
        "AudioInputPermissionChanged",
        "AudioOutputDeviceChanged",
        "AudioOutputDeviceFailed",
        "AudioSessionChange",
    ] {
        assert!(events.resolve(name).is_some(), "{name} is not registered");
    }
    #[cfg(feature = "acacia-particles2d")]
    {
        assert!(events.resolve("ParticleDeathEvent2D").is_some());
        assert!(events.resolve("ParticleCollisionEvent2D").is_some());
        assert!(events.resolve("ParticleSystemFinishedEvent2D").is_some());
    }
    #[cfg(feature = "acacia-particles3d")]
    {
        assert!(events.resolve("ParticleDeathEvent3D").is_some());
        assert!(events.resolve("ParticleCollisionEvent3D").is_some());
        assert!(events.resolve("ParticleSystemFinishedEvent3D").is_some());
    }
    #[cfg(feature = "acacia-networking")]
    assert!(events.resolve("NetEvent").is_some());
    #[cfg(feature = "acacia-video")]
    assert!(events.resolve("VideoEvent").is_some());
}
