use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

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
    let (preflight_bin, checker) = install_check_mode_fakes(temp.path());
    let path = prepend_path(&preflight_bin);
    for action in ["plan", "check"] {
        let output = runner_command(&justfile)
            .args([action, "fixture"])
            .env("BASH_ENV", startup.to_string_lossy().replace('\\', "/"))
            .env(
                "LINE_ENDINGS_CHECKER",
                checker.to_string_lossy().replace('\\', "/"),
            )
            .env("PATH", &path)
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

fn install_check_mode_fakes(root: &Path) -> (PathBuf, PathBuf) {
    let bin = root.join("preflight-bin");
    fs::create_dir(&bin).unwrap();
    let cargo = bin.join("cargo");
    fs::write(
        &cargo,
        r#"#!/usr/bin/env bash
jq -cn --arg executable "$LINE_ENDINGS_CHECKER" '{reason:"compiler-artifact",target:{name:"acacia-dev-check",kind:["bin"]},executable:$executable}'
"#,
    )
    .unwrap();
    make_executable(&cargo);

    let checker = bin.join("acacia-dev-check");
    fs::write(
        &checker,
        r#"#!/usr/bin/env bash
if [ "$1" = check ] && [ "$2" = environment ]; then
    jq -cn '[]'
else
    exit 2
fi
"#,
    )
    .unwrap();
    make_executable(&checker);
    (bin, checker)
}

fn prepend_path(directory: &Path) -> OsString {
    std::env::join_paths(
        std::iter::once(directory.to_path_buf())
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap()
}

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;

    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(path, permissions).unwrap();
}

#[cfg(not(unix))]
fn make_executable(_: &Path) {}

fn runner_command(justfile: &Path) -> Command {
    let runner = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/just/run-steps");
    let mut command = bash_command();
    command
        .arg(runner.to_string_lossy().replace('\\', "/"))
        .arg(justfile.to_string_lossy().replace('\\', "/"));
    command
}

pub(super) fn bash_command() -> Command {
    let bash = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|dir| dir.join(format!("bash{}", std::env::consts::EXE_SUFFIX)))
        .find(|path| path.is_file())
        .expect("Bash on PATH");
    Command::new(bash)
}

#[test]
fn runner_accepts_absolute_windows_build_folders() {
    let temp = tempfile::tempdir().unwrap();
    let justfile = temp.path().join("justfile");
    for folder in [
        "C:/build/output",
        "C:\\build\\output",
        "//server/share/build",
        "C:relative",
        "relative/build",
    ] {
        let row = serde_json::json!({"id":"fixture.pass", "folders":[folder]}).to_string();
        fs::write(temp.path().join("groups.jsonl"), format!("{row}\n")).unwrap();
        fs::write(
            &justfile,
            r#"
[group("fixture")]
[metadata("id=fixture.pass", "host=any", "timeout=30")]
pass:
[metadata("groups=fixture")]
groups:
    @cat groups.jsonl
"#,
        )
        .unwrap();
        let output = runner_command(&justfile)
            .args(["plan", "fixture", "--json"])
            .output()
            .unwrap();
        if folder.contains("relative") {
            assert_eq!(output.status.code(), Some(2));
            assert!(
                String::from_utf8_lossy(&output.stderr)
                    .contains("folders must be an array of absolute paths")
            );
        } else {
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let plan: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(plan["steps"][0]["folders"][0], folder.replace('\\', "/"));
        }
    }
}
