use super::*;

#[test]
fn filtering_cannot_hide_an_invalid_catalog_step() {
    let visible = Step::command(
        "visible.format",
        "visible format",
        "cargo",
        vec!["fmt", "--check"],
    );
    let hidden = Step::command(
        "hidden.test",
        "hidden test",
        "cargo",
        vec!["test", "-p", "fixture"],
    );

    let error = select_steps(&[visible, hidden], &["visible".to_string()], &[]).unwrap_err();

    assert!(error.contains("test commands cannot use maintenance-command evidence"));
}

fn ordered_pair() -> [Step; 2] {
    [
        Step::command("fixture.producer", "producer", "true", vec![]),
        Step::command("fixture.consumer", "consumer", "true", vec![]).after("fixture.producer"),
    ]
}

fn artifact_pair() -> [Step; 2] {
    [
        Step::command("fixture.producer", "producer", "true", vec![])
            .producing_workspace_artifact("target/fixture.bin"),
        Step::command("fixture.consumer", "consumer", "true", vec![])
            .requiring_workspace_artifact("target/fixture.bin"),
    ]
}

#[test]
fn filtering_out_a_declared_predecessor_names_it_instead_of_running_without_it() {
    let error = select_steps(&ordered_pair(), &["fixture.consumer".to_string()], &[]).unwrap_err();

    assert!(error.contains("fixture.consumer"), "{error}");
    assert!(error.contains("fixture.producer"), "{error}");
    assert!(error.contains("--only=fixture.producer"), "{error}");
}

#[test]
fn skipping_a_declared_predecessor_is_refused_the_same_way() {
    let error = select_steps(&ordered_pair(), &[], &["fixture.producer".to_string()]).unwrap_err();

    assert!(error.contains("fixture.producer"), "{error}");
}

#[test]
fn a_selection_keeping_both_ends_of_an_edge_is_accepted() {
    let selected = select_steps(&ordered_pair(), &["fixture.".to_string()], &[]).unwrap();

    assert_eq!(selected.len(), 2);
}

/// Dropping the consumer leaves the producer with nothing pointing at it, so
/// the guard must not read an edge backwards and refuse a narrower run.
#[test]
fn filtering_out_a_dependent_leaves_its_predecessor_selectable() {
    let selected = select_steps(&ordered_pair(), &["fixture.producer".to_string()], &[]).unwrap();

    assert_eq!(selected.len(), 1);
}

#[test]
fn filtering_out_an_artifact_producer_names_it_and_the_only_argument() {
    let error = select_steps(&artifact_pair(), &["fixture.consumer".to_string()], &[]).unwrap_err();

    assert!(error.contains("fixture.consumer"), "{error}");
    assert!(error.contains("target/fixture.bin"), "{error}");
    assert!(error.contains("fixture.producer"), "{error}");
    assert!(error.contains("--only=fixture.producer"), "{error}");
}

#[test]
fn a_selection_keeping_both_ends_of_an_artifact_edge_is_accepted() {
    let selected = select_steps(&artifact_pair(), &["fixture.".to_string()], &[]).unwrap();

    assert_eq!(selected.len(), 2);
}

#[test]
fn filtering_out_an_artifact_consumer_leaves_its_producer_selectable() {
    let selected = select_steps(&artifact_pair(), &["fixture.producer".to_string()], &[]).unwrap();

    assert_eq!(selected.len(), 1);
}

#[test]
fn an_evidence_artifact_counts_as_a_producer() {
    let producer = Step::command("fixture.producer", "producer", "true", vec![])
        .producing_workspace_evidence("target/fixture.bin");
    let consumer = Step::command("fixture.consumer", "consumer", "true", vec![])
        .requiring_workspace_artifact("target/fixture.bin");
    let catalog = [producer, consumer];

    require_selected_dependencies(&catalog, &catalog).unwrap();
}

#[test]
fn managed_declaration_checks_require_a_selected_fresh_build_before_execution() {
    for (tier, consumers) in [
        (
            crate::verify::VerifyTier::Fast,
            &["fast.editor-host-tests", "fast.editor-shell-tests"][..],
        ),
        (
            crate::verify::VerifyTier::Editor,
            &["editor.declaration-reload"][..],
        ),
    ] {
        let catalog = tier.steps();
        let mut only = vec![
            "import.fixture-worker".to_string(),
            "editor.play-child-fixture".to_string(),
        ];
        only.extend(consumers.iter().map(|id| (*id).to_string()));
        let error = select_steps(&catalog, &only, &[]).unwrap_err();
        assert!(
            error.contains("--only=editor.managed-declarations"),
            "{error}"
        );

        only.push("editor.managed-declarations".to_string());
        let selected = select_steps(&catalog, &only, &[]).unwrap();
        let producer = selected
            .iter()
            .position(|step| step.id.as_str() == "editor.managed-declarations")
            .unwrap();
        let schedules = crate::verify::schedule::step_schedules(&selected);
        let resource = crate::verify::step::StepResource::DotnetOutput;
        assert!(schedules[producer].exclusive_resources.contains(&resource));
        for id in consumers {
            let consumer = selected
                .iter()
                .position(|step| step.id.as_str() == *id)
                .unwrap();
            assert!(schedules[consumer].dependencies.contains(&producer));
            assert!(schedules[consumer].exclusive_resources.contains(&resource));
            let dotnet_dir = selected[consumer]
                .workspace_env
                .iter()
                .find(|(key, _)| *key == "ACACIA_EDITOR_DOTNET_DIR")
                .unwrap()
                .1;
            for file in [
                "Acacia.Editor.dll",
                "Acacia.Engine.dll",
                "Acacia.Editor.runtimeconfig.json",
            ] {
                let artifact = format!("{dotnet_dir}/{file}");
                assert!(selected[producer]
                    .produced_artifacts
                    .iter()
                    .any(|entry| entry.path == artifact));
                assert!(selected[consumer]
                    .required_artifacts
                    .iter()
                    .any(|entry| entry.path == artifact));
            }
        }
    }
}
