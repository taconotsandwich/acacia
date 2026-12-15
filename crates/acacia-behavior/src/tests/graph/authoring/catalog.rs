use acacia_graph::GraphValue;

use super::super::{
    BEHAVIOR_TASK_MANIFEST_SCHEMA, BehaviorTaskCatalog, BehaviorTaskChoices, BehaviorTaskClaim, BehaviorTaskFieldKind,
    BehaviorTaskManifestStatus,
};
use super::{MANIFEST, current_manifest, load_current_manifest, load_manifest};

fn broken_reason(text: &str) -> String {
    match load_manifest(text).status() {
        BehaviorTaskManifestStatus::Broken(_, reason) => reason.clone(),
        other => panic!("expected a broken manifest, got {other:?}"),
    }
}

fn task_with_field(field: &str) -> String {
    task_with_fields(field)
}

fn task_with_fields(fields: &str) -> String {
    format!(
        r#"{{"leaves":[],"tasks":[{{"id":"a","fullName":"A","name":"A",
        "category":null,"tooltip":null,"fields":[{fields}]}}]}}"#
    )
}

#[test]
fn a_loaded_manifest_lists_its_tasks_and_leaves() {
    let catalog = load_current_manifest(MANIFEST);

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
    let expected = BEHAVIOR_TASK_MANIFEST_SCHEMA;
    let unsupported = expected + 1;
    let valid = r#"{"tasks":[],"leaves":[]}"#;
    assert_eq!(
        load_current_manifest(valid).status(),
        &BehaviorTaskManifestStatus::Loaded
    );
    assert_eq!(
        broken_reason(&format!(r#"{{"schemaVersion":{unsupported},"tasks":[],"leaves":[]}}"#)),
        format!("schema version {unsupported} is not the supported {expected}")
    );
    let task = r#"{"id":"a","fullName":"A","name":"A","category":null,"tooltip":null,"fields":[]}"#;
    assert!(
        broken_reason(&current_manifest(&format!(
            r#"{{"leaves":[],"tasks":[{task},{task}]}}"#
        )))
        .contains("declared twice")
    );
    assert!(
        broken_reason(&current_manifest(
            r#"{"leaves":[],"tasks":[{"id":"badé","fullName":"A","name":"A",
        "category":null,"tooltip":null,"fields":[]}]}"#
        ))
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
            r#"{"name":"A","kind":"choice","enumType":"E","values":["X"],"required":false,"default":"Y"}"#,
            "default",
        ),
        (
            r#"{"name":"A","kind":"bool","required":true,"default":true}"#,
            "required",
        ),
        (r#"{"name":"A","kind":"curve","required":true}"#, "unknown kind"),
        (r#"{"name":"A","kind":"assetRef","required":true}"#, "asset type"),
        (
            r#"{"name":"A","kind":"choice","values":[],"required":true}"#,
            "enum type",
        ),
        (r#"{"name":"é","kind":"bool","required":true}"#, "property"),
    ] {
        let reason = broken_reason(&current_manifest(&task_with_field(field)));
        assert!(reason.contains(expected), "{field}: {reason}");
    }
}

#[test]
fn an_optional_field_defaulting_to_null_starts_unset() {
    let catalog = load_current_manifest(&task_with_field(
        r#"{"name":"Clip","kind":"assetRef","assetType":"Clip","required":false,"default":null}"#,
    ));

    assert_eq!(catalog.status(), &BehaviorTaskManifestStatus::Loaded);
    let field = catalog.task("a").and_then(|task| task.field("Clip")).expect("Clip");
    assert!(!field.required);
    assert_eq!(field.default, None);
}

#[test]
fn an_asset_field_expects_the_catalog_key_the_manifest_names() {
    let catalog = load_current_manifest(&task_with_field(
        r#"{"name":"Clip","kind":"assetRef","assetType":"acacia.game.clip","required":false}"#,
    ));

    let field = catalog.task("a").and_then(|task| task.field("Clip")).expect("Clip");
    let BehaviorTaskFieldKind::AssetRef { expected } = &field.kind else {
        panic!("Clip is an asset field");
    };
    assert_eq!(expected.key.as_str(), "acacia.game.clip");
}

#[test]
fn a_field_declares_where_its_choices_come_from_and_what_it_claims() {
    let catalog = load_current_manifest(&task_with_fields(
        r#"{"name":"Source","kind":"assetRef","assetType":"t","required":false},
        {"name":"Mode","kind":"choice","enumType":"M","values":["A","B"],"required":false},
        {"name":"Name","kind":"string","required":false,
         "choices":{"domain":"d","source":"names","from":["Source"],
                    "filter":"kind","filterFrom":"Mode"},
         "claim":{"group":"g","with":["Source"],"heldWhile":"Mode","heldValue":"B",
                  "zeroIsFree":true}}"#,
    ));

    assert_eq!(catalog.status(), &BehaviorTaskManifestStatus::Loaded);
    let name = catalog.task("a").and_then(|task| task.field("Name")).expect("Name");
    assert_eq!(
        name.choices,
        Some(BehaviorTaskChoices {
            domain: "d".to_string(),
            source: "names".to_string(),
            from: vec!["Source".to_string()],
            filter: Some("kind".to_string()),
            filter_from: Some("Mode".to_string()),
        })
    );
    assert_eq!(
        name.claim,
        Some(BehaviorTaskClaim {
            group: "g".to_string(),
            with: vec!["Source".to_string()],
            held_while: Some("Mode".to_string()),
            held_value: Some("B".to_string()),
            zero_is_free: true,
        })
    );
}

#[test]
fn a_choice_or_claim_naming_what_its_task_lacks_breaks_the_manifest() {
    let asset = r#"{"name":"Source","kind":"assetRef","assetType":"t","required":false},
        {"name":"Mode","kind":"choice","enumType":"M","values":["A"],"required":false},"#;
    for (declared, expected) in [
        (r#""choices":{"domain":"d","source":"s","from":[]}"#, "no field"),
        (
            r#""choices":{"domain":"d","source":"s","from":["Mode"]}"#,
            "no asset field",
        ),
        (
            r#""choices":{"domain":"d","source":"s","from":["Absent"]}"#,
            "no asset field",
        ),
        (
            r#""choices":{"domain":"d","source":"s","from":["Source"],"filterFrom":"Absent"}"#,
            "filters by",
        ),
        (r#""claim":{"group":"g","with":["Absent"]}"#, "claims with"),
        (r#""claim":{"group":"g","heldWhile":"Mode"}"#, "holds its claim"),
        (
            r#""claim":{"group":"g","heldWhile":"Mode","heldValue":"Absent"}"#,
            "holds its claim",
        ),
        (
            r#""claim":{"group":"g","heldWhile":"Source","heldValue":"A"}"#,
            "holds its claim",
        ),
        (r#""claim":{"group":"g","nonsense":true}"#, "nonsense"),
    ] {
        let fields = format!(r#"{asset}{{"name":"Name","kind":"string","required":false,{declared}}}"#);
        let reason = broken_reason(&current_manifest(&task_with_fields(&fields)));
        assert!(reason.contains(expected), "{declared}: {reason}");
    }
}
