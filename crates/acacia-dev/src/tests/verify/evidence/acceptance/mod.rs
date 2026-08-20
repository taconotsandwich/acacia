
use super::{
    captured_output, qualify_acceptance_artifact, require_exact_marker, require_matching_outcomes,
    AcceptanceArtifact, EvidenceArtifact, Path,
};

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
            Path::new("."),
            true,
            Some("ACACIA_ACCEPTANCE_FINAL_V1 invented"),
            Some(""),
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
