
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
