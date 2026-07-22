//! End-to-end tests for editor-play native-plugin loading.
//!
//! These drive [`setup_native_play_plugins`] - the exact entry the editor play
//! backend calls - against the sibling `script-plugin` cdylib fixture: it is
//! loaded through the ordinary native-plugin vehicle, wired, its authored
//! `Ticker` attached, ticked through the installed lifecycle system, and torn
//! down on despawn, all observed through the fixture's process-global counters.
//! A second session proves the per-world wiring re-runs on a fresh play world,
//! and the missing-artifact path proves the fatal, actionable error surface.
//!
//! Gated on `scripting-rs`: without the feature the wiring is stubbed out.

use std::path::PathBuf;
use std::process::Command;

use acacia_app::app::DylibRegistry;
use acacia_app::App;
use acacia_scripting_core::PendingScriptFields;

use super::{lock_native_plugin_fixture, setup_native_play_plugins};

/// The fixture's derived script name: `<crate>::<Type>`, hyphens normalized.
const TICKER: &str = "script_plugin::Ticker";

/// The native behaviour manifest filename the play entry emits into `scripts_dir`.
const NATIVE_MANIFEST: &str = "native_behavior_manifest.json";

/// Directory of a sibling `acacia-dylib/tests/fixtures/<name>` cdylib crate.
fn fixture_dir(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("acacia-dylib")
        .join("tests")
        .join("fixtures")
        .join(name)
}

/// Build a cdylib fixture and return the path to its compiled library. The
/// fixtures are standalone workspaces built in their own target dir, so
/// `CARGO_TARGET_DIR` is cleared to keep them off the caller's.
fn build_fixture(name: &str) -> PathBuf {
    let dir = fixture_dir(name);
    let output = Command::new(env!("CARGO"))
        .arg("build")
        .current_dir(&dir)
        .env_remove("CARGO_TARGET_DIR")
        .output()
        .unwrap_or_else(|err| panic!("failed to run cargo build for fixture `{name}`: {err}"));
    assert!(
        output.status.success(),
        "cargo build failed for fixture `{name}`:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    acacia_dylib::dylib_output_path(&dir, name, "debug")
}

/// Read one of the fixture's `usize`-returning exported counters through a
/// loaded plugin handle.
fn read_counter(app: &App, symbol: &[u8]) -> usize {
    let registry = app
        .world
        .get_resource::<DylibRegistry>()
        .expect("DylibRegistry is present after a plugin load");
    // SAFETY: the fixture exports each counter getter as `extern "C" fn() -> usize`.
    let getter =
        unsafe { registry.symbol_value::<extern "C" fn() -> usize>("script_plugin", symbol) }
            .expect("counter symbol lookup should not error")
            .expect("counter symbol should be present");
    getter()
}

/// Reset the fixture's process-global counters to a known baseline.
fn reset_counters(app: &App) {
    let registry = app
        .world
        .get_resource::<DylibRegistry>()
        .expect("DylibRegistry is present after a plugin load");
    // SAFETY: the fixture exports `script_plugin_reset` as `extern "C" fn()`.
    let reset = unsafe {
        registry.symbol_value::<extern "C" fn()>("script_plugin", b"script_plugin_reset\0")
    }
    .expect("reset symbol lookup should not error")
    .expect("reset symbol should be present");
    reset();
}

/// Author a `Ticker` on a fresh entity, exactly as a node loader stages authored
/// script fields, and return the entity.
fn stage_ticker(app: &mut App) -> acacia_core::Entity {
    PendingScriptFields::register(&mut app.world);
    let entity = app.world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields_with_enabled(
        TICKER.to_owned(),
        acacia_scripting_core::field_tlv::encode_fields(&[]),
        true,
    );
    app.world.add_component(entity, pending);
    entity
}

/// The full editor-play happy path plus a second session: load a script-bearing
/// plugin through the play entry, wire + attach its `Ticker`, tick it, tear it
/// down on despawn, drop the session App (never crashing on the leaked-resident
/// library), then replay in a fresh session.
#[test]
fn native_play_plugins_load_wire_attach_tick_teardown_and_replay() {
    let _fixture_guard = lock_native_plugin_fixture();
    let dylib = build_fixture("script-plugin");
    let crate_dir = fixture_dir("script-plugin");
    let scripts_dir = tempfile::tempdir().expect("scripts dir");

    // A probe handle onto the (process-global) fixture statics: loaded once,
    // kept alive for the whole test to reset + read the counters. Each session
    // under test leaks its OWN handle to the same resident image, so the probe
    // observes the ticks the wired systems drive.
    let mut probe = App::new();
    probe
        .load_dylib_plugin(&dylib)
        .expect("probe load of the fixture should succeed");
    reset_counters(&probe);

    // Session 1.
    {
        let mut app = App::new();
        let entity = stage_ticker(&mut app);

        setup_native_play_plugins(
            &mut app,
            &[("script-plugin".to_owned(), crate_dir.clone())],
            scripts_dir.path(),
        )
        .expect("loading + wiring a valid script plugin should succeed");

        // Wiring emitted the editor-facing native behaviour manifest, extracted
        // from the just-wired registry: the fixture's script and every one of its
        // `#[field]`s - scalar, string, and the two reference kinds - with honest
        // defaults, in the exact JSON shape the editor reads. This is the whole
        // derive -> ABI -> registry -> manifest field path, proven end to end.
        let manifest_path = scripts_dir.path().join(NATIVE_MANIFEST);
        let manifest: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(&manifest_path)
                .expect("wiring a script-bearing plugin must write the native behaviour manifest"),
        )
        .expect("the emitted manifest must be valid JSON");
        assert_eq!(manifest["schemaVersion"], serde_json::json!(1));
        let behavior = &manifest["behaviors"][0];
        assert_eq!(behavior["fullName"], serde_json::json!(TICKER));
        assert_eq!(behavior["name"], serde_json::json!("Ticker"));
        assert_eq!(behavior["dimension"], serde_json::json!("general"));
        // Fields keep declaration order; each maps to its editor type + honest default.
        let fields = behavior["fields"]
            .as_array()
            .expect("behaviour carries a fields array");
        let extracted: Vec<(&str, &serde_json::Value, &serde_json::Value)> = fields
            .iter()
            .map(|f| {
                (
                    f["name"].as_str().expect("field name is a string"),
                    &f["ty"]["kind"],
                    &f["defaultValue"],
                )
            })
            .collect();
        assert_eq!(
            extracted,
            vec![
                ("speed", &serde_json::json!("u32"), &serde_json::json!(0)),
                (
                    "label",
                    &serde_json::json!("string"),
                    &serde_json::json!("")
                ),
                (
                    "target",
                    &serde_json::json!("entityRef"),
                    &serde_json::json!("")
                ),
                (
                    "texture",
                    &serde_json::json!("assetRef"),
                    &serde_json::json!("")
                ),
            ],
            "the manifest must carry every #[field] with its editor type + default"
        );

        // The script-bearing library was leaked out of the session registry so
        // the session teardown can never dlclose it (the S8 invariant).
        assert!(
            !app.world
                .get_resource::<DylibRegistry>()
                .expect("session registry exists after a load")
                .is_loaded("script_plugin"),
            "a script-bearing plugin must be leaked out of the session registry after wiring"
        );

        // Attach ran inside setup; no Update yet.
        assert_eq!(
            read_counter(&probe, b"script_plugin_update_count\0"),
            0,
            "attach alone must not run Update"
        );
        app.run_once();
        assert_eq!(
            read_counter(&probe, b"script_plugin_update_count\0"),
            1,
            "the wired Update system must tick the attached script once per frame"
        );
        app.update();
        assert_eq!(read_counter(&probe, b"script_plugin_update_count\0"), 2);

        // Despawn fires the teardown observer synchronously -> `Ticker::on_destroy`.
        assert!(app.world.despawn(entity), "the entity should despawn");
        assert_eq!(
            read_counter(&probe, b"script_plugin_destroy_count\0"),
            1,
            "the wired teardown observer must run OnDestroy on despawn"
        );
        // Dropping the session App must not crash on the leaked-resident library:
        // its DylibRegistry no longer owns the script plugin, so nothing dlcloses
        // it while blob columns still reference its thunks.
    }

    // Session 2: a fresh play world re-wires through the install-once guard,
    // which lives in the (fresh) session world - so it re-runs cleanly.
    {
        let mut app = App::new();
        let _entity = stage_ticker(&mut app);
        setup_native_play_plugins(
            &mut app,
            &[("script-plugin".to_owned(), crate_dir.clone())],
            scripts_dir.path(),
        )
        .expect("a second play session should load + wire the plugin again");
        app.run_once();
        assert_eq!(
            read_counter(&probe, b"script_plugin_update_count\0"),
            3,
            "a second play session must attach + tick the script into its fresh world"
        );
    }
}

