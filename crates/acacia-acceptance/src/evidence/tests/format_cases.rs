use super::*;

#[test]
fn evidence_format_round_trips_all_orthogonal_fields() {
    let report = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "passed\twith newline\nand Unicode λ",
    );
    let encoded = report.encode();
    assert_eq!(EvidenceReport::parse(&encoded).unwrap(), report);
    let fields = encoded
        .lines()
        .find(|line| line.starts_with("scenario\t"))
        .unwrap()
        .split('\t')
        .collect::<Vec<_>>();
    assert_eq!(
        &fields[7..15],
        [
            "automated",
            "timestep:1/60",
            "none",
            "headless",
            "-",
            "runtime-play",
            "-",
            "local",
        ]
    );
    assert_eq!(
        report.marker(),
        "ACACIA_ACCEPTANCE_FINAL_V1 selected=1 passed=1 failed=0 skipped=0"
    );
}

#[test]
fn evidence_format_binds_seeded_wall_clock_and_sets() {
    let mut scenario = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    )
    .scenarios()[0]
        .clone();
    scenario.clock = ClockControl::Wall;
    scenario.randomness = RandomnessControl::Seed(7);
    scenario.adapters.insert(ScenarioAdapter::Loopback);
    scenario.adapters.insert(ScenarioAdapter::GpuReadback);
    scenario.capabilities.insert(crate::ScenarioCapability::Gpu);
    let report =
        EvidenceReport::new(target(AcceptanceEnvironment::Headless), vec![scenario]).unwrap();
    let encoded = report.encode();
    assert!(
        encoded.contains("\twall\tseed:7\theadless\t-\truntime-play,loopback,gpu-readback\tgpu\t")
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
    let scope = "scope\tautomated\theadless\t-\n";
    assert!(EvidenceReport::parse(&encoded.replacen(scope, "", 1))
        .unwrap_err()
        .contains("expected execution scope"));
    assert!(
        EvidenceReport::parse(&encoded.replacen(scope, &format!("{scope}{scope}"), 1))
            .unwrap_err()
            .contains("duplicate evidence execution scope")
    );
    assert!(EvidenceReport::parse(&encoded.replacen(
        "scope\tautomated\theadless\t-",
        "scope\tautomatic\theadless\t-",
        1,
    ))
    .unwrap_err()
    .contains("invalid automation mode"));
    assert!(EvidenceReport::parse(&encoded.replacen(
        "scope\tautomated\theadless\t-",
        "scope\tautomated\tgpu\t-",
        1,
    ))
    .unwrap_err()
    .contains("outside report scope"));
    assert!(EvidenceReport::parse(&encoded.replacen(
        "\tautomated\ttimestep:1/60\tnone\theadless\t",
        "\tautomated\ttimestep:1/60\tnone\tgpu\t",
        1,
    ))
    .unwrap_err()
    .contains("outside report scope"));
}

#[test]
fn evidence_scope_distinguishes_platform_targets() {
    let mut scenario = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    )
    .scenarios()[0]
        .clone();
    scenario.environment = AcceptanceEnvironment::Platform;
    scenario.platform_target = Some(crate::PlatformTarget::Windows);
    scenario.adapters.insert(ScenarioAdapter::PlatformBuild);
    scenario
        .capabilities
        .insert(crate::ScenarioCapability::TargetDevice);
    let report = EvidenceReport::new(
        ExecutionTarget::for_platform(AutomationMode::Automated, crate::PlatformTarget::Windows),
        vec![scenario],
    )
    .unwrap();
    let encoded = report.encode();
    assert!(encoded.contains("scope\tautomated\tplatform\twindows\n"));
    assert_eq!(EvidenceReport::parse(&encoded).unwrap(), report);
    assert!(EvidenceReport::parse(&encoded.replacen(
        "scope\tautomated\tplatform\twindows",
        "scope\tautomated\tplatform\tandroid",
        1,
    ))
    .unwrap_err()
    .contains("outside report scope"));
}

#[test]
fn evidence_report_rejects_empty_mixed_and_invalid_platform_targets() {
    assert!(
        EvidenceReport::new(target(AcceptanceEnvironment::Gpu), Vec::new())
            .unwrap_err()
            .contains("contains no scenarios")
    );
    let mut evidence = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    )
    .scenarios()[0]
        .clone();
    evidence.environment = AcceptanceEnvironment::Gpu;
    assert!(EvidenceReport::new(
        target(AcceptanceEnvironment::Headless),
        vec![evidence.clone()],
    )
    .unwrap_err()
    .contains("outside report scope"));
    evidence.environment = AcceptanceEnvironment::Headless;
    evidence.platform_target = Some(crate::PlatformTarget::Windows);
    assert!(
        EvidenceReport::new(target(AcceptanceEnvironment::Headless), vec![evidence])
            .unwrap_err()
            .contains("outside report scope")
    );

    let mut mismatched = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    )
    .scenarios()[0]
        .clone();
    mismatched.environment = AcceptanceEnvironment::Platform;
    mismatched.platform_target = Some(crate::PlatformTarget::Windows);
    mismatched
        .capabilities
        .insert(crate::ScenarioCapability::AndroidToolchain);
    assert!(EvidenceReport::new(
        ExecutionTarget::for_platform(AutomationMode::Automated, crate::PlatformTarget::Windows,),
        vec![mismatched],
    )
    .unwrap_err()
    .contains("android-arm64"));
}

