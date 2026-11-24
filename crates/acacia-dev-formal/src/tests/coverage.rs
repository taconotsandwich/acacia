#[test]
fn action_case_labels_are_stable() {
    assert_eq!(CaseKind::Failure.label(), "failure");
    assert_eq!(CaseKind::UndoRedo.label(), "undo-redo");
    assert_eq!(CaseKind::Unavailable.label(), "unavailable");
}

#[test]
fn action_coverage_is_exact_catalog_projection_without_narrative_substitution() {
    let render = action_coverage(find_action("play", "render frame")).unwrap();
    assert_eq!(render.action_id, "action.play.render-frame");
    assert_eq!(render.status, ActionDisposition::Covered);
    assert_eq!(
        render.evidence_ids,
        vec!["formal.gpu.runtime-offscreen-render"]
    );
    assert_eq!(render.requirement_ids, vec!["testing.verifier.gpu"]);
    assert_eq!(render.step_ids, vec!["gpu.runtime-offscreen-render"]);
    assert!(render.tiers.contains(&"gpu-runtime".to_owned()));

    let linux_player = action_coverage(find_action("build", "build Linux player")).unwrap();
    assert_eq!(linux_player.status, ActionDisposition::Deferred);
    assert!(linux_player.evidence_ids.is_empty());
    assert!(linux_player.requirement_ids.is_empty());
    assert!(linux_player.step_ids.is_empty());
    assert!(linux_player.tiers.is_empty());
}

#[test]
fn high_risk_action_bindings_retain_reviewed_semantic_owners() {
    assert_binding(
        "play",
        "preserve authored render components in play overlay",
        ActionDisposition::Covered,
        &["formal.gpu.shell-viewport-model"],
    );
    assert_binding(
        "viewport",
        "map scaled overlay pointer coordinates into canvas layout space",
        ActionDisposition::Covered,
        &["formal.viewport.canvas-pointer-mapping"],
    );
    assert_binding(
        "tilemap",
        "pick the containing isometric diamond from local coordinates",
        ActionDisposition::Covered,
        &["formal.tilemap.isometric-picking"],
    );
    assert_binding(
        "tilemap",
        "generate and update collision geometry from tile definitions",
        ActionDisposition::Covered,
        &[
            "formal.tilemap.collision-integration",
            "formal.tilemap.collision-invalidation",
        ],
    );
    assert_binding(
        "session-replay",
        "dispatch malformed JSON and bad route requests",
        ActionDisposition::Covered,
        &[
            "formal.editor.ux-snapshots",
            "formal.replay.protocol-unit",
        ],
    );
    assert_binding(
        "mac-ui",
        "verify Metal adapter and viewport render readback",
        ActionDisposition::Covered,
        &["formal.viewport.render-readback"],
    );
    assert_binding(
        "mac-ui",
        "drive native focus keyboard pointer canvas hit testing and text input",
        ActionDisposition::Deferred,
        &[],
    );
    assert_binding(
        "dogfood",
        "build scripts and enter play",
        ActionDisposition::Deferred,
        &[],
    );
    assert_binding(
        "dogfood-runtime",
        "exercise runtime asset server window keyboard and mouse APIs from scripts",
        ActionDisposition::Covered,
        &["formal.coreclr.runtime-api-probe"],
    );
}

#[test]
fn every_action_has_explicit_coverage_and_known_tiers() {
    let tiers = acacia_dev_catalog::step_catalog::live_catalog_steps()
        .into_iter()
        .flat_map(|step| step.tiers)
        .collect::<std::collections::BTreeSet<_>>();
    for spec in ACTIONS {
        let coverage = action_coverage(spec).unwrap();
        assert!(coverage.action_id.starts_with("action."));
        match coverage.status {
            ActionDisposition::Covered => assert!(!coverage.evidence_ids.is_empty()),
            ActionDisposition::Deferred => {}
            ActionDisposition::NotImplemented => assert!(coverage.evidence_ids.is_empty()),
        }
        for tier in &coverage.tiers {
            assert!(
                tiers.contains(tier),
                "{} / {} references unknown verifier tier {tier}",
                spec.category,
                spec.action
            );
        }
    }
}

#[test]
fn every_action_has_non_happy_path_coverage() {
    assert!(
        ACTIONS.len() >= 110,
        "action inventory should stay explicit"
    );
    for spec in ACTIONS {
        assert!(
            spec.cases.iter().any(|case| case.is_non_happy_path()),
            "{} / {} only covers the happy path",
            spec.category,
            spec.action
        );
    }
}

