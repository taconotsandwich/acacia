#[test]
fn release_tier_runs_real_distribution_producers_with_qualified_oracles() {
    let steps = release_steps();
    for (id, capability, test, host, timeout, passed_inventory_digest) in [
        (
            "release.real-macos-signing-dmg",
            "macos-codesign-hdiutil",
            "dev_bundle::package::tests::ad_hoc_packaging_deep_signs_real_files_and_builds_a_verifiable_dmg",
            HostPlatform::MacOsAarch64,
            Duration::from_secs(900),
            "d637ccee73cd70b049f50799cd4009466a95a5cdcf65e61e0a7fb1dfbc9b0650",
        ),
        (
            "release.real-unix-tarball",
            "unix-tar",
            "dev_bundle::package::tests::tarball_has_versioned_dir_real_exec_files_and_no_symlinks",
            HostPlatform::UnixDesktop,
            Duration::from_secs(300),
            "bbc6bf3809fa8098cd5c12099d96b86203c79f6d58007dfbadabe92d2cb104ef",
        ),
    ] {
        let step = steps
            .iter()
            .find(|step| step.id.as_str() == id)
            .unwrap_or_else(|| panic!("release tier is missing `{id}`"));
        assert_eq!(step.program, "cargo");
        assert_eq!(
            step.args,
            vec![
                "test",
                "-p",
                "acacia-dev-bundle",
                "--lib",
                test,
                "--",
                "--exact",
                "--test-threads=1",
            ]
        );
        assert_eq!(step.kind, StepKind::HostRequired(host));
        assert_eq!(
            step.required_environment(),
            match host {
                HostPlatform::MacOsAarch64 => "macos-aarch64",
                HostPlatform::UnixDesktop => "unix-desktop",
                HostPlatform::LinuxX86_64 => unreachable!("not an E7 distribution host"),
            }
        );
        assert_eq!(step.timeout, timeout);
        assert!(
            step.no_cache,
            "`{id}` must rerun the external packaging toolchain instead of reusing historical success"
        );

        let EvidencePolicy::RequiredCapability(required) = &step.evidence_policy else {
            panic!("`{id}` must qualify the external packaging capability");
        };
        assert_eq!(required.capability.as_str(), capability);
        let EvidencePolicy::LibtestTarget(target) = required.oracle.as_ref() else {
            panic!("`{id}` capability must be proved by exact libtest evidence");
        };
        assert_eq!(target.packages, vec!["acacia-dev-bundle"]);
        assert_eq!(target.selection.filter, Some(test));
        assert!(target.selection.exact);
        assert!(!target.selection.ignored_only);
        assert_eq!(target.required_suites.len(), 1);
        let suite = &target.required_suites[0];
        assert_eq!(suite.package, "acacia-dev-bundle");
        assert_eq!(suite.target, CargoTestTarget::Lib);
        let modeled = match host {
            HostPlatform::MacOsAarch64 => vec![suite.expectations.macos_aarch64.as_ref()],
            HostPlatform::UnixDesktop => vec![
                suite.expectations.macos_aarch64.as_ref(),
                suite.expectations.linux_x86_64.as_ref(),
            ],
            HostPlatform::LinuxX86_64 => unreachable!("not an E7 distribution host"),
        };
        for outcome in modeled {
            let outcome = outcome
                .unwrap_or_else(|| panic!("`{id}` must model every host its requirement admits"));
            assert_eq!(outcome.required_tests, vec![test]);
            assert_eq!(outcome.expected_executed, 1);
            assert_eq!(
                outcome.passed_inventory_digest,
                Some(passed_inventory_digest)
            );
        }
        assert!(
            suite.expectations.windows_x86_64.is_none(),
            "`{id}` must not claim Windows distribution evidence"
        );
        if host == HostPlatform::MacOsAarch64 {
            assert!(
                suite.expectations.linux_x86_64.is_none(),
                "`{id}` evidence must stay scoped to its required host"
            );
        }
    }
}

#[test]
fn distribution_gates_do_not_claim_unconfigured_device_or_cross_host_evidence() {
    let steps = release_steps();

    for step in &steps {
        assert!(
            !step.id.as_str().starts_with("device-smoke."),
            "release distribution gates must not invent a device-smoke pass"
        );
        assert!(
            !step.id.as_str().starts_with("build-matrix."),
            "release distribution gates must not invent a cross-host build-matrix pass"
        );
    }
    assert!(steps
        .iter()
        .all(|step| step.id.as_str() != "release.windows-distribution"));
    assert!(steps
        .iter()
        .all(|step| step.id.as_str() != "release.ios-distribution"));
    assert!(steps
        .iter()
        .all(|step| step.id.as_str() != "release.android-distribution"));
}
