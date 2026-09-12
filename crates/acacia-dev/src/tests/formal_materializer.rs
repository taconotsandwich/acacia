#[test]
fn formal_materializer_and_gate_keep_the_exact_enforcement_contract() {
    let steps = formal::formal_structure_steps();
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].id.as_str(), "formal.materialize-structure");
    assert_eq!(steps[1].id.as_str(), "formal.structure-gate");
    assert_eq!(steps[0].evidence_policy, EvidencePolicy::MaintenanceCommand);
    assert_eq!(steps[1].evidence_policy, EvidencePolicy::MaintenanceCommand);
    assert_eq!(
        steps[0].kind,
        StepKind::HostRequired(HostPlatform::UnixDesktop)
    );
    assert_eq!(
        steps[1].kind,
        StepKind::HostRequired(HostPlatform::UnixDesktop)
    );
    assert!(steps[0].no_cache);
    assert!(steps[1].no_cache);
    assert_eq!(
        steps[1].name,
        "require complete formal evidence for release scope"
    );
    assert_eq!(steps[0].program, "cargo");
    assert_eq!(
        steps[0].args,
        ["run", "-p", "acacia-dev", "--", "formal-materialize"]
    );
    assert_eq!(steps[1].program, "cargo");
    assert_eq!(
        steps[1].args,
        [
            "run",
            "-p",
            "acacia-validation",
            "--bin",
            "validation",
            "--",
            "check-structure",
            "--inventory",
            formal::FORMAL_INVENTORY_ARTIFACT,
            formal::FORMAL_CATALOG_ARTIFACT,
        ]
    );
    assert!(
        !steps[1].args.contains(&"--report-only"),
        "the release gate must propagate an incomplete structural verdict"
    );
    assert_eq!(
        steps[0]
            .produced_artifacts
            .iter()
            .map(|artifact| artifact.path)
            .collect::<Vec<_>>(),
        [
            formal::FORMAL_CATALOG_ARTIFACT,
            formal::FORMAL_INVENTORY_ARTIFACT,
        ]
    );
    assert_eq!(
        steps[1]
            .required_artifacts
            .iter()
            .map(|artifact| artifact.path)
            .collect::<Vec<_>>(),
        [
            formal::FORMAL_CATALOG_ARTIFACT,
            formal::FORMAL_INVENTORY_ARTIFACT,
        ]
    );
    formal::exact_materializer_for_consumer(&steps, 1).unwrap();
    formal::validate_formal_structure_plan(&steps).unwrap();
}

#[test]
fn formal_materializer_rejects_substitution_and_shared_output_ownership() {
    let mut substituted = formal::formal_structure_steps();
    substituted[0].args[0] = "check";
    let error = formal::exact_materializer_for_consumer(&substituted, 1).unwrap_err();
    assert!(error.contains("substituted arguments"), "{error}");

    let mut intervening = formal::formal_structure_steps();
    intervening.insert(
        1,
        Step::command(
            "formal.intervening",
            "intervening formal command",
            "true",
            Vec::new(),
        ),
    );
    let error = formal::exact_materializer_for_consumer(&intervening, 2).unwrap_err();
    assert!(error.contains("must immediately precede"), "{error}");

    let mut shared = formal::formal_structure_steps();
    shared.push(
        Step::command(
            "formal.competing-producer",
            "competing formal producer",
            "true",
            Vec::new(),
        )
        .producing_workspace_artifact(formal::FORMAL_CATALOG_ARTIFACT),
    );
    let error = formal::exact_materializer_for_consumer(&shared, 1).unwrap_err();
    assert!(error.contains("produced exclusively"), "{error}");

    let consumer_only = vec![formal::formal_gate_step()];
    let error = formal::validate_formal_structure_plan(&consumer_only).unwrap_err();
    assert!(
        error.contains("one unique selected exact producer"),
        "{error}"
    );

    let mut report_only = formal::formal_structure_steps();
    report_only[1].args.push("--report-only");
    let error = formal::exact_materializer_for_consumer(&report_only, 1).unwrap_err();
    assert!(error.contains("substituted arguments"), "{error}");
}

#[test]
fn quality_and_desktop_baseline_tiers_contain_one_adjacent_formal_structure_pair() {
    for tier in [
        VerifyTier::Quality,
        VerifyTier::Mac,
        VerifyTier::Linux,
        VerifyTier::AllAvailable,
    ] {
        let steps = tier.steps();
        let materializers = steps
            .iter()
            .enumerate()
            .filter(|(_, step)| step.id.as_str() == "formal.materialize-structure")
            .collect::<Vec<_>>();
        let gates = steps
            .iter()
            .enumerate()
            .filter(|(_, step)| step.id.as_str() == "formal.structure-gate")
            .collect::<Vec<_>>();

        assert_eq!(materializers.len(), 1, "{} tier", tier.name());
        assert_eq!(gates.len(), 1, "{} tier", tier.name());
        assert_eq!(
            materializers[0].0 + 1,
            gates[0].0,
            "{} tier must execute the canonical producer immediately before its consumer",
            tier.name()
        );
        formal::validate_formal_structure_plan(&steps).unwrap();
    }
}