#[test]
fn obsolete_evidence_schema_and_row_layout_are_rejected() {
    let encoded = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    )
    .encode();
    let obsolete_header = encoded.replacen(
        "schema=outline-case-orthogonal-target-execution-fixture-authority-mode-bytes-sha256",
        "schema=class-determinism-fixture-authority-mode-bytes-sha256",
        1,
    );
    assert!(EvidenceReport::parse(&obsolete_header)
        .unwrap_err()
        .contains("expected evidence header"));
    let obsolete_row = encoded.replacen(
        "\tautomated\ttimestep:1/60\tnone\theadless\t-\truntime-play\t-\t",
        "\tdeterministic\tnone\t1/60\theadless\t",
        1,
    );
    assert!(EvidenceReport::parse(&obsolete_row)
        .unwrap_err()
        .contains("exactly twenty-one fields"));
}

#[test]
fn parser_rejects_noncanonical_typed_values_and_set_encodings() {
    let encoded = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    )
    .encode();
    for mutation in [
        encoded.replacen("\tnone\theadless\t", "\tseed:07\theadless\t", 1),
        encoded.replacen("\ttimestep:1/60\tnone\t", "\ttimestep:1/060\tnone\t", 1),
        encoded.replacen("\truntime-play\t-\t", "\truntime-play,runtime-play\t-\t", 1),
        encoded.replacen("\truntime-play\t-\t", "\tfuture\t-\t", 1),
        encoded.replacen("\truntime-play\t-\t", "\truntime-play\tfuture\t", 1),
    ] {
        assert!(EvidenceReport::parse(&mutation).is_err());
    }
}

#[test]
fn parser_rejects_noncanonical_bytes_counts_and_order() {
    let encoded = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "line one\nline two",
    )
    .encode();
    assert!(EvidenceReport::parse(&encoded.replace('\n', "\r\n")).is_err());
    assert!(EvidenceReport::parse(&encoded.replacen("\t17\t", "\t017\t", 1)).is_err());
    assert!(
        EvidenceReport::parse(&encoded.replacen("summary\t1\t1", "summary\t01\t1", 1)).is_err()
    );
    assert!(EvidenceReport::parse(&encoded.replacen("%0A", "%0a", 1)).is_err());
    assert!(EvidenceReport::parse(&encoded.replacen(
        "runtime-evidence-001",
        "%72untime-evidence-001",
        1,
    ))
    .is_err());

    let scenario_line = encoded
        .lines()
        .find(|line| line.starts_with("scenario\t"))
        .unwrap();
    let duplicate = encoded.replace("summary\t", &format!("{scenario_line}\nsummary\t"));
    assert!(EvidenceReport::parse(&duplicate)
        .unwrap_err()
        .contains("duplicate or out of order"));
}

#[test]
fn parser_and_constructor_reject_tampered_fixture_bytes() {
    let report = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    );
    let encoded = report.encode();
    let tampered = encoded.replacen("5B70726F", "5B70736F", 1);
    assert!(EvidenceReport::parse(&tampered)
        .unwrap_err()
        .contains("digest does not match recorded bytes"));

    let mut evidence = report.scenarios()[0].clone();
    evidence.fixture.files[0].contents[0] ^= 1;
    assert!(
        EvidenceReport::new(target(AcceptanceEnvironment::Headless), vec![evidence])
            .unwrap_err()
            .contains("digest does not match recorded bytes")
    );
}

#[test]
fn evidence_parser_rejects_duplicate_scenario_records() {
    let encoded = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    )
    .encode();
    let scenario_line = encoded
        .lines()
        .find(|line| line.starts_with("scenario\t"))
        .unwrap();
    let duplicated = encoded.replace("summary\t", &format!("{scenario_line}\nsummary\t"));
    assert!(EvidenceReport::parse(&duplicated)
        .unwrap_err()
        .contains("duplicate or out of order"));
}

#[test]
fn evidence_parser_rejects_noncanonical_percent_encoding() {
    let encoded = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "line one\nline two",
    )
    .encode();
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
    let encoded = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    )
    .encode();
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
fn evidence_report_rejects_internally_inconsistent_fixture_identity() {
    let mut evidence = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    )
    .scenarios()[0]
        .clone();
    evidence.fixture.files[0].contents[0] ^= 1;
    assert!(
        EvidenceReport::new(target(AcceptanceEnvironment::Headless), vec![evidence])
            .unwrap_err()
            .contains("digest does not match recorded bytes")
    );
}

#[test]
fn evidence_report_rejects_duplicate_composite_execution_identities() {
    let mut row = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    )
    .scenarios()[0]
        .clone();
    row.case_id = Some(crate::ScenarioCaseId::parse("first-case").unwrap());

    let error = EvidenceReport::new(
        target(AcceptanceEnvironment::Headless),
        vec![row.clone(), row],
    )
    .unwrap_err();

    assert!(
        error.contains("runtime-evidence-001[first-case]"),
        "{error}"
    );
    assert!(error.contains("duplicate scenario evidence"), "{error}");
}

#[test]
fn evidence_report_rejects_mixed_ordinary_and_outline_identities() {
    let ordinary = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    )
    .scenarios()[0]
        .clone();
    let mut outline = ordinary.clone();
    outline.case_id = Some(crate::ScenarioCaseId::parse("first-case").unwrap());

    let error = EvidenceReport::new(
        target(AcceptanceEnvironment::Headless),
        vec![ordinary, outline],
    )
    .unwrap_err();

    assert!(
        error.contains("mixes ordinary and Scenario Outline evidence identities"),
        "{error}"
    );
}
