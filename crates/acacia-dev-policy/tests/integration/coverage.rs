use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

fn real_just() -> PathBuf {
    let path = std::env::var_os("PATH").expect("PATH must be set");
    std::env::split_paths(&path)
        .map(|dir| dir.join("just"))
        .find(|candidate| candidate.is_file())
        .expect("just must be on PATH")
}

fn write_executable(path: &Path, contents: &str) {
    fs::write(path, contents).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

struct CoverageHarness {
    dir: tempfile::TempDir,
}

impl CoverageHarness {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let just_dir = root.join(".config/just");
        fs::create_dir_all(&just_dir).unwrap();
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/just/coverage.just"),
            just_dir.join("coverage.just"),
        )
        .unwrap();
        fs::write(
            root.join("justfile"),
            r#"set positional-arguments
host-tiers := "any host"
cross-tiers := "web no-std"

[private]
local-ready +tools:
    @true

import ".config/just/coverage.just"
"#,
        )
        .unwrap();

        let bin = root.join("bin");
        fs::create_dir(&bin).unwrap();
        write_executable(
            &bin.join("just"),
            r#"#!/usr/bin/env bash
set -euo pipefail
case "${1-}" in
--dump)
    printf '{"recipes":{}}\n'
    ;;
plan)
    printf '%s\n' "$*" >> "$COVERAGE_STATE/just-calls"
    printf '%s\n' "$COVERAGE_PLAN_JSON"
    ;;
check)
    printf '%s\n' "$*" >> "$COVERAGE_STATE/just-calls"
    ;;
_coverage-merge)
    ;;
_coverage-report)
    shift
    case "$*" in
    *--lcov*)
        out=
        while [ "$#" -gt 0 ]; do
            if [ "$1" = --output-path ]; then out=$2; shift 2; else shift; fi
        done
        printf 'SF:src/lib.rs\nend_of_record\n' > "$out"
        ;;
    *--fail-under-lines*)
        printf 'TOTAL 10 8 80.00%%\n'
        exit "${COVERAGE_FLOOR_STATUS:-0}"
        ;;
    *--summary-only*)
        printf 'Filename Lines Cover\nTOTAL 10 8 80.00%%\n'
        ;;
    *--html*)
        out=
        while [ "$#" -gt 0 ]; do
            if [ "$1" = --output-dir ]; then out=$2; shift 2; else shift; fi
        done
        mkdir -p "$out"
        printf '<html></html>\n' > "$out/index.html"
        ;;
    esac
    ;;
*)
    echo "unexpected stub just args: $*" >&2
    exit 90
    ;;
esac
"#,
        );
        write_executable(
            &bin.join("cargo"),
            r#"#!/usr/bin/env bash
set -euo pipefail
case "${1-} ${2-}" in
"llvm-cov show-env")
    printf 'export CARGO_LLVM_COV_TARGET_DIR="%s"\n' "$PWD/target/coverage"
    printf 'export LLVM_PROFILE_FILE="%s/test-%%p.profraw"\n' "$PWD/target/coverage"
    ;;
"llvm-cov clean")
    ;;
*)
    echo "unexpected stub cargo args: $*" >&2
    exit 91
    ;;
esac
"#,
        );
        Self { dir }
    }

    fn run(&self, args: &[&str], plan_json: &str, floor_status: i32) -> Output {
        let root = self.dir.path();
        let bin = root.join("bin");
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
        Command::new(real_just())
            .current_dir(root)
            .arg("--justfile")
            .arg(root.join("justfile"))
            .arg("coverage")
            .args(args)
            .env("PATH", path)
            .env("COVERAGE_STATE", root)
            .env("COVERAGE_PLAN_JSON", plan_json)
            .env("COVERAGE_FLOOR_STATUS", floor_status.to_string())
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.dir.path().join("just-calls"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn summary(&self) -> String {
        fs::read_to_string(self.dir.path().join("coverage/rust/summary.txt")).unwrap()
    }
}

const GIVEN_2D_PLAN: &str = r#"{
    "engine_profile": {
        "source": "given",
        "label": "2d",
        "full": false,
        "requested": ["acacia-editor", "acacia-rendering2d"],
        "enabled": ["acacia-core", "acacia-editor", "acacia-rendering2d"]
    },
    "steps": [{"id": "fast.sample", "recipe": "verify::sample"}],
    "left_out": []
}"#;

