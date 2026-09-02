//! End-to-end tests for native Rust-script boot wiring.
//!
//! A project's Rust scripts are compiled into the same binary as the runtime, so
//! these drive the real thing without a plugin in sight: the [`fixtures`] module
//! declares `#[script]` and `#[data]` types whose derive-emitted record builders
//! land in this test binary's own registration slices, and the wiring functions
//! boot calls walk exactly those slices. The fixtures bump process-global
//! observations in their callbacks, so a rising update count proves the installed
//! lifecycle node reached the script and a rising destroy count proves the
//! teardown observer fired on despawn.
//!
//! Gated on `scripting-rs`: without the feature the whole subsystem is stubbed
//! out and there is nothing to exercise.
//!
//! Every wiring call registers all of [`fixtures`] at once - the slices belong to
//! the binary, not to a test - so a test authors only the scripts it asserts on.
//! Tests that assert exact observation values take [`fixtures::lock_fixtures`]
//! against each other, since those statics are shared by the whole process.

mod data;
#[cfg(feature = "acacia-physics3d")]
mod events;
mod faults;
mod fixtures;
mod registry;

#[cfg(feature = "acacia-rendering")]
use std::any::TypeId;
#[cfg(feature = "native-plugin-dylib")]
use std::path::PathBuf;
#[cfg(feature = "native-plugin-dylib")]
use std::process::Command;
use std::time::Duration;

use acacia_app::{App, MinimalPlugins, Time};
use acacia_scripting_core::field_tlv::AuthoredValue;
use acacia_scripting_core::time::TimeResource;
use acacia_scripting_core::PendingScriptFields;

use self::fixtures::{TICKER, TRAIL};
#[cfg(feature = "native-plugin-dylib")]
use super::plugin_bears_scripts;
use super::{run_native_boot_attach, wire_native_rust_scripts};

#[cfg(feature = "acacia-rendering")]
#[test]
fn declared_scripts_can_read_the_immutable_graphics_snapshot_only() {
    let resources = super::wiring::build_resource_access_registry();
    assert_eq!(
        resources
            .resolve(acacia_gpu::GraphicsRuntimeInfo::RESOURCE_NAME)
            .map(|accessor| accessor.type_id()),
        Some(TypeId::of::<acacia_gpu::GraphicsRuntimeInfo>())
    );
    assert!(resources.resolve("GpuDevice").is_none());
}

/// The name a script writes in `resource_read(..)` is the bare type name, and it
/// must resolve to the host's own `ScreenSize` id - the id the window and editor
/// viewport layers insert the resource under.
#[cfg(feature = "acacia-rendering")]
#[test]
fn declared_scripts_can_read_the_screen_size_by_its_bare_type_name() {
    let resources = super::wiring::build_resource_access_registry();
    assert_eq!(
        resources
            .resolve("ScreenSize")
            .map(|accessor| accessor.type_id()),
        Some(TypeId::of::<acacia_render::ScreenSize>())
    );
}

/// Build a cdylib fixture under `acacia-dylib/tests/fixtures/<name>` (a sibling
/// crate) and return the path to the compiled library. Mirrors the acacia-dylib
/// `build_fixture` helper: the fixtures are standalone workspaces built into one
/// shared target dir under the workspace, so their artifacts are reused.
///
/// `CARGO_BUILD_TARGET` is cleared: the dylib path is read from the flat
/// `<shared target>/debug` layout and the library is dlopen'd in this process,
/// so the build must stay host-native.
#[cfg(feature = "native-plugin-dylib")]
fn build_fixture(name: &str) -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace = manifest_dir
        .parent()
        .and_then(std::path::Path::parent)
        .expect("acacia-runtime must live under crates/");
    let fixture_dir = manifest_dir
        .join("..")
        .join("acacia-dylib")
        .join("tests")
        .join("fixtures")
        .join(name);
    let workspace_target = match std::env::var_os("CARGO_TARGET_DIR") {
        Some(value) => {
            let path = PathBuf::from(value);
            if path.is_absolute() {
                path
            } else {
                workspace.join(path)
            }
        }
        None => workspace.join("target"),
    };
    let shared_target = workspace_target.join("fixture-plugins");
    let output = Command::new(env!("CARGO"))
        .args(["build", "--locked"])
        .current_dir(&fixture_dir)
        .env("CARGO_TARGET_DIR", &shared_target)
        .env_remove("CARGO_BUILD_TARGET")
        .output()
        .unwrap_or_else(|err| panic!("failed to run cargo build for fixture `{name}`: {err}"));
    assert!(
        output.status.success(),
        "cargo build failed for fixture `{name}`:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    shared_target
        .join("debug")
        .join(acacia_dylib::dylib_filename(name))
}

