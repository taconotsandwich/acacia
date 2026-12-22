//! The command line of the player binary.

use std::process::Command;

/// A malformed `--set` stops the player before it boots, and what it prints
/// names the key at most.
#[test]
fn a_malformed_set_ends_the_player_with_exit_code_one() {
    for (arguments, message) in [
        (
            &["--set", "Inspect.Token=hunter2"][..],
            "launch key \"Inspect.Token\" is not valid",
        ),
        (&["--set=hunter2"], "a launch value needs a key"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_acacia-runtime"))
            .args(arguments)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
        assert!(stderr.contains(message), "{stderr}");
        assert!(!format!("{stdout}{stderr}").contains("hunter2"), "{stdout}{stderr}");
    }
}
