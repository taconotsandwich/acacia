//! End-to-end tests for native Rust-script boot wiring.
//!
//! These drive the real thing: a cdylib fixture (`script-plugin`) that exports
//! BOTH the plugin manifest (`_acacia_manifest`) and the script payload
//! (`_acacia_scripts`) is compiled, loaded through the ordinary native-plugin
//! vehicle, and then wired by the very functions boot calls. The fixture's
//! `Ticker` script bumps process-global counters in its `update`/`on_destroy`,
//! which the host reads back across the FFI boundary - so a rising update counter
//! proves the installed lifecycle system reached the plugin, and a rising destroy
//! counter proves the teardown observer fired on despawn.
//!
//! A second fixture (`script-event-plugin`) covers the same ground for engine
//! event streams, on both script arms, in [`events`] - up to and including a
//! live physics collision a script in the dylib reacts to.
//!
//! Gated on `scripting-rs`: without the feature the whole subsystem is stubbed
//! out and there is nothing to exercise.
//!
//! Every test that requires wiring `script-plugin` to SUCCEED additionally needs
//! `acacia-input`, and carries `#[cfg(all(feature = "native-plugin-dylib",
//! feature = "acacia-input"))]` to say so. That fixture's `InputCounter` declares
//! `resource_read(InputResource)`, and the host registers `InputResource` in the
//! script-facing allowlist only when the input package is in the graph
//! (`wiring::build_resource_access_registry`). A declared resource name that does
//! not resolve is a hard boot error by design, so without the feature those tests
//! cannot pass - nothing is broken, the host is simply being asked to load a
//! plugin it has no business loading. Same shape as `events`, which needs
//! `acacia-physics3d` for its fixture's streams.
//!
//! `registry::cross_language_id_collision_is_a_hard_boot_error` is deliberately
//! not gated: it loads the same fixture but asserts wiring *fails*, and the
//! collision check runs ahead of access resolution, so it reaches its own error
//! either way. Inside [`registry`] the module gate already supplies
//! `native-plugin-dylib`, so the per-test gates there name only `acacia-input`.

#[cfg(all(
    feature = "native-plugin-dylib",
    feature = "acacia-audio",
    feature = "audio-convolution",
    feature = "dimension-2d",
    feature = "dimension-3d"
))]
mod audio;
#[cfg(feature = "native-plugin-dylib")]
mod commands;
mod data;
#[cfg(all(feature = "native-plugin-dylib", feature = "acacia-physics3d"))]
mod events;
#[cfg(feature = "native-plugin-dylib")]
mod faults;
#[cfg(feature = "native-plugin-dylib")]
mod registry;
mod ui;
#[cfg(all(feature = "native-plugin-dylib", feature = "acacia-ui"))]
mod ui_plugin;

#[cfg(feature = "native-plugin-dylib")]
use std::path::PathBuf;
#[cfg(feature = "native-plugin-dylib")]
use std::process::Command;
#[cfg(all(feature = "native-plugin-dylib", feature = "acacia-input"))]
use std::time::Duration;

#[cfg(feature = "native-plugin-dylib")]
use acacia_app::app::DylibRegistry;
#[cfg(any(feature = "native-plugin-dylib", feature = "native-plugin-embedded"))]
use acacia_app::App;
#[cfg(all(feature = "native-plugin-dylib", feature = "acacia-input"))]
use acacia_app::{MinimalPlugins, Time};
#[cfg(all(feature = "native-plugin-dylib", feature = "acacia-input"))]
use acacia_scripting_core::field_tlv::AuthoredValue;
#[cfg(all(feature = "native-plugin-dylib", feature = "acacia-input"))]
use acacia_scripting_core::time::TimeResource;
#[cfg(all(feature = "native-plugin-dylib", feature = "acacia-input"))]
use acacia_scripting_core::PendingScriptFields;
#[cfg(feature = "acacia-rendering")]
use std::any::TypeId;