const DERIVED_PLAN: &str = r#"{
    "engine_profile": {
        "source": "derived",
        "label": "derived",
        "full": false,
        "requested": ["acacia-physics2d"],
        "enabled": ["acacia-core", "acacia-physics", "acacia-physics2d"]
    },
    "steps": [{"id": "fast.sample", "recipe": "verify::sample"}],
    "left_out": []
}"#;

#[test]
fn coverage_accepts_and_forwards_engine_profile_and_names_it_in_report() {
    for flag in [
        &["rust", "--engine-profile", "2d"][..],
        &["rust", "--engine-profile=2d"][..],
    ] {
        let harness = CoverageHarness::new();
        let output = harness.run(flag, GIVEN_2D_PLAN, 0);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "{flag:?}\nstdout:\n{stdout}\nstderr:\n{stderr}"
        );

        let calls = harness.calls();
        assert_eq!(calls.len(), 2, "{calls:?}");
        assert!(calls[0].starts_with("plan "), "{calls:?}");
        assert!(calls[1].starts_with("check "), "{calls:?}");
        let expected_flag = if flag.len() == 3 {
            "--engine-profile 2d"
        } else {
            "--engine-profile=2d"
        };
        assert!(calls[0].contains(expected_flag), "{calls:?}");
        assert!(calls[1].contains(expected_flag), "{calls:?}");

        let summary = harness.summary();
        assert!(
            summary.contains("coverage: engine profile 2d (given, 3 packages)\n"),
            "{summary}"
        );
        assert!(
            stdout.contains("coverage: engine profile 2d (given, 3 packages)\n"),
            "{stdout}"
        );
    }
}

#[test]
fn coverage_without_flag_uses_run_steps_derived_default_and_names_it() {
    let harness = CoverageHarness::new();
    let output = harness.run(&["rust"], DERIVED_PLAN, 0);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "stdout:\n{stdout}\nstderr:\n{stderr}");

    let calls = harness.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(!calls[0].contains("--engine-profile"), "{calls:?}");
    assert!(!calls[1].contains("--engine-profile"), "{calls:?}");

    let summary = harness.summary();
    assert!(
        summary.contains("coverage: engine profile derived (3 packages)\n"),
        "{summary}"
    );
    assert!(
        stdout.contains("coverage: engine profile derived (3 packages)\n"),
        "{stdout}"
    );
}

#[test]
fn coverage_check_names_engine_profile_in_floor_message_on_pass_and_fail() {
    let passing = CoverageHarness::new();
    let output = passing.run(&["check", "--engine-profile", "2d"], GIVEN_2D_PLAN, 0);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "stdout:\n{stdout}\nstderr:\n{stderr}");
    assert!(
        stdout.contains("coverage: line floor 66% met for engine profile 2d (given, 3 packages)\n"),
        "{stdout}"
    );
    assert!(
        passing
            .summary()
            .contains("coverage: engine profile 2d (given, 3 packages)\n")
    );

    let failing = CoverageHarness::new();
    let output = failing.run(&["check"], DERIVED_PLAN, 1);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "stdout:\n{stdout}\nstderr:\n{stderr}");
    assert!(
        stderr.contains("coverage: line floor 66% failed for engine profile derived (3 packages)\n"),
        "{stderr}"
    );
    assert!(
        failing
            .summary()
            .contains("coverage: engine profile derived (3 packages)\n")
    );
}

#[test]
fn coverage_dotnet_forwards_engine_profile_and_defaults_when_omitted() {
    let explicit = CoverageHarness::new();
    let output = explicit.run(&["dotnet", "--engine-profile", "core"], GIVEN_2D_PLAN, 0);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let calls = explicit.calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert!(calls[0].starts_with("check "), "{calls:?}");
    assert!(calls[0].contains("--kind dotnet"), "{calls:?}");
    assert!(calls[0].contains("--engine-profile core"), "{calls:?}");

    let derived = CoverageHarness::new();
    let output = derived.run(&["dotnet"], DERIVED_PLAN, 0);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let calls = derived.calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert!(calls[0].contains("--kind dotnet"), "{calls:?}");
    assert!(!calls[0].contains("--engine-profile"), "{calls:?}");
}

#[test]
fn coverage_rejects_missing_empty_or_unknown_engine_profile_flags() {
    for args in [
        &["--engine-profile"][..],
        &["--engine-profile", ""][..],
        &["--engine-profile="][..],
        &["--engine-profile", "   "][..],
        &["--unknown"][..],
    ] {
        let harness = CoverageHarness::new();
        let output = harness.run(args, GIVEN_2D_PLAN, 0);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(harness.calls().is_empty(), "{args:?}: {:?}", harness.calls());
    }
}
