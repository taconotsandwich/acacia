//! What the task binaries' integration tests share.

use std::process::Output;

/// Each of `commands` prints the same help through every spelling of the flag,
/// and needs no workspace or external tools to do it: `run` starts the binary
/// with a command and a spelling, from an empty folder that is also its `PATH`.
pub fn assert_command_help<'a>(
    commands: impl IntoIterator<Item = Vec<&'a str>>,
    run: impl Fn(&[&str], &[&str]) -> Output,
) {
    for arguments in commands {
        let mut expected = None;
        for help in [&["--help"][..], &["-h"][..], &["--", "--help"][..]] {
            let output = run(&arguments, help);

            let context = format!("{arguments:?} {help:?}");
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success(),
                "{context}: {}\n{}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(stdout.contains("just "), "{context}: {stdout}");
            if let Some(expected) = &expected {
                assert!(
                    output.stdout == *expected,
                    "{context}: help differs from the first spelling:\n{stdout}"
                );
            }
            expected = Some(output.stdout);
        }
    }
}