#[cfg(feature = "native-plugin-dylib")]
use super::plugin_bears_scripts;
#[cfg(all(feature = "native-plugin-dylib", feature = "acacia-input"))]
use super::run_native_boot_attach;
#[cfg(any(feature = "native-plugin-dylib", feature = "native-plugin-embedded"))]
use super::wire_native_rust_scripts;

// The fixture's derived script name: `<crate>::<Type>`, with the crate name's
// hyphens normalized to underscores by the `#[script]` derive.
#[cfg(all(
    feature = "native-plugin-dylib",
    any(feature = "acacia-input", feature = "scripting")
))]
const TICKER: &str = "script_plugin::Ticker";

/// The fixture's list-field script.
#[cfg(all(feature = "native-plugin-dylib", feature = "acacia-input"))]
const TRAIL: &str = "script_plugin::Trail";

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

/// Read one of `library`'s `usize`-returning exported counters through the
/// loaded plugin (the same `symbol_value` probe the runtime uses).
#[cfg(feature = "native-plugin-dylib")]
fn read_counter(app: &App, library: &str, symbol: &[u8]) -> usize {
    let registry = app
        .world
        .get_resource::<DylibRegistry>()
        .expect("DylibRegistry is present after a plugin load");
    // SAFETY: the fixture exports each counter getter as `extern "C" fn() -> usize`.
    let getter = unsafe { registry.symbol_value::<extern "C" fn() -> usize>(library, symbol) }
        .expect("counter symbol lookup should not error")
        .expect("counter symbol should be present");
    getter()
}

/// Read one of `library`'s `u32`-returning exported observations.
#[cfg(feature = "native-plugin-dylib")]
fn read_u32(app: &App, library: &str, symbol: &[u8]) -> u32 {
    let registry = app
        .world
        .get_resource::<DylibRegistry>()
        .expect("DylibRegistry is present after a plugin load");
    // SAFETY: the fixture exports this observation as `extern "C" fn() -> u32`.
    let getter = unsafe { registry.symbol_value::<extern "C" fn() -> u32>(library, symbol) }
        .expect("symbol lookup should not error")
        .expect("symbol should be present");
    getter()
}

/// Reset a fixture's process-global observations to a known baseline (a dylib's
/// statics are shared across every load of it in the test process).
#[cfg(feature = "native-plugin-dylib")]
fn reset_counters(app: &App, library: &str, symbol: &[u8]) {
    let registry = app
        .world
        .get_resource::<DylibRegistry>()
        .expect("DylibRegistry is present after a plugin load");
    // SAFETY: the fixture exports its reset entry point as `extern "C" fn()`.
    let reset = unsafe { registry.symbol_value::<extern "C" fn()>(library, symbol) }
        .expect("reset symbol lookup should not error")
        .expect("reset symbol should be present");
    reset();
}

