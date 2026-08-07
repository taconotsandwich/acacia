//! End-to-end native (Rust) script execution in headless editor play mode.
//!
//! Unlike `scripted_play` (C#/CoreCLR), this needs no dotnet: it builds the
//! `script-plugin` cdylib fixture, declares it in a scratch project's
//! `[native_plugins]`, authors scripts on a node, and drives the real
//! [`RuntimePlayBackend`]. Three things have to hold:
//!
//! - Entering play on an authored Rust-scripts world must not be rejected as
//!   "unbuilt" just because no C# assembly is present: a native-plugin project
//!   keeps its per-node script tables through canonicalization, so they become
//!   the runtime's pending script fields.
//! - Stepping must actually tick the attached Rust script - observed through the
//!   fixture's process-global update counter, read across the FFI boundary via a
//!   probe handle onto the same (resident, leaked) library the play session
//!   loads.
//! - The editor's headless input channel must reach a Rust script the same way
//!   it reaches a C# one, through the host's `InputResource`.

use std::path::{Path, PathBuf};

use acacia_editor_play::PlayModeBackend;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_node::NodeFile;

mod native_plugin;

use native_plugin::{
    build_fixture, probe_for, read_input_held_count, read_input_update_count, read_update_count,
};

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

/// An authoring world with one node carrying an authored script table per entry
/// in `scripts` - exactly what the editor writes when Rust scripts are attached.
fn authored_world(scripts: &[&str]) -> NodeFile {
    let tables = scripts
        .iter()
        .map(|script| format!("[node.scripts.\"{script}\"]\n"))
        .collect::<String>();
    toml::from_str(&format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-0000000000bb"
name = "NativeScripted"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000b1"
name = "Spinner"
dimension = "3d"
order = 0

{tables}"#
    ))
    .expect("authored world parses")
}

/// A scratch project directory unique to `slot`, so tests never share one.
fn scratch_project(slot: &str) -> PathBuf {
    let project =
        std::env::temp_dir().join(format!("acacia-rt-native-{slot}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    project
}

#[test]
fn native_rust_script_enters_play_and_ticks() {
    let plugin_dir = build_fixture("tick")
        .canonicalize()
        .expect("staged fixture dir canonicalizes");

    // A probe handle onto the (process-global) fixture statics: the play session
    // leaks its own load of the same resident image, so this probe observes the
    // ticks the wired Update system drives.
    let probe = probe_for(&plugin_dir);

    let project = scratch_project("tick");
    write_project(&project, &plugin_dir);
    let world = authored_world(&["script_plugin::Ticker"]);

    let mut backend = RuntimePlayBackend::new();
    // An authored Rust-scripts world must be legal to enter even though no C#
    // was built - it must not be rejected as "unbuilt scripts".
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

/// Keys injected through the editor's headless input channel reach a Rust script
/// inside a real plugin dylib.
///
/// `Ticker` rides along on the same node so every assertion about the input
/// counter is anchored to a script that demonstrably ran that frame: without it,
/// "the input counter stayed at zero" would also be true of a session that never
/// ticked anything at all.
///
/// The backend applies pending input before it ticks the frame, so a key sent
/// before N steps is held for all N of them.
#[test]
fn native_rust_script_reads_injected_keyboard_input() {
    let plugin_dir = build_fixture("input")
        .canonicalize()
        .expect("staged fixture dir canonicalizes");
    let probe = probe_for(&plugin_dir);

    let project = scratch_project("input");
    write_project(&project, &plugin_dir);
    let world = authored_world(&["script_plugin::Ticker", "script_plugin::InputCounter"]);

    let mut backend = RuntimePlayBackend::new();
    backend
        .enter(&world, &project)
        .expect("entering play on an authored Rust-scripts world must succeed");

    // Nothing pressed: the script runs and reads the input resource, and reads
    // it as not held.
    backend.step(2).expect("stepping should succeed");
    assert_eq!(
        read_update_count(&probe),
        2,
        "the scripts on the node must tick, or the input assertions are vacuous"
    );
    assert_eq!(
        read_input_update_count(&probe),
        2,
        "the input-reading script must resolve the host's InputResource each frame"
    );
    assert_eq!(
        read_input_held_count(&probe),
        0,
        "no key was injected, so nothing must read as held"
    );

    // A held key persists across frames without being re-sent, so all three
    // stepped frames see it.
    backend
        .send_input(&["Space".to_string()])
        .expect("queueing keyboard input should succeed");
    backend.step(3).expect("stepping should succeed");
    assert_eq!(
        read_input_held_count(&probe),
        3,
        "the injected key must be held for every frame stepped after it was sent"
    );
    assert_eq!(read_update_count(&probe), 5);

    // Release: the up edge lands on the next applied frame, and the count must
    // stop advancing from there.
    backend
        .send_input(&[])
        .expect("releasing keyboard input should succeed");
    backend.step(2).expect("stepping should succeed");
    assert_eq!(
        read_input_held_count(&probe),
        3,
        "a released key must not keep counting"
    );
    assert_eq!(
        read_update_count(&probe),
        7,
        "the scripts keep ticking after the release, so the count above is a real stop"
    );

    backend.exit().expect("exiting play should succeed");
    assert!(!backend.is_active());

    let _ = std::fs::remove_dir_all(&project);
}
