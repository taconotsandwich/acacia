#[test]
fn formatter_linter_and_source_inventory_gates_never_reuse_passes() {
    let mut steps = Vec::new();
    for tier in VerifyTier::ALL {
        for step in tier.steps() {
            if !steps
                .iter()
                .any(|seen: &Step| seen.id.as_str() == step.id.as_str())
            {
                steps.push(step);
            }
        }
    }

    let expected_lint_ids = [
        "fast.rustfmt",
        "fast.game-cli-clippy",
        "fast.dev-cli-clippy",
        "fast.editor-clippy",
        "isolation.video-featureless-lint",
        "isolation.video-ui-only-lint",
        "isolation.video-audio-only-lint",
        "quality.warnings-runtime-clean",
        "quality.warnings-editor",
    ];
    let actual_lint_ids = steps
        .iter()
        .filter(|step| {
            (step.program == "just" && matches!(step.args.first().copied(), Some("fmt" | "clippy-game" | "clippy-dev" | "clippy-editor" | "warnings-runtime" | "warnings-editor")))
                || step.program == "cargo"
                && crate::verify::cargo_command(&step.args)
                    .is_some_and(|(command, _)| matches!(command, "fmt" | "clippy"))
        })
        .map(|step| step.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(actual_lint_ids, expected_lint_ids);

    for id in expected_lint_ids
        .into_iter()
        .chain(["fast.line-cap", "fast.unsafe-budget", "fast.complexity"])
    {
        let step = steps
            .iter()
            .find(|step| step.id.as_str() == id)
            .unwrap_or_else(|| panic!("missing tool-sensitive gate {id}"));
        assert!(step.no_cache, "{id} must execute on every verifier run");
        assert!(!step.cache_eligible(), "{id} must reject historical passes");
    }

    let line_cap = steps
        .iter()
        .find(|step| step.id.as_str() == "fast.line-cap")
        .expect("line-cap gate");
    assert_eq!(
        line_cap.args,
        vec!["run", "-p", "acacia-dev", "--", "check", "line-cap"]
    );
    let unsafe_budget = steps
        .iter()
        .find(|step| step.id.as_str() == "fast.unsafe-budget")
        .expect("unsafe-budget gate");
    assert_eq!(
        unsafe_budget.args,
        vec!["run", "-p", "acacia-dev", "--", "unsafe-budget"]
    );
    let complexity = steps
        .iter()
        .find(|step| step.id.as_str() == "fast.complexity")
        .expect("complexity gate");
    assert_eq!(
        complexity.args,
        vec!["run", "-p", "acacia-dev", "--", "check", "complexity"]
    );
}

#[test]
fn artifact_reset_steps_never_reuse_passes() {
    let mut resets = Vec::new();
    for tier in VerifyTier::ALL {
        for step in tier.steps() {
            if step.program == "rm"
                && !resets
                    .iter()
                    .any(|seen: &Step| seen.id.as_str() == step.id.as_str())
            {
                resets.push(step);
            }
        }
    }

    assert_eq!(
        resets
            .iter()
            .map(|step| step.id.as_str())
            .collect::<Vec<_>>(),
        [
            "isolation.runtime-wasm-web-reset",
            "isolation.runtime-wasm-scaffold-reset",
            "isolation.nostd-host-desktop-reset",
            "isolation.nostd-host-bare-reset",
        ]
    );
    for step in resets {
        let expected = match step.id.as_str() {
            "isolation.runtime-wasm-web-reset" | "isolation.runtime-wasm-scaffold-reset" => vec![
                "-f",
                "target/acacia-dev/runtime-wasm32/wasm32-unknown-unknown/debug/acacia_runtime.wasm",
            ],
            "isolation.nostd-host-desktop-reset" => {
                vec!["-rf", "target/acacia-dev/nostd-host/desktop"]
            }
            "isolation.nostd-host-bare-reset" => {
                vec!["-rf", "target/acacia-dev/nostd-host/bare"]
            }
            other => panic!("unexpected reset step {other}"),
        };
        assert_eq!(step.args, expected, "{}", step.id.as_str());
        assert!(step.no_cache, "{} must always remove stale output", step.id.as_str());
        assert!(!step.cache_eligible(), "{} must reject cached passes", step.id.as_str());
    }
}

#[test]
fn fixture_steps_reuse_passes_and_stage_every_row() {
    let mut staged = std::collections::BTreeSet::new();
    for tier in VerifyTier::ALL {
        for step in tier.steps() {
            if let Some(fixture) = crate::fixtures::Fixture::staged_by(&step.args) {
                assert!(step.cache_eligible(), "{} must reuse passes", step.id.as_str());
                staged.insert(fixture.name);
            }
        }
    }
    assert!(
        crate::fixtures::FIXTURES
            .iter()
            .all(|fixture| staged.contains(fixture.name)),
        "every fixture row needs a step: {staged:?}"
    );
}
