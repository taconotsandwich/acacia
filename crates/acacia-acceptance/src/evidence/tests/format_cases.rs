use super::*;

#[test]
fn evidence_format_round_trips_escaped_fields_and_marker_counts() {
    let report = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "passed\twith newline\nand Unicode λ",
    );
    let encoded = report.encode();
    assert_eq!(EvidenceReport::parse(&encoded).unwrap(), report);
    let scenario_fields = encoded
        .lines()
        .find(|line| line.starts_with("scenario\t"))
        .unwrap()
        .split('\t')
        .collect::<Vec<_>>();
    assert_eq!(
        &scenario_fields[7..11],
        ["deterministic", "none", "1/60", "local"]
    );
    assert_eq!(
        report.marker(),
        "ACACIA_ACCEPTANCE_FINAL_V1 selected=1 passed=1 failed=0 skipped=0"
    );
}

#[test]
fn evidence_format_binds_seeded_randomness_and_absent_timestep_exactly() {
    let mut scenario = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    )
    .scenarios()[0]
        .clone();
    scenario.determinism = ScenarioDeterminism {
        randomness: Some(RandomnessControl::Seed(7)),
        fixed_timestep: None,
    };
    let report = EvidenceReport::new(ExecutionClass::Deterministic, vec![scenario]).unwrap();
    let encoded = report.encode();
    let scenario_fields = encoded
        .lines()
        .find(|line| line.starts_with("scenario\t"))
        .unwrap()
        .split('\t')
        .collect::<Vec<_>>();

    assert_eq!(
        &scenario_fields[7..11],
        ["deterministic", "seed:7", "-", "local"]
    );
    assert_eq!(EvidenceReport::parse(&encoded).unwrap(), report);
}

#[test]
fn evidence_scope_is_mandatory_unique_canonical_and_row_bound() {
    let encoded = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    )
    .encode();
    let missing = encoded.replacen("scope\tdeterministic\n", "", 1);
    assert!(EvidenceReport::parse(&missing)
        .unwrap_err()
        .contains("expected execution scope"));

    let duplicate = encoded.replacen(
        "scope\tdeterministic\n",
        "scope\tdeterministic\nscope\tdeterministic\n",
        1,
    );
    assert!(EvidenceReport::parse(&duplicate)
        .unwrap_err()
        .contains("duplicate evidence execution scope"));

    let unknown = encoded.replacen("scope\tdeterministic", "scope\tautomatic", 1);
    assert!(EvidenceReport::parse(&unknown)
        .unwrap_err()
        .contains("unknown execution class"));

    let relabeled_scope = encoded.replacen("scope\tdeterministic", "scope\tgpu", 1);
    assert!(EvidenceReport::parse(&relabeled_scope)
        .unwrap_err()
        .contains("outside report scope `gpu`"));

    let relabeled_row = encoded.replacen(
        "\tdeterministic\tnone\t1/60\tlocal\tevidence-fixture\t",
        "\tgpu\tnone\t1/60\tlocal\tevidence-fixture\t",
        1,
    );
    assert!(EvidenceReport::parse(&relabeled_row)
        .unwrap_err()
        .contains("outside report scope `deterministic`"));
}

#[test]
fn evidence_report_rejects_empty_and_mixed_execution_scopes() {
    assert!(EvidenceReport::new(ExecutionClass::Gpu, Vec::new())
        .unwrap_err()
        .contains("contains no scenarios"));

    let mut evidence = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    )
    .scenarios()[0]
        .clone();
    evidence.execution_class = ExecutionClass::Gpu;
    assert!(
        EvidenceReport::new(ExecutionClass::Deterministic, vec![evidence])
            .unwrap_err()
            .contains("outside report scope")
    );
}

#[test]
fn obsolete_evidence_schema_identity_and_row_layout_are_rejected() {
    let report = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    );
    let encoded = report.encode();
    let obsolete_header = encoded.replacen(
        "schema=class-determinism-fixture-authority-mode-bytes-sha256",
        "schema=class-fixture-authority-mode-bytes-sha256",
        1,
    );
    assert_ne!(obsolete_header, encoded);
    assert_eq!(
        EvidenceReport::parse(&obsolete_header)
            .expect_err("old record layout must not share an identity"),
        "expected evidence header \
         `acacia-acceptance-evidence\tschema=class-determinism-fixture-authority-mode-bytes-sha256`"
    );

    let obsolete_row = encoded.replacen(
        "\tdeterministic\tnone\t1/60\tlocal\t",
        "\tdeterministic\tlocal\t",
        1,
    );
    assert_ne!(obsolete_row, encoded);
    assert_eq!(
        EvidenceReport::parse(&obsolete_row)
            .expect_err("old scenario rows must not parse under the new identity"),
        "scenario evidence must contain exactly seventeen fields"
    );
}

