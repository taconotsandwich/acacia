#[test]
fn live_formal_projection_maps_every_and_only_test_bearing_step() {
    let steps = crate::step_catalog::live_catalog_steps();
    let test_bearing_steps = steps
        .iter()
        .filter(|step| step.is_test_bearing())
        .collect::<Vec<_>>();
    let catalog_records = formal::catalog_evidence_records(&steps).unwrap();
    assert_eq!(catalog_records.len(), test_bearing_steps.len());
    for (step, evidence) in test_bearing_steps.iter().zip(&catalog_records) {
        assert_eq!(evidence.id.as_str(), format!("formal.{}", step.id));
        assert_eq!(evidence.environment, step.required_environment());
    }

    let projection = formal::live_projection().unwrap();
    let test_bearing = test_bearing_steps
        .iter()
        .map(|step| step.id.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    let projected = projection
        .verifier_steps()
        .iter()
        .map(|step| step.step_id.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(projected, test_bearing);
    assert_eq!(projected.len(), catalog_records.len());

    let catalog = formal::live_catalog().unwrap();
    let catalog_domains = catalog
        .requirements
        .iter()
        .map(|requirement| {
            requirement
                .id
                .as_str()
                .strip_prefix("testing.verifier.")
                .unwrap()
        })
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(catalog_domains, formal::declared_domain_ids());
}

#[test]
fn live_test_bearing_steps_require_fresh_execution_and_reject_cache_reuse() {
    let steps = all_steps();
    let test_bearing = steps
        .iter()
        .filter(|step| formal::is_test_bearing(&step.evidence_policy))
        .collect::<Vec<_>>();
    assert!(!test_bearing.is_empty());
    for step in &test_bearing {
        assert!(
            step.evidence_policy.requires_fresh_execution(),
            "{} must require fresh execution",
            step.id.as_str()
        );
        assert!(
            !step.cache_eligible(),
            "{} must remain cache-ineligible",
            step.id.as_str()
        );
    }

    let representative = test_bearing
        .iter()
        .find(|step| step.id.as_str() == "fast.dev-tests")
        .expect("fast.dev-tests must remain test-bearing");
    let temp = tempfile::tempdir().unwrap();
    let mut cache = StepCache::load(temp.path());
    let fingerprint = "synthetic-formal-fingerprint";
    let artifact_digests = std::collections::BTreeMap::new();
    cache.record_with_artifacts(
        representative.id.as_str(),
        &representative.evidence_policy.descriptor(),
        fingerprint,
        artifact_digests.clone(),
    );
    assert!(cache.contains_with_artifacts(
        representative.id.as_str(),
        &representative.evidence_policy.descriptor(),
        fingerprint,
        &artifact_digests,
    ));
    let reusable = reusable_step_ids(
        temp.path(),
        std::slice::from_ref(*representative),
        &[Some(fingerprint.to_owned())],
        Some(&cache),
        true,
    );
    assert!(reusable.is_empty());
}

#[test]
fn formal_projection_rejects_step_policy_configuration_errors() {
    let mut steps = all_steps();
    let step = steps
        .iter_mut()
        .find(|step| step.id.as_str() == "fast.editor-tests")
        .unwrap();
    let EvidencePolicy::LibtestTarget(policy) = &mut step.evidence_policy else {
        panic!("fast.editor-tests must retain typed libtest evidence");
    };
    policy.packages = vec!["acacia-dev"];

    let error = formal::build_step_projection(
        &formal::live_step_catalog(&steps).unwrap(),
        &steps,
        formal::action_binding_records().unwrap(),
    )
    .unwrap_err();
    assert!(
        error.contains("live verifier step `fast.editor-tests` has invalid configuration"),
        "{error}"
    );
}

#[test]
fn formal_projection_rejects_catalog_environment_relabeling() {
    let mut catalog = formal::live_catalog().unwrap();
    let evidence = catalog
        .requirements
        .iter_mut()
        .flat_map(|requirement| &mut requirement.evidence)
        .find(|evidence| evidence.id.as_str() == "formal.fast.dev-tests")
        .unwrap();
    evidence.environment = "macos".to_owned();

    let error = formal::build_projection(
        &catalog,
        &crate::step_catalog::live_catalog_steps(),
        formal::action_binding_records().unwrap(),
    )
    .unwrap_err();
    assert!(
        error.contains(
            "step `fast.dev-tests` requires environment `unix-desktop`, but evidence `formal.fast.dev-tests` declares `macos`"
        ),
        "{error}"
    );
}

#[test]
fn formal_action_registry_rejects_pairwise_stable_id_substitution() {
    let mut actions = formal::action_binding_records().unwrap();
    let first = actions
        .iter()
        .position(|record| record.binding.action_id == "action.play.render-frame")
        .unwrap();
    let second = actions
        .iter()
        .position(|record| record.binding.action_id == "action.play.read-play-state-snapshot")
        .unwrap();
    let first_id = actions[first].binding.action_id.clone();
    actions[first].binding.action_id = actions[second].binding.action_id.clone();
    actions[second].binding.action_id = first_id;

    let error = formal::build_projection(
        &formal::live_catalog().unwrap(),
        &crate::step_catalog::live_catalog_steps(),
        actions,
    )
    .unwrap_err();
    assert!(
        error.contains("must retain stable ID `action.play.read-play-state-snapshot`"),
        "{error}"
    );
}

#[test]
fn formal_catalog_oracle_and_producer_changes_invalidate_projected_cache_identity() {
    const CONSUMER: &str = "acceptance.automated-gpu-scenarios";
    const PRODUCER: &str = "acceptance.fixture-test-worker";
    let catalog = formal::live_catalog().unwrap();
    let steps = crate::step_catalog::live_catalog_steps();
    let fingerprint = |catalog: &acacia_validation::ValidationCatalog,
                       steps: &[crate::step_catalog::CatalogStep]| {
        formal::build_projection(catalog, steps, formal::action_binding_records().unwrap())
            .unwrap()
            .verifier_step(CONSUMER)
            .unwrap()
            .cache_fingerprint
            .clone()
    };
    let baseline = fingerprint(&catalog, &steps);

    let mut changed_oracle = catalog.clone();
    changed_oracle.requirements[0].oracles[0]
        .description
        .push_str(" changed");
    assert_ne!(fingerprint(&changed_oracle, &steps), baseline);

    let mut changed_steps = steps.clone();
    let consumer = changed_steps
        .iter()
        .find(|step| step.id == CONSUMER)
        .unwrap();
    assert_eq!(consumer.dependencies, [PRODUCER]);
    let producer = changed_steps
        .iter_mut()
        .find(|step| step.id == PRODUCER)
        .unwrap();
    producer.command.push("--release".to_owned());
    assert_ne!(fingerprint(&catalog, &changed_steps), baseline);
}

#[test]
fn formal_step_policy_changes_invalidate_projected_cache_identity() {
    let steps = all_steps();
    let catalog = formal::live_step_catalog(&steps).unwrap();
    let baseline = formal::build_step_projection(
        &catalog,
        &steps,
        formal::action_binding_records().unwrap(),
    )
    .unwrap();
    let baseline_fingerprint = baseline
        .verifier_step("fast.dev-tests")
        .unwrap()
        .cache_fingerprint
        .clone();

    let mut changed_steps = steps.clone();
    let dev_tests = changed_steps
        .iter_mut()
        .find(|step| step.id.as_str() == "fast.dev-tests")
        .unwrap();
    let EvidencePolicy::LibtestTarget(policy) = &mut dev_tests.evidence_policy else {
        panic!("fast.dev-tests must retain a typed libtest policy");
    };
    policy.required_suites.swap(0, 1);
    let policy_projection = formal::build_step_projection(
        &catalog,
        &changed_steps,
        formal::action_binding_records().unwrap(),
    )
    .unwrap();
    assert_ne!(
        policy_projection
            .verifier_step("fast.dev-tests")
            .unwrap()
            .cache_fingerprint,
        baseline_fingerprint
    );
}

#[test]
fn formal_oracle_mutation_changes_runner_cache_salt() {
    let steps = all_steps();
    let step = steps
        .iter()
        .find(|step| step.id.as_str() == "fast.dev-tests")
        .expect("fast.dev-tests step");
    let mut catalog = formal::live_step_catalog(&steps).expect("live formal catalog");
    let baseline_projection = formal::build_step_projection(
        &catalog,
        &steps,
        formal::action_binding_records().expect("formal action bindings"),
    )
    .expect("baseline formal projection");
    let requirement = catalog
        .requirements
        .iter_mut()
        .find(|requirement| {
            requirement
                .evidence
                .iter()
                .any(|evidence| evidence.id.as_str() == "formal.fast.dev-tests")
        })
        .expect("formal.fast.dev-tests requirement");
    requirement.oracles[0]
        .description
        .push_str(" cache identity mutation");
    let changed_projection = formal::build_step_projection(
        &catalog,
        &steps,
        formal::action_binding_records().expect("formal action bindings"),
    )
    .expect("changed formal projection");

    let baseline_formal_identity =
        formal::projection_fingerprint_for_step(&baseline_projection, step.id.as_str())
            .expect("baseline projected step fingerprint");
    let changed_formal_identity =
        formal::projection_fingerprint_for_step(&changed_projection, step.id.as_str())
            .expect("changed projected step fingerprint");
    let baseline = step_cache_salt(
        step,
        step.timeout,
        &baseline_formal_identity,
        "qualification-implementation",
        "tool-identity",
        "inherited-environment",
        "environment-files",
    );
    let changed = step_cache_salt(
        step,
        step.timeout,
        &changed_formal_identity,
        "qualification-implementation",
        "tool-identity",
        "inherited-environment",
        "environment-files",
    );

    assert_ne!(baseline, changed);
}

#[test]
fn formal_projection_rejects_synthetic_duplicate_live_executions() {
    let mut steps = crate::step_catalog::live_catalog_steps();
    let original = steps
        .iter()
        .find(|step| step.id == "fast.dev-tests")
        .unwrap();
    let duplicate_execution = original.clone();
    let duplicate = steps
        .iter_mut()
        .find(|step| step.id == "fast.editor-tests")
        .unwrap();
    *duplicate = crate::step_catalog::CatalogStep {
        id: duplicate.id.clone(),
        ..duplicate_execution
    };

    let error = formal::build_projection(
        &formal::live_catalog().unwrap(),
        &steps,
        formal::action_binding_records().unwrap(),
    )
    .unwrap_err();
    assert!(
        error.contains("duplicate formal execution definitions"),
        "{error}"
    );
    assert!(error.contains("fast.dev-tests"));
    assert!(error.contains("fast.editor-tests"));
}
