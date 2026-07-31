//! End-to-end native (Rust) script execution in headless editor play mode.
//!
//! Unlike `scripted_play` (C#/CoreCLR), this needs no dotnet: it builds the
//! `script-plugin` cdylib fixture, declares it in a scratch project's
//! `[native_plugins]`, authors a `Ticker` on a node, and drives the real
//! [`RuntimePlayBackend`]. This closes the S9 loop end to end:
//!
//! - Entering play on an authored Rust-scripts world must **not** be rejected as
//!   "unbuilt" just because no C# assembly is present (the S9 `enter` fix): a
//!   native-plugin project keeps its per-node script tables through
//!   canonicalization, so they become the runtime's pending script fields.
//! - Stepping must actually tick the attached Rust script - observed through the
//!   fixture's process-global update counter, read across the FFI boundary via a
//!   probe handle onto the same (resident, leaked) library the play session loads.

use std::path::{Path, PathBuf};
use std::process::Command;

use acacia_app::app::DylibRegistry;
use acacia_app::App;
use acacia_editor_play::PlayModeBackend;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_node::NodeFile;

/// Directory of the sibling `acacia-dylib/tests/fixtures/script-plugin` cdylib.
fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("acacia-dylib")
        .join("tests")
        .join("fixtures")
        .join("script-plugin")
}

/// Build the fixture cdylib and return the path to its compiled library. The
/// fixture is a standalone workspace built in its own target dir, so
/// `CARGO_TARGET_DIR` is cleared to keep it off the caller's. `CARGO_BUILD_TARGET`
/// is cleared with it: the returned `dylib_output_path` is the host-default
/// `<crate dir>/target/debug`, and the library is dlopen'd in this process, so it
/// must be built host-native and land in that layout.
fn build_fixture() -> PathBuf {
    let dir = fixture_dir();
    let output = Command::new(env!("CARGO"))
        .arg("build")
        .current_dir(&dir)
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_TARGET")
        .output()
        .expect("failed to run cargo build for the script-plugin fixture");
    assert!(
        output.status.success(),
        "cargo build failed for the script-plugin fixture:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    acacia_dylib::dylib_output_path(&dir, "script-plugin", "debug")
}

/// Read the fixture's `Ticker::update` counter through a probe plugin handle.
fn read_update_count(probe: &App) -> usize {
    let registry = probe
        .world
        .get_resource::<DylibRegistry>()
        .expect("probe DylibRegistry present after load");
    // SAFETY: the fixture exports `script_plugin_update_count` as
    // `extern "C" fn() -> usize`.
    let getter = unsafe {
        registry.symbol_value::<extern "C" fn() -> usize>(
            "script_plugin",
            b"script_plugin_update_count\0",
        )
    }
    .expect("counter symbol lookup should not error")
    .expect("counter symbol should be present");
    getter()
}

/// Reset the fixture's process-global counters to a known baseline.
fn reset_counters(probe: &App) {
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

/// Write a scratch project whose only scripts are the native `script-plugin`,
/// declared by absolute path in `[native_plugins]`.
fn write_project(project: &Path, plugin_dir: &Path) {
    std::fs::create_dir_all(project.join("assets/worlds")).unwrap();
    std::fs::write(
        project.join("acacia.toml"),
        format!(
            r#"[project]
name = "native-scripted"
version = "0.1.0"

[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[native_plugins]
script_plugin = {{ path = '{}', importers = false }}
"#,
            plugin_dir.display()
        ),
    )
    .unwrap();
}

/// An authoring world with one node carrying an authored `script_plugin::Ticker`
/// script table - exactly what the editor writes when a Rust script is attached.
fn authored_world() -> NodeFile {
    toml::from_str(
        r#"[node_file]
id = "00000000-0000-0000-0000-0000000000bb"
name = "NativeScripted"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000b1"
name = "Spinner"
dimension = "3d"
order = 0

[node.scripts."script_plugin::Ticker"]
"#,
    )
    .expect("authored world parses")
}

#[test]
fn native_rust_script_enters_play_and_ticks() {
    let dylib = build_fixture();
    let plugin_dir = fixture_dir()
        .canonicalize()
        .expect("fixture dir canonicalizes");

    // A probe handle onto the (process-global) fixture statics: the play session
    // leaks its own load of the same resident image, so this probe observes the
    // ticks the wired Update system drives.
    let mut probe = App::new();
    probe
        .load_dylib_plugin(&dylib)
        .expect("probe load of the fixture should succeed");
    reset_counters(&probe);

    let project = std::env::temp_dir().join(format!("acacia-rt-native-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    write_project(&project, &plugin_dir);
    let world = authored_world();

    let mut backend = RuntimePlayBackend::new();
    // The S9 fix: an authored Rust-scripts world must be legal to enter even
    // though no C# was built - it must not be rejected as "unbuilt scripts".
    let enter = backend
        .enter(&world, &project)
        .expect("entering play on an authored Rust-scripts world must succeed");
    assert!(
        enter
            .logs
            .iter()
            .any(|log| log.message.contains("Loaded native plugin 'script-plugin'")),
        "the native plugin should load for play: {:?}",
        enter.logs
    );
    // Attach ran during enter; the Update system has not ticked yet.
    assert_eq!(
        read_update_count(&probe),
        0,
        "attaching the script during enter must not tick it"
    );

    backend
        .step(3)
        .expect("stepping the play world should succeed");
    assert_eq!(
        read_update_count(&probe),
        3,
        "the attached Rust script must tick once per stepped frame"
    );

    backend.exit().expect("exiting play should succeed");
    assert!(!backend.is_active());

    let _ = std::fs::remove_dir_all(&project);
}