#[test]
fn real_selector_rejects_orphaned_formal_gate_for_check_and_plan() {
    let root = workspace_root().unwrap();
    for mode in [VerifyMode::Check, VerifyMode::Plan] {
        for filter in [
            "--only=formal.structure-gate",
            "--skip=formal.materialize-structure",
        ] {
            let mut output = Vec::new();
            let result = run_with_root_output(
                vec!["quality".to_owned(), "--json".to_owned(), filter.to_owned()],
                mode,
                &root,
                &mut output,
            );

            let error = result.unwrap_err();
            assert!(
                error.starts_with(&format!("{} quality failed", mode.name())),
                "{error}"
            );
            let report: serde_json::Value =
                serde_json::from_slice(&output).expect("parse selector initialization report");
            // The gate reads its catalog from an artifact the materializer produces, so the
            // general selection guard refuses this before the formal-specific plan check can
            // run. `formal_materializer_rejects_substitution_and_shared_output_ownership`
            // still pins that check's own message.
            assert_eq!(report["steps"][0]["id"], "verify.catalog-selection");
            assert!(report["steps"][0]["detail"]
                .as_str()
                .is_some_and(|detail| detail.contains("formal.materialize-structure")
                    && detail.contains("--only=formal.materialize-structure")));
        }
    }
}

#[test]
fn real_plan_selector_accepts_the_complete_formal_structure_pair() {
    let root = workspace_root().unwrap();
    let mut output = Vec::new();

    run_with_root_output(
        vec![
            "quality".to_owned(),
            "--json".to_owned(),
            "--only=formal.".to_owned(),
        ],
        VerifyMode::Plan,
        &root,
        &mut output,
    )
    .unwrap();

    let plan: serde_json::Value =
        serde_json::from_slice(&output).expect("parse selected formal structure plan");
    let step_ids = plan["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| step["id"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        step_ids,
        [
            "formal.reachability.ecs-schedule",
            "formal.reachability.ecs-transform-scale",
            "formal.reachability.loader-eviction",
            "formal.reachability.loader-eviction-allocations",
            "formal.reachability.net-authority-validation",
            "formal.reachability.net-replication-delta-dense",
            "formal.reachability.net-replication-sparse",
            "formal.reachability.net-smoke-example",
            "formal.reachability.scripting-command-queue",
            "formal.reachability.terrain-hot-paths",
            "formal.reachability.tilemap-collision-regeneration",
            "formal.reachability.boot-linkcheck-bare",
            "formal.reachability.boot-linkcheck-qemu",
            "formal.reachability.boot-linkcheck-desktop",
            "formal.materialize-structure",
            "formal.structure-gate"
        ]
    );
}

#[test]
fn formal_maintenance_steps_are_absent_from_test_bearing_projection() {
    let projection = formal::live_projection().unwrap();

    let mut step_ids = formal::formal_reachability_steps()
        .into_iter()
        .map(|step| step.id.as_str().to_owned())
        .collect::<Vec<_>>();
    step_ids
        .extend(["formal.materialize-structure", "formal.structure-gate"].map(str::to_owned));
    for step_id in step_ids {
        assert!(
            projection.verifier_step(&step_id).is_none(),
            "{step_id} is maintenance, not test evidence"
        );
    }
}

#[test]
fn formal_inventory_rejects_multi_package_and_workspace_attribution() {
    assert_eq!(
        formal::exact_cargo_package(&["test", "-p", "acacia-core"]).unwrap(),
        Some("acacia-core".to_owned())
    );
    assert!(
        formal::exact_cargo_package(&["test", "-p", "acacia-core", "-p", "acacia-rhi"]).is_err()
    );
    assert!(formal::exact_cargo_package(&["test", "--workspace"]).is_err());
    assert!(formal::exact_cargo_package(&[
        "test",
        "-p",
        "acacia-core",
        "--",
        "-p",
        "harness-value",
    ])
    .is_ok_and(|package| package.as_deref() == Some("acacia-core")));
}

#[test]
fn formal_materialize_rejects_every_caller_supplied_output_path() {
    for arguments in [
        vec!["Cargo.toml".to_owned(), "Cargo.lock".to_owned()],
        vec![
            formal::FORMAL_CATALOG_ARTIFACT.to_owned(),
            formal::FORMAL_INVENTORY_ARTIFACT.to_owned(),
        ],
    ] {
        let error = formal::materialize(arguments).unwrap_err();
        assert!(error.contains("accepts no paths"), "{error}");
    }
}