#[test]
fn tween_actions_bind_every_live_tween_test_step() {
    assert_binding(
        "tween",
        "compose and control native playback",
        ActionDisposition::Covered,
        &[
            "formal.breadth.acacia-acceptance",
            "formal.tween.allocations-audio",
            "formal.tween.native",
            "formal.tween.native-audio",
            "formal.tween.native-material",
            "formal.tween.native-material-color",
            "formal.tween.native-ui",
        ],
    );
    assert_binding(
        "tween",
        "keep prepared playback allocation free",
        ActionDisposition::Covered,
        &[
            "formal.breadth.acacia-acceptance",
            "formal.tween.allocations",
            "formal.tween.allocations-audio",
        ],
    );
    assert_binding(
        "tween",
        "execute the required native managed bridge",
        ActionDisposition::Covered,
        &["formal.tween.managed"],
    );
    let mut bound = std::collections::BTreeSet::new();
    for spec in ACTIONS.iter().filter(|spec| spec.category == "tween") {
        let coverage = action_coverage(spec).unwrap();
        let expected = if spec.action == "execute the required native managed bridge" {
            vec!["testing.verifier.tween"]
        } else {
            vec!["testing.verifier.breadth", "testing.verifier.tween"]
        };
        assert_eq!(coverage.requirement_ids, expected);
        bound.extend(coverage.step_ids);
    }
    let mut registered = acacia_dev_catalog::step_catalog::live_catalog_steps()
        .into_iter()
        .filter(|step| step.id.starts_with("tween.") && step.is_test_bearing())
        .map(|step| step.id)
        .collect::<std::collections::BTreeSet<_>>();
    registered.insert("breadth.acacia-acceptance".to_owned());
    assert_eq!(bound, registered);
}

#[test]
fn actions_json_includes_coverage_status_and_tiers() {
    let value = actions_json().unwrap();
    assert_eq!(
        value["coverageModel"]["coveredMeans"],
        "reviewed evidence binding; not scenario-level semantic proof"
    );
    assert_eq!(
        value["coverageModel"]["scenarioLevelSemanticProof"],
        false
    );
    let actions = value["actions"].as_array().unwrap();
    assert_eq!(actions.len(), ACTIONS.len());

    let render = actions
        .iter()
        .find(|item| item["category"] == "play" && item["action"] == "render frame")
        .unwrap();
    assert_eq!(render["coverage"]["status"], "covered");
    assert_eq!(render["coverage"]["actionId"], "action.play.render-frame");
    assert_eq!(
        render["coverage"]["evidenceIds"],
        serde_json::json!(["formal.gpu.runtime-offscreen-render"])
    );
    assert!(render["coverage"]["tiers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|tier| tier.as_str() == Some("gpu-runtime")));

    let linux_ui = actions
        .iter()
        .find(|item| {
            item["category"] == "linux-ui"
                && item["action"] == "launch editor shell and detect window"
        })
        .unwrap();
    assert_eq!(linux_ui["coverage"]["status"], "deferred");
    assert!(linux_ui["coverage"].get("detail").is_none());
}

#[test]
fn action_binding_parser_rejects_unknown_duplicate_and_substituted_bindings() {
    let unknown = formal::parse_action_bindings(
        "play\trender frame\taction.play.render-frame\tinvented\t-\n",
    )
    .unwrap_err();
    assert!(unknown.contains("unknown formal action disposition"));

    let duplicate = formal::parse_action_bindings(
        "play\trender frame\taction.play.render-frame\tcovered\tformal.gpu.runtime-offscreen-render\n\
         play\trender frame\taction.play.render-frame-copy\tcovered\tformal.gpu.runtime-offscreen-render\n",
    )
    .unwrap_err();
    assert!(duplicate.contains("duplicate formal action display binding"));

    let mut records = formal::action_binding_records().unwrap();
    let substituted = records
        .iter_mut()
        .find(|record| record.category == "play" && record.action == "render frame")
        .unwrap();
    substituted.action = "substituted render frame";
    let error = formal::build_projection(
        &formal::live_catalog().unwrap(),
        &acacia_dev_catalog::step_catalog::live_catalog_steps(),
        records,
    )
    .unwrap_err();
    assert!(error.contains("action `play/render frame` has no exact formal binding"));
}

#[test]
fn action_binding_parser_requires_canonical_evidence_order() {
    let error = formal::parse_action_bindings(
        "play\tmove pointer\taction.play.move-pointer\tcovered\tformal.input.route-snapshot;formal.coreclr.runtime-api-probe\n",
    )
    .unwrap_err();
    assert!(error.contains("evidence definitions must be sorted by ID"));
}

fn find_action(category: &str, action: &str) -> &'static ActionSpec {
    ACTIONS
        .iter()
        .find(|spec| spec.category == category && spec.action == action)
        .unwrap_or_else(|| panic!("missing action {category} / {action}"))
}

fn assert_binding(
    category: &str,
    action: &str,
    disposition: ActionDisposition,
    evidence_ids: &[&str],
) {
    let coverage = action_coverage(find_action(category, action)).unwrap();
    assert_eq!(coverage.status, disposition, "{category} / {action}");
    assert_eq!(
        coverage
            .evidence_ids
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        evidence_ids,
        "{category} / {action}"
    );
}
