use acacia_graph::GraphValue;

use super::super::{BehaviorTaskCatalog, BehaviorTaskFieldKind, BehaviorTaskManifestStatus};
use super::{MANIFEST, load_manifest};

fn broken_reason(text: &str) -> String {
    match load_manifest(text).status() {
        BehaviorTaskManifestStatus::Broken(_, reason) => reason.clone(),
        other => panic!("expected a broken manifest, got {other:?}"),
    }
}

fn task_with_field(field: &str) -> String {
    format!(
        r#"{{"schemaVersion":1,"leaves":[],"tasks":[{{"id":"a","fullName":"A","name":"A",
        "category":null,"tooltip":null,"fields":[{field}]}}]}}"#
    )
}

#[test]
fn a_loaded_manifest_lists_its_tasks_and_leaves() {
    let catalog = load_manifest(MANIFEST);

    assert_eq!(catalog.status(), &BehaviorTaskManifestStatus::Loaded);
    let strike = catalog.task("game.strike").expect("the task is listed");
    assert_eq!(strike.name, "Strike");
    assert_eq!(strike.category.as_deref(), Some("Combat"));
    assert_eq!(strike.fields.len(), 7);
    assert_eq!(
        strike.field("Speed").expect("Speed").default,
        Some(GraphValue::F64(1.5))
    );
    let graph = strike.field("Graph").expect("Graph");
    assert!(graph.required);
    assert_eq!(graph.default, None);
    let BehaviorTaskFieldKind::AssetRef { expected } = &graph.kind else {
        panic!("Graph is an asset field");
    };
    assert_eq!(expected.key.as_str(), "BehaviorGraphAsset");
    assert_eq!(catalog.leaves().len(), 3);
}

#[test]
fn no_manifest_is_absent_rather_than_broken() {
    let directory = tempfile::tempdir().expect("a temporary directory");

    let catalog = BehaviorTaskCatalog::load(directory.path());

    assert_eq!(catalog.status(), &BehaviorTaskManifestStatus::Absent);
    assert!(catalog.tasks().is_empty());
}

#[test]
fn a_manifest_that_cannot_be_used_is_broken_with_its_reason() {
    assert!(!broken_reason("{ not json").is_empty());
    assert!(
        broken_reason(r#"{"schemaVersion":2,"tasks":[],"leaves":[]}"#).contains("schema version")
    );
    let task = r#"{"id":"a","fullName":"A","name":"A","category":null,"tooltip":null,"fields":[]}"#;
    assert!(
        broken_reason(&format!(
            r#"{{"schemaVersion":1,"leaves":[],"tasks":[{task},{task}]}}"#
        ))
        .contains("declared twice")
    );
    assert!(
        broken_reason(
            r#"{"schemaVersion":1,"leaves":[],"tasks":[{"id":"badé","fullName":"A","name":"A",
        "category":null,"tooltip":null,"fields":[]}]}"#
        )
        .contains("node kind")
    );
}

#[test]
fn a_field_the_runtime_could_not_take_breaks_the_manifest() {
    for (field, expected) in [
        (
            r#"{"name":"A","kind":"int","required":false,"default":"three"}"#,
            "default",
        ),
        (
            r#"{"name":"A","kind":"enum","enumType":"E","values":["X"],"required":false,"default":"Y"}"#,
            "default",
        ),
        (
            r#"{"name":"A","kind":"bool","required":true,"default":true}"#,
            "required",
        ),
        (
            r#"{"name":"A","kind":"curve","required":true}"#,
            "unknown kind",
        ),
        (
            r#"{"name":"A","kind":"assetRef","required":true}"#,
            "asset type",
        ),
        (
            r#"{"name":"A","kind":"enum","values":[],"required":true}"#,
            "enum type",
        ),
        (r#"{"name":"é","kind":"bool","required":true}"#, "property"),
    ] {
        let reason = broken_reason(&task_with_field(field));
        assert!(reason.contains(expected), "{field}: {reason}");
    }
}

#[test]
fn an_optional_field_defaulting_to_null_starts_unset() {
    let catalog = load_manifest(&task_with_field(
        r#"{"name":"Clip","kind":"assetRef","assetType":"Clip","required":false,"default":null}"#,
    ));

    assert_eq!(catalog.status(), &BehaviorTaskManifestStatus::Loaded);
    let field = catalog
        .task("a")
        .and_then(|task| task.field("Clip"))
        .expect("Clip");
    assert!(!field.required);
    assert_eq!(field.default, None);
}
