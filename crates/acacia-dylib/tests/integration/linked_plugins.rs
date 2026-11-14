use std::path::PathBuf;

use crate::lock_phase_gate;

/// Builds and runs the fixture that links two plugins into one executable, and
/// returns what it printed.
fn run_linked_host(release: bool) -> String {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let fixture_dir = manifest_dir.join("tests/fixtures/linked-host");
    let target_dir = manifest_dir
        .join("../..")
        .join(std::env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into()))
        .join("fixture-plugins/linked-host");

    let mut command = std::process::Command::new(env!("CARGO"));
    command
        .args(["run", "--locked", "--quiet"])
        .current_dir(&fixture_dir)
        .env("CARGO_TARGET_DIR", target_dir)
        .env_remove("CARGO_BUILD_TARGET");
    if release {
        command.arg("--release");
    }
    let output = command.output().expect("run the linked host fixture");
    assert!(
        output.status.success(),
        "the linked host fixture failed ({}):\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr),
    );
    String::from_utf8(output.stdout).expect("the fixture prints UTF-8")
}

const EXPECTED: &str = "\
load a
plugins linked_plugin_a,linked_plugin_b
value 1
value 2
binding 2
binding 7
error linked-plugin-a failed
unload a
done
";

/// Two plugins link into one executable without their symbols colliding. Each one
/// runs its lifecycle, its exports stay reachable by name the way a C# import finds
/// them, and the error it reports reaches the engine's copy.
#[test]
fn two_plugins_link_into_one_executable() {
    let _phase_gate_guard = lock_phase_gate();
    assert_eq!(run_linked_host(false), EXPECTED);
}

/// Fat LTO and dropping unreferenced code are what a shipped executable goes
/// through, and nothing in the host names these exports directly.
#[test]
fn linked_exports_survive_a_release_link() {
    let _phase_gate_guard = lock_phase_gate();
    assert_eq!(run_linked_host(true), EXPECTED);
}
