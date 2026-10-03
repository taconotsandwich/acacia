use super::{
    captured_output, qualify_acceptance_artifact, require_exact_marker, require_host_runner,
    require_matching_outcomes, AcceptanceArtifact, EvidenceArtifact, HostArtifactTree, Path,
};

fn tree() -> HostArtifactTree<'static> {
    HostArtifactTree {
        root: Path::new("."),
        target_dir: Path::new("./target"),
    }
}
const RUNNER: &str =
    "     Running tests/acceptance.rs (target/debug/deps/acceptance-0123456789abcdef)";

#[test]
fn exact_document_marker_is_required_once_across_captured_output() {
    let prefix = "ACACIA_ACCEPTANCE_FINAL_V1";
    let marker = "ACACIA_ACCEPTANCE_FINAL_V1 selected=1";
    assert!(require_exact_marker(&format!("setup\n{marker}\n"), prefix, marker).is_ok());

    for output in [
        "setup only\n".to_owned(),
        format!("{marker} changed\n"),
        format!(" {marker}\n"),
    ] {
        assert!(require_exact_marker(&output, prefix, marker).is_err());
    }

    for output in [
        format!("{marker}\n{marker}\n"),
        format!("{marker}\n{marker} changed\n"),
    ] {
        let duplicate = require_exact_marker(&output, prefix, marker).unwrap_err();
        assert!(duplicate.contains("2 final-marker lines"), "{duplicate}");
    }
}

#[test]
fn the_acceptance_runner_is_the_host_build_cargo_announced_first() {
    assert_eq!(require_host_runner(tree(), Some(RUNNER)), Ok(()));
    let nested = format!("{RUNNER}\n     Running `target/aarch64-apple-darwin/debug/probe`");
    assert_eq!(require_host_runner(tree(), Some(&nested)), Ok(()));
    for (stderr, expected) in [
        (None, "omitted cargo's test executable announcement"),
        (Some("   Compiling acacia-acceptance"), "omitted cargo's test executable announcement"),
        (Some("     Running acceptance"), "malformed cargo test executable announcement"),
        (
            Some("     Running tests/acceptance.rs (target/aarch64-apple-darwin/debug/deps/acceptance-0123456789abcdef)"),
            "was not built for the host in ./target/debug/deps",
        ),
    ] {
        let error = require_host_runner(tree(), stderr).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn process_and_document_success_must_match() {
    assert!(require_matching_outcomes(true, true).is_ok());
    assert!(require_matching_outcomes(false, false).is_ok());
    for (process, document) in [(true, false), (false, true)] {
        let error = require_matching_outcomes(process, document).unwrap_err();
        assert!(error.contains("disagrees"), "{error}");
    }
}

#[test]
fn stdout_and_stderr_marker_lines_cannot_merge() {
    let output = captured_output(
        Some("stdout without trailing newline"),
        Some("ACACIA_ACCEPTANCE_FINAL_V1 selected=1"),
    )
    .unwrap();
    assert_eq!(
        output.lines().collect::<Vec<_>>(),
        [
            "stdout without trailing newline",
            "ACACIA_ACCEPTANCE_FINAL_V1 selected=1"
        ]
    );
}

#[cfg(unix)]
#[test]
fn malformed_or_noncanonical_artifact_cannot_reach_marker_qualification() {
    let policy = AcceptanceArtifact {
        path: "acceptance.ndjson",
        partition: super::super::AcceptancePartition::Headless,
    };
    for bytes in [
        b"not NDJSON".as_slice(),
        b"{\"schema\":\"invented\"}\r\n".as_slice(),
    ] {
        let error = qualify_acceptance_artifact(
            &policy,
            tree(),
            true,
            Some("ACACIA_ACCEPTANCE_FINAL_V1 invented"),
            Some(RUNNER),
            &[EvidenceArtifact {
                path: "acceptance.ndjson",
                bytes,
            }],
        )
        .unwrap_err();
        assert!(
            error.contains("canonical acceptance artifact `acceptance.ndjson` is invalid"),
            "{error}"
        );
    }
}
