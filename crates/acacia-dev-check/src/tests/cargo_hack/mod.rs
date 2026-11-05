use super::*;

#[test]
fn version_requires_the_exact_executable_release() {
    assert!(validate_version("cargo-hack 0.6.45\n", "0.6.45").is_ok());
    for output in [
        "cargo-hack 0.6.44",
        "cargo-hack 0.6.450",
        "cargo-hack 0.6.45-dev",
        "",
    ] {
        assert!(
            validate_version(output, "0.6.45")
                .unwrap_err()
                .contains(INSTALL_HINT)
        );
    }
    for kind in [io::ErrorKind::TimedOut, io::ErrorKind::Interrupted] {
        let error = require_version(Path::new("."), |command| {
            assert_eq!(command.get_program(), "cargo");
            assert_eq!(
                command.get_args().collect::<Vec<_>>(),
                ["hack", "--version"]
            );
            assert_eq!(command.get_current_dir(), Some(Path::new(".")));
            Err(io::Error::new(kind, "supervisor stopped version probe"))
        })
        .unwrap_err();
        assert!(
            error.contains("supervisor stopped version probe"),
            "{error}"
        );
    }
}
