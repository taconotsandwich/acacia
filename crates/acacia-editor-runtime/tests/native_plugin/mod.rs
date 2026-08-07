//! Building, staging and observing the `script-plugin` cdylib fixture.
//!
//! Shared by the integration tests that drive native (Rust) scripts through a
//! real play session. Each test binary uses a different part of it.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

use acacia_app::app::DylibRegistry;
use acacia_app::App;

/// Directory of the sibling `acacia-dylib/tests/fixtures/script-plugin` cdylib.
pub fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("acacia-dylib")
        .join("tests")
        .join("fixtures")
        .join("script-plugin")
}

/// Build the fixture cdylib and stage a crate-shaped plugin directory under
/// `slot`, returning that directory.
///
/// Every test passes its own `slot`, for two reasons: a script-bearing dylib
/// stays resident for the life of the process once a play session loads it, so
/// rewriting the file underneath it would corrupt the mapped image; and two
/// distinct staged paths dlopen as two distinct images, giving each test its own
/// copy of the fixture's process-global counters.
///
/// `CARGO_BUILD_TARGET` is cleared: the staging copy reads the flat
/// `<shared target>/debug` layout and the library is dlopen'd in-process, so the
/// build must stay host-native.
pub fn build_fixture(slot: &str) -> PathBuf {
    let dir = fixture_dir();
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace = manifest_dir
        .parent()
        .and_then(Path::parent)
        .expect("editor-runtime must live under crates/");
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
        .current_dir(&dir)
        .env("CARGO_TARGET_DIR", &shared_target)
        .env_remove("CARGO_BUILD_TARGET")
        .output()
        .expect("failed to run cargo build for the script-plugin fixture");
    assert!(
        output.status.success(),
        "cargo build failed for the script-plugin fixture:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    let staged_dir = shared_target
        .join("staged")
        .join(std::process::id().to_string())
        .join(slot)
        .join("script-plugin");
    let staged_dylib = acacia_dylib::dylib_output_path(&staged_dir, "script-plugin", "debug");
    std::fs::create_dir_all(staged_dylib.parent().expect("staged dylib has a parent"))
        .expect("create staged fixture target");
    std::fs::copy(dir.join("Cargo.toml"), staged_dir.join("Cargo.toml"))
        .expect("stage fixture manifest");
    std::fs::copy(
        shared_target
            .join("debug")
            .join(acacia_dylib::dylib_filename("script-plugin")),
        &staged_dylib,
    )
    .expect("stage fixture dylib");
    staged_dir
}

/// Read one of the fixture's `usize` counters through a probe plugin handle.
pub fn read_counter(probe: &App, symbol: &[u8]) -> usize {
    let registry = probe
        .world
        .get_resource::<DylibRegistry>()
        .expect("probe DylibRegistry present after load");
    // SAFETY: the fixture exports each counter getter as
    // `extern "C" fn() -> usize`.
    let getter =
        unsafe { registry.symbol_value::<extern "C" fn() -> usize>("script_plugin", symbol) }
            .expect("counter symbol lookup should not error")
            .expect("counter symbol should be present");
    getter()
}

/// How many times the fixture's `Ticker::update` has run.
pub fn read_update_count(probe: &App) -> usize {
    read_counter(probe, b"script_plugin_update_count\0")
}

/// How many `InputCounter::update` calls resolved the host's `InputResource`.
pub fn read_input_update_count(probe: &App) -> usize {
    read_counter(probe, b"script_plugin_input_update_count\0")
}

/// How many `InputCounter::update` calls saw the Space key held.
pub fn read_input_held_count(probe: &App) -> usize {
    read_counter(probe, b"script_plugin_input_held_count\0")
}

/// Reset the fixture's process-global counters to a known baseline.
pub fn reset_counters(probe: &App) {
    let registry = probe
        .world
        .get_resource::<DylibRegistry>()
        .expect("probe DylibRegistry present after load");
    // SAFETY: the fixture exports `script_plugin_reset` as `extern "C" fn()`.
    let reset = unsafe {
        registry.symbol_value::<extern "C" fn()>("script_plugin", b"script_plugin_reset\0")
    }
    .expect("reset symbol lookup should not error")
    .expect("reset symbol should be present");
    reset();
}

/// Load a staged fixture copy into a probe app whose only job is reading the
/// counters the play session's own load of the same image writes.
pub fn probe_for(plugin_dir: &Path) -> App {
    let dylib = acacia_dylib::dylib_output_path(plugin_dir, "script-plugin", "debug");
    let mut probe = App::new();
    probe
        .load_dylib_plugin(&dylib)
        .expect("probe load of the fixture should succeed");
    reset_counters(&probe);
    probe
}