/// A fresh app whose world can already resolve every declared name the linked
/// fixtures use - see [`fixtures::register_declared_components`] for why every
/// wiring test needs that, physics world or not.
fn fixture_app() -> App {
    let mut app = App::new();
    fixtures::register_declared_components(&mut app.world);
    app
}

/// Author `script` with `fields` on a fresh entity, exactly as a node loader
/// stages authored script fields, and return the entity.
fn author(app: &mut App, script: &str, fields: &[(String, AuthoredValue)]) -> acacia_ecs::Entity {
    let entity = app.world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields_with_enabled(
        script.to_owned(),
        acacia_scripting_core::field_tlv::encode_fields(fields),
        true,
    );
    app.world.add_component(entity, pending);
    entity
}

/// The full happy path: wire this binary's scripts, author a `Ticker`, attach it
/// at boot, tick it through the installed lifecycle node, and tear it down on
/// despawn - observing each step through the fixture's own counters.
#[test]
fn native_scripts_boot_attach_update_and_tear_down() {
    let _fixture_guard = fixtures::lock_fixtures();
    fixtures::reset();
    let mut app = fixture_app();

    // Wire: registers `Ticker`, mints its ECS column, installs the three
    // lifecycle systems + the teardown observer. No C# host here, so
    // ForeignClaims is empty.
    wire_native_rust_scripts(&mut app).expect("wiring the linked-in scripts should succeed");

    PendingScriptFields::register(&mut app.world);
    let entity = author(&mut app, TICKER, &[]);

    // Boot attach claims the authored name and constructs the instance; no update
    // has run yet.
    run_native_boot_attach(&mut app).expect("boot attach should succeed");
    assert_eq!(
        fixtures::update_count(),
        0,
        "attach alone must not run Update"
    );

    // Each frame the installed Update node ticks the attached `Ticker`. The
    // first frame initializes the schedule (`run_once`); later frames just update.
    app.run_once();
    assert_eq!(
        fixtures::update_count(),
        1,
        "the wired Update system must tick the attached script once per frame"
    );
    app.update();
    assert_eq!(fixtures::update_count(), 2);

    // Despawn fires the teardown observer synchronously -> `Ticker::on_destroy`.
    assert_eq!(
        fixtures::destroy_count(),
        0,
        "OnDestroy must not have run before despawn"
    );
    assert!(app.world.despawn(entity), "the entity should despawn");
    assert_eq!(
        fixtures::destroy_count(),
        1,
        "the wired teardown observer must run OnDestroy on despawn"
    );
}

/// A game whose only scripting host is Rust still gets a live script clock.
///
/// `TimeResource` used to be inserted and ticked by the managed C# host alone, so
/// a Rust-only game ran with `delta_time` and `elapsed` pinned at zero forever -
/// every `cx.delta_time()` returned 0 and nothing that integrates over time moved.
/// This wires the native host by itself (no managed plugin anywhere) and requires
/// the clock to advance both in the world and in what the script reads back
/// through the host's name-keyed resource accessor.
#[test]
fn a_rust_only_script_host_drives_the_script_clock() {
    const FIRST: Duration = Duration::from_millis(20);
    const SECOND: Duration = Duration::from_millis(30);

    let _fixture_guard = fixtures::lock_fixtures();
    fixtures::reset();
    let mut app = fixture_app();
    // The engine clock the script clock mirrors; no scripting host of any kind.
    app.add_plugins(MinimalPlugins);

    wire_native_rust_scripts(&mut app).expect("wiring the linked-in scripts should succeed");
    assert!(
        app.world.get_resource::<TimeResource>().is_some(),
        "wiring the native script host must install the script clock"
    );

    // Author and attach a `Ticker`, so the reads below come from a real script.
    PendingScriptFields::register(&mut app.world);
    let _ticker = author(&mut app, TICKER, &[]);
    run_native_boot_attach(&mut app).expect("boot attach should succeed");

    app.world
        .resource_mut::<Time>()
        .advance_before_schedule(FIRST);
    app.run_once();

    let time = app.world.resource::<TimeResource>();
    assert_eq!(
        time.delta_time,
        FIRST.as_secs_f32(),
        "the script clock must carry the engine frame delta, not zero"
    );
    assert_eq!(time.elapsed, FIRST.as_secs_f64());
    assert_eq!(time.frame_count, 1);
    assert_eq!(
        fixtures::update_count(),
        1,
        "the script must have ticked, or the read-back assertion below is vacuous"
    );
    assert_ne!(
        fixtures::last_delta_bits(),
        fixtures::MISSING_DELTA_BITS,
        "the script asked for TimeResource and got nothing: the declared read must \
         reach the host's own accessor"
    );
    assert_eq!(
        f32::from_bits(fixtures::last_delta_bits()),
        FIRST.as_secs_f32(),
        "the script's own `cx.delta_time()` must see the driven clock"
    );
    drop(time);

    app.world
        .resource_mut::<Time>()
        .advance_before_schedule(SECOND);
    app.update();

    let time = app.world.resource::<TimeResource>();
    assert_eq!(time.delta_time, SECOND.as_secs_f32());
    assert!(
        time.elapsed > FIRST.as_secs_f64(),
        "elapsed must advance across frames"
    );
    assert_eq!(time.frame_count, 2);
}

