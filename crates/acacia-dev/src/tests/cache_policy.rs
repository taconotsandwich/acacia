#[test]
fn formatter_linter_and_source_inventory_gates_never_reuse_passes() {
    let steps = crate::step_catalog::live_catalog_steps();
    let lint_ids = steps
        .iter()
        .filter(|step| {
            let args = step.args();
            match step.program() {
                "just" => matches!(
                    args.first().copied(),
                    Some(
                        "fmt"
                            | "clippy-game"
                            | "clippy-dev"
                            | "clippy-editor"
                            | "warnings-runtime"
                            | "warnings-editor"
                    )
                ),
                "cargo" => matches!(
                    args.iter().find(|arg| !arg.starts_with(['-', '+'])).copied(),
                    Some("fmt" | "clippy")
                ),
                _ => false,
            }
        })
        .map(|step| step.id.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        lint_ids,
        std::collections::BTreeSet::from([
            "fast.rustfmt",
            "fast.game-cli-clippy",
            "fast.dev-cli-clippy",
            "fast.editor-clippy",
            "isolation.video-featureless-lint",
            "isolation.video-ui-only-lint",
            "isolation.video-audio-only-lint",
            "quality.warnings-runtime-clean",
            "quality.warnings-editor",
        ])
    );

    for (id, expected) in [
        (
            "fast.line-cap",
            &["cargo", "run", "-p", "acacia-dev", "--", "check", "line-cap"][..],
        ),
        (
            "fast.unsafe-budget",
            &["cargo", "run", "-p", "acacia-dev", "--", "unsafe-budget"],
        ),
        (
            "fast.complexity",
            &["cargo", "run", "-p", "acacia-dev", "--", "check", "complexity"],
        ),
    ] {
        let step = steps
            .iter()
            .find(|step| step.id == id)
            .unwrap_or_else(|| panic!("missing tool-sensitive gate {id}"));
        assert_eq!(step.command, expected, "{id}");
    }
}

#[test]
fn artifact_reset_steps_never_reuse_passes() {
    let steps = crate::step_catalog::live_catalog_steps();
    let resets = steps
        .iter()
        .filter(|step| step.program() == "rm")
        .map(|step| (step.id.as_str(), step.args()))
        .collect::<std::collections::BTreeMap<_, _>>();
    let wasm = vec![
        "-f",
        "target/acacia-dev/runtime-wasm32/wasm32-unknown-unknown/debug/acacia_runtime.wasm",
    ];
    assert_eq!(
        resets,
        std::collections::BTreeMap::from([
            ("isolation.runtime-wasm-web-reset", wasm.clone()),
            ("isolation.runtime-wasm-scaffold-reset", wasm),
            (
                "isolation.nostd-host-desktop-reset",
                vec!["-rf", "target/acacia-dev/nostd-host/desktop"],
            ),
            (
                "isolation.nostd-host-bare-reset",
                vec!["-rf", "target/acacia-dev/nostd-host/bare"],
            ),
        ])
    );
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
