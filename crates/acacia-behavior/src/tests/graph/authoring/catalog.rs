use acacia_graph::GraphValue;

use super::super::keys::key_ref;
use super::super::{
    BEHAVIOR_TASK_MANIFEST_SCHEMA, BehaviorGraphDescriptorKeys as Keys, BehaviorTaskCatalog, BehaviorTaskChoices,
    BehaviorTaskClaim, BehaviorTaskFieldKind, BehaviorTaskManifestStatus,
};
use super::{MANIFEST, current_manifest, load_current_manifest, load_manifest};
use crate::engine::{BehaviorTaskConfigReader, BehaviorTaskField};
use crate::engine::{NativeTask, NativeTaskContext, NativeTaskType};
use crate::{BehaviorGraph, LayerStatus};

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
    assert_eq!(expected.key.as_str(), "acacia.behavior.behaviorgraph");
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

/// A native task the catalog lists; it never runs here.
struct Wave;

impl NativeTask for Wave {
    fn tick(&mut self, _context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        LayerStatus::Success
    }
}

fn decode_wave(_reader: &BehaviorTaskConfigReader<'_>) {}

fn create_wave(_config: &()) -> Wave {
    Wave
}

const WAVE: &str = "acacia.test.wave";

fn labels() -> BehaviorTaskChoices {
    BehaviorTaskChoices {
        domain: "acacia.test".to_string(),
        source: "labels".to_string(),
        from: vec!["Graph".to_string()],
        filter: None,
        filter_from: None,
    }
}

fn slot_claim() -> BehaviorTaskClaim {
    BehaviorTaskClaim {
        group: "slot".to_string(),
        with: Vec::new(),
        held_while: Some("Mode".to_string()),
        held_value: Some("Busy".to_string()),
        zero_is_free: true,
    }
}

fn wave() -> NativeTaskType {
    let fields = [
        BehaviorTaskField::bool("Loop", false, true),
        BehaviorTaskField::int("Count", true, 2),
        BehaviorTaskField::float("Speed", false, 0.1),
        BehaviorTaskField::string("Label", false, None),
        BehaviorTaskField::choice("Mode", false, &["Calm", "Busy"], Some("Busy")),
        BehaviorTaskField::asset_ref::<BehaviorGraph>("Graph", false),
        BehaviorTaskField::identifier("Slot", false, 4),
    ];
    NativeTaskType::of_configured(WAVE, &fields, decode_wave, create_wave)
        .expect("the wave type declares")
        .with_enum_type("Mode", "acacia.test.Mode")
        .with_choices("Label", labels())
        .with_claim("Slot", slot_claim())
}

fn engine_row(id: &str) -> String {
    format!(
        r#"{{"leaves":[],"tasks":[{{"id":"{id}","fullName":"Acacia.Engine.Task","name":"Task",
        "category":null,"tooltip":null,"fields":[]}}]}}"#
    )
}