/// The full happy path: load a script-bearing plugin, wire it, author a `Ticker`,
/// attach it at boot, tick it through the installed lifecycle system, and tear it
/// down on despawn - observing each step through the plugin's own counters.
#[cfg(all(feature = "native-plugin-dylib", feature = "acacia-input"))]
#[test]
fn native_script_plugin_boots_attaches_updates_and_tears_down() {
    // Serialize against the other tests that mutate the fixture's process-global
    // counters (the editor-play façade tests), so the exact-count assertions here
    // stay deterministic under cargo's parallel test runner.
    let _fixture_guard = crate::tests::lock_native_plugin_fixture();
    let dylib = build_fixture("script-plugin");
    let mut app = App::new();
    let name = app
        .load_dylib_plugin(&dylib)
        .expect("the script plugin should load through the native vehicle");
    assert_eq!(name, "script_plugin");
    reset_counters(&app, "script_plugin", b"script_plugin_reset\0");

    // The plugin carries the `_acacia_scripts` payload.
    assert!(
        plugin_bears_scripts(&app, &name),
        "a plugin exporting `_acacia_scripts` must be detected as script-bearing"
    );

    // Wire: registers `Ticker`, mints its ECS column, installs the three lifecycle
    // systems + the teardown observer. No C# host here, so ForeignClaims is empty.
    // No embedded plugin in this dylib test, so the host-image list is empty.
    wire_native_rust_scripts(&mut app, &[]).expect("wiring a valid script plugin should succeed");

    // Author a `Ticker` on an entity, exactly as a node loader stages authored
    // script fields.
    PendingScriptFields::register(&mut app.world);
    let entity = app.world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields_with_enabled(
        TICKER.to_owned(),
        acacia_scripting_core::field_tlv::encode_fields(&[]),
        true,
    );
    app.world.add_component(entity, pending);

    // Boot attach claims the authored name and constructs the instance; no update
    // has run yet.
    run_native_boot_attach(&mut app).expect("boot attach should succeed");
    assert_eq!(
        read_counter(&app, "script_plugin", b"script_plugin_update_count\0"),
        0,
        "attach alone must not run Update"
    );

    // Each frame the installed Update runner ticks the attached `Ticker`. The
    // first frame initializes the schedule (`run_once`); later frames just update.
    app.run_once();
    assert_eq!(
        read_counter(&app, "script_plugin", b"script_plugin_update_count\0"),
        1,
        "the wired Update system must tick the attached script once per frame"
    );
    app.update();
    assert_eq!(
        read_counter(&app, "script_plugin", b"script_plugin_update_count\0"),
        2
    );

    // Despawn fires the teardown observer synchronously -> `Ticker::on_destroy`.
    assert_eq!(
        read_counter(&app, "script_plugin", b"script_plugin_destroy_count\0"),
        0,
        "OnDestroy must not have run before despawn"
    );
    assert!(app.world.despawn(entity), "the entity should despawn");
    assert_eq!(
        read_counter(&app, "script_plugin", b"script_plugin_destroy_count\0"),
        1,
        "the wired teardown observer must run OnDestroy on despawn"
    );
}

/// A script inside a real plugin dylib can read an engine resource.
///
/// This is the one test that can catch the identity break, and it has to cross a
/// real dylib boundary to do it: the fixture is compiled as its own cargo graph,
/// so the `TypeId` it mints for `TimeResource` is a different number from the
/// host's. Look the resource up by that plugin-local id and the world's resource
/// map misses, silently, and `cx.resource::<TimeResource>()` hands the script
/// `None` even though the host inserted the resource. Every in-process test shares
/// one compilation graph with the host and passes either way.
///
/// So: insert `TimeResource` host-side with a distinctive `delta_time`, tick, and
/// require that the script - over in the dylib - read back that exact value.
#[cfg(all(feature = "native-plugin-dylib", feature = "acacia-input"))]
#[test]
fn a_script_in_a_plugin_dylib_reads_an_engine_resource_by_name() {
    let _fixture_guard = crate::tests::lock_native_plugin_fixture();
    let dylib = build_fixture("script-plugin");
    let mut app = App::new();
    app.load_dylib_plugin(&dylib)
        .expect("the script plugin should load through the native vehicle");
    reset_counters(&app, "script_plugin", b"script_plugin_reset\0");

    // A value no default path produces, so observing it proves the read reached
    // *this* resource rather than a freshly defaulted one.
    const DELTA: f32 = 0.1875;
    app.world.insert_resource(TimeResource {
        delta_time: DELTA,
        ..Default::default()
    });

    wire_native_rust_scripts(&mut app, &[]).expect("wiring a valid script plugin should succeed");

    PendingScriptFields::register(&mut app.world);
    let entity = app.world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields_with_enabled(
        TICKER.to_owned(),
        acacia_scripting_core::field_tlv::encode_fields(&[]),
        true,
    );
    app.world.add_component(entity, pending);
    run_native_boot_attach(&mut app).expect("boot attach should succeed");

    app.run_once();
    assert_eq!(
        read_counter(&app, "script_plugin", b"script_plugin_update_count\0"),
        1,
        "the script must have ticked, or the resource assertion below is vacuous"
    );

    let bits = read_u32(&app, "script_plugin", b"script_plugin_last_delta_bits\0");
    assert_ne!(
        bits,
        u32::MAX,
        "the script asked for TimeResource and got nothing: the plugin's TypeId for \
         it is not the host's, so the lookup must go through the resource name seam"
    );
    assert_eq!(
        f32::from_bits(bits),
        DELTA,
        "the script read a TimeResource, but not the one the host inserted"
    );
}

