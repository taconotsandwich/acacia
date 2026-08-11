fn recorded_suite(package: &'static str, names: Vec<&'static str>) -> LibtestSuite {
    LibtestSuite::new(package, CargoTestTarget::Lib, Vec::new()).with_passed_inventory(names)
}

fn unrecorded_suite(package: &'static str) -> LibtestSuite {
    LibtestSuite::new(package, CargoTestTarget::Lib, Vec::new())
}

fn evidence_step(id: &'static str, suites: Vec<LibtestSuite>) -> Step {
    Step::command(id, id, "cargo", vec!["test"]).with_evidence(EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        suites,
    ))
}

#[test]
fn a_recorded_suite_reports_its_name_count_on_every_host_it_runs_on() {
    let step = evidence_step(
        "fixture.recorded",
        vec![recorded_suite("fixture", vec!["alpha", "beta"])],
    );

    let rows = tier_rows(&[step]).expect("a recorded suite yields rows");

    assert_eq!(rows.len(), 3, "{rows:?}");
    let report = format_rows(VerifyTier::Fast, &rows);
    assert!(report.contains("fixture.recorded (any host)"), "{report}");
    let darwin = report
        .lines()
        .find(|line| line.contains("aarch64-apple-darwin"))
        .expect("every modeled host has a row");
    assert!(darwin.trim_start().starts_with("fixture:lib"), "{darwin}");
    assert!(darwin.ends_with(" 2"), "{darwin}");
    assert_eq!(unrecorded_error(VerifyTier::Fast, &rows), None);
}

#[test]
fn a_host_pinned_step_reports_only_the_hosts_it_can_run_on() {
    let step = evidence_step(
        "fixture.mac-only",
        vec![recorded_suite("fixture", vec!["alpha"])],
    )
    .requiring_host(HostPlatform::MacOsAarch64);

    let rows = tier_rows(&[step]).expect("a pinned step yields rows");

    assert_eq!(rows.len(), 1, "{rows:?}");
    let report = format_rows(VerifyTier::Mac, &rows);
    assert!(
        report.contains("fixture.mac-only (macos aarch64)"),
        "{report}"
    );
    assert!(report.contains("aarch64-apple-darwin"), "{report}");
    assert!(!report.contains("linux"), "{report}");
}

/// The failure the report exists for: a suite nobody has ever recorded reads as
/// green from every tier that cannot run it, so the report has to say the target
/// has no names at all rather than that this run had none to compare.
#[test]
fn a_target_with_no_recorded_names_is_named_and_fails_the_report() {
    let step = evidence_step("fixture.unrecorded", vec![unrecorded_suite("fixture")])
        .requiring_host(HostPlatform::MacOsAarch64);

    let rows = tier_rows(&[step]).expect("an unrecorded suite still yields rows");

    let report = format_rows(VerifyTier::Mac, &rows);
    assert!(report.contains("1 target across the hosts"), "{report}");
    assert!(report.contains("not recorded"), "{report}");
    let error = unrecorded_error(VerifyTier::Mac, &rows).expect("an unrecorded target fails");
    assert_eq!(
        error,
        "1 target in tier `mac` has no recorded test names: fixture.unrecorded fixture:lib on aarch64-apple-darwin"
    );
}

/// A suite recorded running nothing is a measurement like any other; only an
/// absent recording is a gap.
#[test]
fn a_suite_recorded_running_no_tests_is_not_a_gap() {
    let step = evidence_step("fixture.empty", vec![recorded_suite("fixture", Vec::new())]);

    let rows = tier_rows(&[step]).expect("an empty suite yields rows");

    assert_eq!(unrecorded_error(VerifyTier::Fast, &rows), None);
    assert!(!format_rows(VerifyTier::Fast, &rows).contains("not recorded"));
}

#[test]
fn a_long_list_of_gaps_says_how_many_it_did_not_name() {
    let steps = [
        "fixture.gap-one",
        "fixture.gap-two",
        "fixture.gap-three",
        "fixture.gap-four",
        "fixture.gap-five",
        "fixture.gap-six",
        "fixture.gap-seven",
        "fixture.gap-eight",
    ]
    .map(|id| {
        evidence_step(id, vec![unrecorded_suite("fixture")])
            .requiring_host(HostPlatform::MacOsAarch64)
    });

    let rows = tier_rows(&steps).expect("unrecorded suites yield rows");

    let error = unrecorded_error(VerifyTier::Mac, &rows).expect("gaps fail the report");
    assert!(
        error.starts_with("8 targets in tier `mac` have no"),
        "{error}"
    );
    assert!(
        error.ends_with("and 3 more marked `not recorded` above"),
        "{error}"
    );
}

/// The report derives a dotnet target's hosts from its step's kind, while a
/// libtest suite carries hosts of its own. This holds the two answers together:
/// no suite may declare an outcome on a host its step cannot run on.
#[test]
fn no_catalog_suite_declares_a_host_its_step_cannot_run_on() {
    for step in VerifyTier::AllAvailable.steps() {
        let Some(target) = step.evidence_policy.libtest_target() else {
            continue;
        };
        let allowed = modeled_hosts(step.kind.modeled_host_scope());
        for suite in &target.required_suites {
            for (host, outcome) in suite.expectations.values() {
                assert!(
                    outcome.is_none() || allowed.contains(&host),
                    "{} declares {} on {host}, outside {allowed:?}",
                    step.id.as_str(),
                    suite.descriptor()
                );
            }
        }
    }
}