#[test]
fn native_task_types_are_listed_beside_the_project_tasks() {
    let wave = wave().with_name("Wave").with_category("Motion").with_tooltip("Waves");

    let catalog = load_current_manifest(MANIFEST).with_native_tasks(&[wave]);

    assert!(catalog.problems().is_empty(), "{:?}", catalog.problems());
    assert_eq!(catalog.status(), &BehaviorTaskManifestStatus::Loaded);
    assert!(catalog.task("game.strike").is_some());
    let wave = catalog.task(WAVE).expect("the native task is listed");
    assert_eq!((wave.full_name.as_str(), wave.name.as_str()), (WAVE, "Wave"));
    assert_eq!(wave.category.as_deref(), Some("Motion"));
    assert_eq!(wave.tooltip.as_deref(), Some("Waves"));
    let busy = key_ref(&format!("{}acacia.test.Mode.Busy", Keys::TASK_ENUM_PREFIX)).key;
    let rows: Vec<_> = wave
        .fields
        .iter()
        .map(|field| (field.name.as_str(), field.required, field.default.clone()))
        .collect();
    assert_eq!(
        rows,
        [
            ("Loop", false, Some(GraphValue::Bool(true))),
            ("Count", true, None),
            ("Speed", false, Some(GraphValue::F64(0.1))),
            ("Label", false, None),
            ("Mode", false, Some(GraphValue::Enum(busy))),
            ("Graph", false, None),
            ("Slot", false, Some(GraphValue::U64(4))),
        ]
    );
    let field = |name: &str| wave.field(name).expect("the field is listed");
    assert_eq!(field("Count").kind, BehaviorTaskFieldKind::Int);
    assert_eq!(field("Speed").kind, BehaviorTaskFieldKind::Float);
    assert_eq!(field("Slot").kind, BehaviorTaskFieldKind::Identifier);
    assert_eq!(
        field("Mode").kind,
        BehaviorTaskFieldKind::Choice {
            enum_type: "acacia.test.Mode".to_string(),
            members: vec!["Calm".to_string(), "Busy".to_string()],
        }
    );
    let BehaviorTaskFieldKind::AssetRef { expected } = &field("Graph").kind else {
        panic!("Graph is an asset field");
    };
    assert_eq!(expected.key.as_str(), "acacia.behavior.behaviorgraph");
    assert_eq!(field("Label").kind, BehaviorTaskFieldKind::String);
    assert_eq!(field("Label").choices, Some(labels()));
    assert_eq!(field("Slot").claim, Some(slot_claim()));
    assert_eq!(field("Loop").choices, None);
}

#[test]
fn a_native_type_without_a_name_is_listed_by_its_id() {
    let catalog = BehaviorTaskCatalog::absent().with_native_tasks(&[wave()]);

    let wave = catalog.task(WAVE).expect("listed without a manifest");
    assert_eq!(wave.name, WAVE);
    assert_eq!(wave.category, None);
    assert_eq!(catalog.status(), &BehaviorTaskManifestStatus::Absent);
}

#[test]
fn a_project_task_under_the_engine_ids_is_left_out_once_engine_tasks_join() {
    let loaded = load_current_manifest(&engine_row(WAVE));
    assert_eq!(
        loaded.task(WAVE).map(|task| task.full_name.as_str()),
        Some("Acacia.Engine.Task"),
        "the manifest alone reads as written"
    );

    let merged = loaded.clone().with_native_tasks(&[wave()]);
    assert_eq!(merged.task(WAVE).map(|task| task.full_name.as_str()), Some(WAVE));
    let [problem] = merged.problems() else {
        panic!("one row is left out: {:?}", merged.problems());
    };
    assert!(problem.contains(&format!("'{WAVE}'")), "{problem}");
    assert!(problem.contains("'acacia.'"), "{problem}");

    let alone = load_current_manifest(&engine_row("acacia.test.other")).with_native_tasks(&[]);
    assert!(alone.tasks().is_empty());
    assert_eq!(alone.problems().len(), 1);
}

#[test]
fn a_native_type_the_catalog_cannot_list_is_a_problem() {
    let bare = NativeTaskType::of_configured(
        "acacia.test.bare",
        &[BehaviorTaskField::choice("Mode", false, &["Calm"], None)],
        decode_wave,
        create_wave,
    )
    .expect("the bare type declares");
    let stray = wave().with_claim("Missing", slot_claim());

    let catalog = BehaviorTaskCatalog::absent().with_native_tasks(&[bare, stray, wave(), wave()]);

    let problems = catalog.problems();
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(problems[0].contains("'acacia.test.bare'") && problems[0].contains("names no enum type"));
    assert!(problems[1].contains("undeclared field 'Missing'"), "{}", problems[1]);
    assert_eq!(problems[2], format!("task type '{WAVE}' is declared twice"));
    let listed: Vec<_> = catalog.tasks().iter().map(|task| task.id.as_str()).collect();
    assert_eq!(listed, [WAVE]);
}