/// A game whose only scripting host is Rust still gets a live script clock.
///
/// `TimeResource` used to be inserted and ticked by the managed C# host alone, so
/// a Rust-only game ran with `delta_time` and `elapsed` pinned at zero forever -
/// every `cx.delta_time()` returned 0 and nothing that integrates over time moved.
/// This wires the native host by itself (no managed plugin anywhere) against a real
/// script dylib and requires the clock to advance both in the world and in what the
/// script reads back across the plugin boundary.
#[cfg(all(feature = "native-plugin-dylib", feature = "acacia-input"))]
#[test]
fn a_rust_only_script_host_drives_the_script_clock() {
    const FIRST: Duration = Duration::from_millis(20);
    const SECOND: Duration = Duration::from_millis(30);

    let _fixture_guard = crate::tests::lock_native_plugin_fixture();
    let dylib = build_fixture("script-plugin");
    let mut app = App::new();
    // The engine clock the script clock mirrors; no scripting host of any kind.
    app.add_plugins(MinimalPlugins);
    app.load_dylib_plugin(&dylib)
        .expect("the script plugin should load through the native vehicle");
    reset_counters(&app, "script_plugin", b"script_plugin_reset\0");

    wire_native_rust_scripts(&mut app, &[]).expect("wiring a valid script plugin should succeed");
    assert!(
        app.world.get_resource::<TimeResource>().is_some(),
        "wiring the native script host must install the script clock"
    );

    // Author and attach a `Ticker`, so the reads below come from a real script.
    PendingScriptFields::register(&mut app.world);
    let entity = app.world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields_with_enabled(
        TICKER.to_owned(),
        acacia_scripting_core::field_tlv::encode_fields(&[]),
        true,
    );
    app.world.add_component(entity, pending);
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
        read_counter(&app, "script_plugin", b"script_plugin_update_count\0"),
        1,
        "the script must have ticked, or the read-back assertion below is vacuous"
    );
    assert_eq!(
        f32::from_bits(read_u32(
            &app,
            "script_plugin",
            b"script_plugin_last_delta_bits\0"
        )),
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

/// Read the fixture's `Trail` summary back across the FFI boundary.
///
/// The plugin copies its bytes into a host-owned buffer and returns the full
/// length, so the host never takes ownership of anything the plugin allocated.
#[cfg(all(feature = "native-plugin-dylib", feature = "acacia-input"))]
fn read_trail_summary(app: &App) -> String {
    let registry = app
        .world
        .get_resource::<DylibRegistry>()
        .expect("DylibRegistry is present after a plugin load");
    // SAFETY: the fixture exports this as `unsafe extern "C" fn(*mut u8, usize) -> usize`.
    let copy_out = unsafe {
        registry.symbol_value::<unsafe extern "C" fn(*mut u8, usize) -> usize>(
            "script_plugin",
            b"script_plugin_trail_summary\0",
        )
    }
    .expect("summary symbol lookup should not error")
    .expect("summary symbol should be present");

    let mut buffer = vec![0u8; 512];
    // SAFETY: `buffer` is writable for its full length.
    let len = unsafe { copy_out(buffer.as_mut_ptr(), buffer.len()) };
    assert!(len <= buffer.len(), "the summary buffer was too small");
    buffer.truncate(len);
    String::from_utf8(buffer).expect("the fixture writes UTF-8")
}

/// Authored `Vec` fields survive the crossing into a real plugin dylib.
///
/// The lists are decoded by the plugin's own deserialize thunk, so their
/// buffers (and the `String`s inside them) belong to the plugin's allocator; the
/// host only ever passes borrowed payload bytes in and copies text out. Nothing
/// here can pass unless the whole path works: TLV arrays in the staged payload,
/// the element readers inside the plugin, and the plugin's own drop on despawn.
///
/// The authored empty `tags` array is load-bearing: `Trail::default()` puts one
/// entry there, so reading back an empty list proves an authored `[]` is a value
/// rather than an absent field.
#[cfg(all(feature = "native-plugin-dylib", feature = "acacia-input"))]
#[test]
fn authored_list_fields_reach_a_script_in_a_plugin_dylib() {
    let _fixture_guard = crate::tests::lock_native_plugin_fixture();
    let dylib = build_fixture("script-plugin");
    let mut app = App::new();
    app.load_dylib_plugin(&dylib)
        .expect("the script plugin should load through the native vehicle");
    reset_counters(&app, "script_plugin", b"script_plugin_reset\0");

    wire_native_rust_scripts(&mut app, &[]).expect("wiring a valid script plugin should succeed");

    const TARGET: &str = "6f1d2e3c-4b5a-4c7d-8e9f-0a1b2c3d4e5f";
    let payload = acacia_scripting_core::field_tlv::encode_fields(&[
        (
            "weights".to_owned(),
            AuthoredValue::Array(vec![AuthoredValue::Float(1.5), AuthoredValue::Integer(-2)]),
        ),
        ("tags".to_owned(), AuthoredValue::Array(Vec::new())),
        (
            "targets".to_owned(),
            AuthoredValue::Array(vec![AuthoredValue::Str(TARGET.to_owned())]),
        ),
    ]);

    PendingScriptFields::register(&mut app.world);
    let entity = app.world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields_with_enabled(TRAIL.to_owned(), payload, true);
    app.world.add_component(entity, pending);
    run_native_boot_attach(&mut app).expect("boot attach should succeed");

    app.run_once();
    assert_eq!(
        read_trail_summary(&app),
        format!("[1.5, -2.0]|[]|{TARGET}"),
        "the plugin must see the authored lists it was staged, element for element"
    );

    // Despawn drops the instance through the plugin's own drop thunk, freeing the
    // list buffers with the allocator that made them.
    assert!(app.world.despawn(entity), "the entity should despawn");
}

/// A plain native plugin (no script payload) is not treated as script-bearing,
/// and wiring is a clean, idempotent no-op. Also the C#-less path: no
/// `ScriptTypeMap` resource is present, so the wiring runs with no foreign claims.
#[cfg(feature = "native-plugin-dylib")]
#[test]
fn plain_plugin_is_not_script_bearing_and_wiring_is_a_noop() {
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
    // Absence of the payload is a plain plugin, not an error: wiring is a no-op.
    wire_native_rust_scripts(&mut app, &[]).expect("wiring with no script plugin is a clean no-op");
    // Idempotent: a second call is still Ok.
    wire_native_rust_scripts(&mut app, &[]).expect("wiring stays a no-op on repeat");
}

/// A build that declares an embedded plugin name but whose host image carries no
/// `_acacia_scripts` (a plain embedded plugin, or none linked into the test
/// process) wires to a clean, idempotent no-op: the host-image probe is optional,
/// exactly like the dylib probe. This guards the restructured collection path -
/// which no longer early-returns just because there is no `DylibRegistry` (a
/// release embedded-host product has none) - so it must reach and safely inspect
/// the host-image source.
#[cfg(feature = "native-plugin-embedded")]
#[test]
fn embedded_plugin_name_without_host_scripts_symbol_is_a_noop() {
    let mut app = App::new();
    // No DylibRegistry (no dylib loaded), a declared embedded plugin name, and
    // no `_acacia_scripts` in the test image: the embedded probe returns Ok(None),
    // so wiring is a clean, idempotent no-op.
    wire_native_rust_scripts(&mut app, &["ghost_plugin".to_string()])
        .expect("an embedded plugin with no host scripts symbol must be a clean no-op");
    wire_native_rust_scripts(&mut app, &["ghost_plugin".to_string()])
        .expect("embedded-source wiring stays a no-op on repeat");
}

// The registry-facing assertions - manifest metadata round-trip, shared id-space
// claims, and the cross-language collision error - live in [`registry`]; the
// structural commands a dylib script issues live in [`commands`].