/// A plain (script-less) plugin loads through the same play entry, is NOT leaked
/// (it stays in the session registry and unloads normally on teardown), and
/// wiring is a clean no-op.
#[test]
fn plain_plugin_loads_through_play_entry_and_is_not_leaked() {
    let _fixture_guard = lock_native_plugin_fixture();
    let crate_dir = fixture_dir("test-plugin");
    build_fixture("test-plugin");
    let scripts_dir = tempfile::tempdir().expect("scripts dir");

    let mut app = App::new();
    setup_native_play_plugins(
        &mut app,
        &[("test-plugin".to_owned(), crate_dir)],
        scripts_dir.path(),
    )
    .expect("a plain plugin should load through the play entry");
    assert!(
        app.world
            .get_resource::<DylibRegistry>()
            .expect("session registry exists after a load")
            .is_loaded("test_plugin"),
        "a script-less plugin must stay in the session registry (not leaked)"
    );
    // No native scripts were wired, so no manifest is written (nothing to list).
    assert!(
        !scripts_dir.path().join(NATIVE_MANIFEST).exists(),
        "a script-less plugin must not emit a native behaviour manifest"
    );
}

/// A missing plugin artifact is a fatal, actionable error - not a panic - so the
/// editor's normal failure path surfaces it and the editor process survives.
#[test]
fn missing_plugin_artifact_is_a_fatal_actionable_error() {
    let missing = tempfile::tempdir().expect("tempdir");
    let scripts_dir = tempfile::tempdir().expect("scripts dir");
    let mut app = App::new();
    let err = setup_native_play_plugins(
        &mut app,
        &[("ghost".to_owned(), missing.path().to_path_buf())],
        scripts_dir.path(),
    )
    .expect_err("a missing plugin dylib must be a hard error");
    assert!(
        err.contains("ghost") && err.contains("no compiled dylib") && err.contains("cargo build"),
        "the error must name the plugin and tell the user to build it: {err}"
    );
}

/// An empty plugin set is a clean no-op (no registry, no wiring).
#[test]
fn empty_plugin_set_is_a_noop() {
    let scripts_dir = tempfile::tempdir().expect("scripts dir");
    let mut app = App::new();
    setup_native_play_plugins(&mut app, &[], scripts_dir.path())
        .expect("no plugins is a clean no-op");
    assert!(
        app.world.get_resource::<DylibRegistry>().is_none(),
        "an empty plugin set must not create a DylibRegistry"
    );
}
