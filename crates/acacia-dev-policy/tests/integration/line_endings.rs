use std::{fs, path::Path, process::Command};

#[test]
fn runner_parses_lf_jq_output_and_crlf_test_reports() {
    let temp = tempfile::tempdir().unwrap();
    let justfile = temp.path().join("justfile");
    fs::write(
        &justfile,
        r#"
[group("fixture")]
[metadata("id=fixture.dotnet", "host=any", "timeout=30", "kind=dotnet")]
dotnet:
    @printf 'Total tests: 3\r\n     Passed: 3\r\n Total time: 0.1 Seconds\r\n'
"#,
    )
    .unwrap();
    let startup = temp.path().join("startup.sh");
    fs::write(
        &startup,
        r#"
jq() {
    if [ "${1-}" = --binary ]; then
        command jq "$@"
    else
        command jq "$@" | sed 's/$/\r/'
    fi
}
"#,
    )
    .unwrap();
    let runner = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/just/run-steps");
    let bash = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|dir| dir.join(format!("bash{}", std::env::consts::EXE_SUFFIX)))
        .find(|path| path.is_file())
        .expect("Bash on PATH");
    for action in ["plan", "check"] {
        let output = Command::new(&bash)
            .arg(runner.to_string_lossy().replace('\\', "/"))
            .arg(justfile.to_string_lossy().replace('\\', "/"))
            .args([action, "fixture"])
            .env("BASH_ENV", startup.to_string_lossy().replace('\\', "/"))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{action}: stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(!output.stdout.contains(&b'\r'));
        if action == "check" {
            assert!(String::from_utf8_lossy(&output.stdout).lines().any(|line| {
                line.split_whitespace()
                    .take(2)
                    .eq(["passed", "fixture.dotnet"])
            }));
        }
    }
}
