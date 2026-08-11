#[test]
fn live_formal_projection_maps_every_and_only_test_bearing_step() {
    let steps = all_steps();
    let projection = formal::live_projection().unwrap();
    let test_bearing = steps
        .iter()
        .filter(|step| formal::is_test_bearing(&step.evidence_policy))
        .map(|step| step.id.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    let projected = projection
        .verifier_steps()
        .iter()
        .map(|step| step.step_id.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(projected, test_bearing);
    assert_eq!(
        projected.len(),
        formal::step_binding_records().unwrap().len()
    );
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
fn formal_step_registry_rejects_unknown_duplicate_and_substituted_bindings() {
    let duplicate = formal::parse_step_bindings(
        "fast.dev-tests\tformal.fast.dev-tests\n\
         fast.dev-tests\tformal.fast.editor-tests\n",
    )
    .unwrap_err();
    assert!(duplicate.contains("duplicate formal verifier step binding"));

    let malformed = formal::parse_step_bindings("invented\tformal.fast.dev-tests\n").unwrap_err();
    assert!(malformed.contains("invalid formal verifier step ID"));

    let mut substituted = formal::step_binding_records().unwrap();
    let binding = substituted
        .iter_mut()
        .find(|binding| binding.step_id == "fast.dev-tests")
        .unwrap();
    binding.evidence_id =
        acacia_validation::EvidenceDefinitionId::parse("formal.fast.editor-tests").unwrap();
    let error = formal::build_projection(
        &formal::live_catalog().unwrap(),
        &all_steps(),
        substituted,
        formal::action_binding_records().unwrap(),
    )
    .unwrap_err();
    assert!(
        error.contains(
            "must bind exact evidence `formal.fast.dev-tests`, found `formal.fast.editor-tests`"
        ),
        "{error}"
    );
}

#[test]
fn formal_step_registry_rejects_pairwise_evidence_substitution() {
    let mut records = formal::step_binding_records().unwrap();
    let first = records
        .iter()
        .position(|record| record.step_id == "fast.dev-tests")
        .unwrap();
    let second = records
        .iter()
        .position(|record| record.step_id == "fast.editor-tests")
        .unwrap();
    let first_evidence = records[first].evidence_id.clone();
    records[first].evidence_id = records[second].evidence_id.clone();
    records[second].evidence_id = first_evidence;

    let error = formal::build_projection(
        &formal::live_catalog().unwrap(),
        &all_steps(),
        records,
        formal::action_binding_records().unwrap(),
    )
    .unwrap_err();
    assert!(error.contains("must bind exact evidence `formal.fast.dev-tests`"));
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

    let error = formal::build_projection(
        &formal::live_catalog().unwrap(),
        &steps,
        formal::step_binding_records().unwrap(),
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
        &all_steps(),
        formal::step_binding_records().unwrap(),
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
fn formal_catalog_registry_rejects_duplicate_evidence_definitions() {
    let error = formal::parse_catalog_evidence(
        "formal.fast.dev-tests\tfast\theadless\n\
         formal.fast.dev-tests\tfast\theadless\n",
    )
    .unwrap_err();
    assert!(error.contains("duplicate catalog evidence definition"));
}

#[test]
fn formal_catalog_rejects_cross_domain_evidence_id_swaps() {
    let error = formal::parse_catalog_evidence(
        "formal.gpu.runtime-offscreen-render\tfast\theadless\n\
         formal.fast.dev-tests\tgpu\theadless\n",
    )
    .unwrap_err();
    assert!(
        error.contains(
            "catalog evidence `formal.gpu.runtime-offscreen-render` declares domain `fast`, but its ID derives exact domain `gpu`"
        ),
        "{error}"
    );
}

#[test]
fn formal_catalog_rejects_cross_domain_id_and_environment_pair_swaps() {
    let error = formal::parse_catalog_evidence(
        "formal.mac.editor-build-streaming\tfast\tmacos\n\
         formal.fast.dev-tests\tmac\theadless\n",
    )
    .unwrap_err();
    assert!(
        error.contains(
            "catalog evidence `formal.mac.editor-build-streaming` declares domain `fast`, but its ID derives exact domain `mac`"
        ),
        "{error}"
    );
}

#[test]
fn formal_catalog_rejects_domain_only_relabeling() {
    let error =
        formal::parse_catalog_evidence("formal.fast.dev-tests\tgpu\theadless\n").unwrap_err();
    assert!(
        error.contains(
            "catalog evidence `formal.fast.dev-tests` declares domain `gpu`, but its ID derives exact domain `fast`"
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
        &all_steps(),
        formal::step_binding_records().unwrap(),
        actions,
    )
    .unwrap_err();
    assert!(
        error.contains("must retain stable ID `action.play.read-play-state-snapshot`"),
        "{error}"
    );
}

#[test]
fn formal_catalog_oracle_and_step_policy_changes_invalidate_projected_cache_identity() {
    let catalog = formal::live_catalog().unwrap();
    let steps = all_steps();
    let baseline = formal::build_projection(
        &catalog,
        &steps,
        formal::step_binding_records().unwrap(),
        formal::action_binding_records().unwrap(),
    )
    .unwrap();
    let baseline_fingerprint = baseline
        .verifier_step("fast.dev-tests")
        .unwrap()
        .cache_fingerprint
        .clone();

    let mut changed_oracle = catalog.clone();
    changed_oracle.requirements[0].oracles[0]
        .description
        .push_str(" changed");
    let oracle_projection = formal::build_projection(
        &changed_oracle,
        &steps,
        formal::step_binding_records().unwrap(),
        formal::action_binding_records().unwrap(),
    )
    .unwrap();
    assert_ne!(
        oracle_projection
            .verifier_step("fast.dev-tests")
            .unwrap()
            .cache_fingerprint,
        baseline_fingerprint
    );

    let mut changed_steps = steps.clone();
    let dev_tests = changed_steps
        .iter_mut()
        .find(|step| step.id.as_str() == "fast.dev-tests")
        .unwrap();
    let EvidencePolicy::LibtestTarget(policy) = &mut dev_tests.evidence_policy else {
        panic!("fast.dev-tests must retain a typed libtest policy");
    };
    // The substitute sentinel has to name a test the recording lists, because a
    // sentinel the inventory does not contain is a configuration error the
    // projection rejects before any fingerprint can be compared.
    policy.required_suites[0]
        .expectations
        .macos_aarch64
        .as_mut()
        .expect("fast.dev-tests must retain Apple Silicon macOS evidence")
        .required_tests[0] =
        "tests::formal_catalog_oracle_and_step_policy_changes_invalidate_projected_cache_identity";
    let policy_projection = formal::build_projection(
        &catalog,
        &changed_steps,
        formal::step_binding_records().unwrap(),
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
    let mut catalog = formal::live_catalog().expect("live formal catalog");
    let baseline_projection = formal::build_projection(
        &catalog,
        &steps,
        formal::step_binding_records().expect("formal step bindings"),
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
    let changed_projection = formal::build_projection(
        &catalog,
        &steps,
        formal::step_binding_records().expect("formal step bindings"),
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
    let mut steps = all_steps();
    let original = steps
        .iter()
        .find(|step| step.id.as_str() == "fast.dev-tests")
        .unwrap();
    let duplicate_execution = original.clone();
    let duplicate = steps
        .iter_mut()
        .find(|step| step.id.as_str() == "fast.editor-tests")
        .unwrap();
    let duplicate_id = duplicate.id;
    let duplicate_name = duplicate.name;
    *duplicate = duplicate_execution;
    duplicate.id = duplicate_id;
    duplicate.name = duplicate_name;

    let error = formal::build_projection(
        &formal::live_catalog().unwrap(),
        &steps,
        formal::step_binding_records().unwrap(),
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