/// Authored `#[field]` values - scalars, references and lists alike - reach the
/// script instance the attach pass constructs.
///
/// Nothing here can pass unless the whole staging path works: the TLV payload,
/// the derive-emitted deserializer that decodes it, and the defaults it overlays.
/// The authored empty `tags` array is load-bearing: `Trail::default()` puts one
/// entry there, so reading back an empty list proves an authored `[]` is a value
/// rather than an absent field.
#[test]
fn authored_fields_reach_a_script() {
    const TARGET: &str = "6f1d2e3c-4b5a-4c7d-8e9f-0a1b2c3d4e5f";

    let _fixture_guard = fixtures::lock_fixtures();
    fixtures::reset();
    let mut app = fixture_app();
    wire_native_rust_scripts(&mut app).expect("wiring the linked-in scripts should succeed");
    PendingScriptFields::register(&mut app.world);

    let _ticker = author(
        &mut app,
        TICKER,
        &[
            ("speed".to_owned(), AuthoredValue::Integer(3)),
            ("label".to_owned(), AuthoredValue::Str("tick".to_owned())),
            ("target".to_owned(), AuthoredValue::Str(TARGET.to_owned())),
        ],
    );
    let trail = author(
        &mut app,
        TRAIL,
        &[
            (
                "weights".to_owned(),
                AuthoredValue::Array(vec![AuthoredValue::Float(1.5), AuthoredValue::Integer(-2)]),
            ),
            ("tags".to_owned(), AuthoredValue::Array(Vec::new())),
            (
                "targets".to_owned(),
                AuthoredValue::Array(vec![AuthoredValue::Str(TARGET.to_owned())]),
            ),
        ],
    );
    run_native_boot_attach(&mut app).expect("boot attach should succeed");

    app.run_once();
    assert_eq!(
        fixtures::ticker_summary(),
        format!("3|tick|{TARGET}|1"),
        "the script must see the authored scalars and reference it was staged"
    );
    assert_eq!(
        fixtures::trail_summary(),
        format!("[1.5, -2.0]|[]|{TARGET}"),
        "the script must see the authored lists it was staged, element for element"
    );

    // Despawn drops the instance through its own drop glue, freeing the lists.
    assert!(app.world.despawn(trail), "the entity should despawn");
}

/// A plain native plugin carries no script payload, so the loader keeps watching
/// it for hot reload. Scripts no longer ride the plugin vehicle, but a plugin
/// that still exports the payload symbol may hand the host thunks into itself,
/// and this probe is what keeps such a library from being reloaded under them.
#[cfg(feature = "native-plugin-dylib")]
#[test]
fn plain_plugin_is_not_script_bearing() {
    let _fixture_guard = crate::tests::lock_native_plugin_fixture();
    let dylib = build_fixture("test-plugin");
    let mut app = App::new();
    let name = app
        .load_dylib_plugin(&dylib)
        .expect("the plain plugin should load");
    assert_eq!(name, "test_plugin");

    assert!(
        !plugin_bears_scripts(&app, &name),
        "a plugin without `_acacia_scripts` must not be detected as script-bearing"
    );
}

// The registry-facing assertions - the metadata the linked-in records carry, the
// shared id-space claims wiring publishes, and the cross-language collision
// error - live in [`registry`]; the data-only install lives in [`data`]. The two
// behavioural passes live next door: the live physics-contact loop in
// [`events`], the guarded entry-point fault in [`faults`].