#[test]
fn evidence_parser_rejects_noncanonical_line_endings_and_numeric_fields() {
    let encoded = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    )
    .encode();
    assert!(EvidenceReport::parse(&encoded.replace('\n', "\r\n")).is_err());

    let leading_duration = encoded.replacen("\t17\tcompleted\n", "\t017\tcompleted\n", 1);
    assert!(EvidenceReport::parse(&leading_duration)
        .unwrap_err()
        .contains("canonical byte encoding"));

    let leading_summary = encoded.replacen("summary\t1\t1", "summary\t01\t1", 1);
    assert!(EvidenceReport::parse(&leading_summary)
        .unwrap_err()
        .contains("canonical byte encoding"));

    let leading_file_length = encoded.replacen("%7C15%7C", "%7C015%7C", 1);
    assert!(EvidenceReport::parse(&leading_file_length)
        .unwrap_err()
        .contains("canonical byte encoding"));
}

#[test]
fn evidence_parser_rejects_noncanonical_typed_determinism_fields_exactly() {
    let encoded = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    )
    .encode();
    let noncanonical_seed =
        encoded.replacen("\tnone\t1/60\tlocal\t", "\tseed:07\t1/60\tlocal\t", 1);
    let noncanonical_timestep =
        encoded.replacen("\tnone\t1/60\tlocal\t", "\tnone\t1/060\tlocal\t", 1);

    assert_ne!(noncanonical_seed, encoded);
    assert_eq!(
        EvidenceReport::parse(&noncanonical_seed)
            .expect_err("seed evidence must use canonical typed encoding"),
        "invalid randomness control in evidence: seed must use canonical decimal encoding"
    );
    assert_ne!(noncanonical_timestep, encoded);
    assert_eq!(
        EvidenceReport::parse(&noncanonical_timestep)
            .expect_err("timestep evidence must use canonical typed encoding"),
        "invalid fixed timestep in evidence: timestep denominator must use canonical decimal \
         encoding"
    );
}

#[test]
fn evidence_parser_rejects_duplicate_scenario_records() {
    let report = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    );
    let encoded = report.encode();
    let scenario_line = encoded
        .lines()
        .find(|line| line.starts_with("scenario\t"))
        .unwrap();
    let duplicated = encoded.replace("summary\t", &format!("{scenario_line}\nsummary\t"));
    let error =
        EvidenceReport::parse(&duplicated).expect_err("duplicate evidence records must fail");
    assert!(error.contains("duplicate or out of order"));
}

#[test]
fn evidence_parser_rejects_noncanonical_percent_encoding() {
    let report = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "line one\nline two",
    );
    let encoded = report.encode();
    let lowercase_escape = encoded.replacen("%0A", "%0a", 1);
    let over_encoded = encoded.replacen("runtime-evidence-001", "%72untime-evidence-001", 1);

    assert!(EvidenceReport::parse(&lowercase_escape)
        .unwrap_err()
        .contains("canonical percent encoding"));
    assert!(EvidenceReport::parse(&over_encoded)
        .unwrap_err()
        .contains("canonical percent encoding"));
}

#[test]
fn evidence_parser_rejects_unknown_qualification_values() {
    let report = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    );
    let encoded = report.encode();
    let unknown_criticality = encoded.replacen("\trequired\t", "\tmandatory\t", 1);
    let unknown_independence =
        encoded.replacen("\tindependently-derived\t", "\tself-confirming\t", 1);

    assert!(EvidenceReport::parse(&unknown_criticality)
        .unwrap_err()
        .contains("invalid requirement criticality"));
    assert!(EvidenceReport::parse(&unknown_independence)
        .unwrap_err()
        .contains("invalid oracle independence"));
}

#[test]
fn evidence_parser_rejects_tampered_fixture_bytes() {
    let report = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    );
    let encoded = report.encode();
    let tampered = encoded.replacen("5B70726F", "5B70736F", 1);
    assert_ne!(tampered, encoded, "fixture byte sentinel must be present");

    let error = EvidenceReport::parse(&tampered)
        .expect_err("recorded fixture bytes must match their digest");
    assert!(error.contains("digest does not match recorded bytes"));
}

#[test]
fn evidence_report_rejects_internally_inconsistent_fixture_identity() {
    let mut evidence = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    )
    .scenarios()[0]
        .clone();
    evidence.fixture.files[0].contents[0] ^= 1;

    let error = EvidenceReport::new(ExecutionClass::Deterministic, vec![evidence])
        .expect_err("fixture identity construction must validate exact bytes");
    assert!(error.contains("digest does not match recorded bytes"));
}
