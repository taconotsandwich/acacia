//! Declaring native task types and binding a graph's typed task nodes to them.

use acacia_core::AssetId;

use super::{
    Log, PROBE, Probe, ProbeConfig, Value, any_graph, config, create_probe, decode_probe, node, probe, probe_set,
    probe_type, task, tree,
};
use crate::BtNodeKind;
use crate::engine::{NativeTaskSet, NativeTaskType};
use crate::script::{BehaviorTaskField, BehaviorTaskTypeError};
use crate::typed_task::BehaviorBindingProblemKind as Kind;

#[derive(Clone, Debug, Default, acacia_ecs::Component)]
struct Written;

fn idle() -> Probe {
    create_probe(&ProbeConfig {
        label: String::new(),
        ticks: 0,
    })
}

#[test]
fn a_native_type_lives_under_the_engine_id_space() {
    assert_eq!(
        NativeTaskType::of("game.strike", idle).map(|task_type| task_type.id().to_string()),
        Err(BehaviorTaskTypeError::InvalidId("game.strike".to_string()))
    );
    assert_eq!(
        NativeTaskType::of("acacia. strike", idle).map(|task_type| task_type.id().to_string()),
        Err(BehaviorTaskTypeError::InvalidId("acacia. strike".to_string()))
    );
    let fields = [
        BehaviorTaskField::int("Ticks", false, 0),
        BehaviorTaskField::int("Ticks", true, 1),
    ];
    assert_eq!(
        NativeTaskType::of_configured(PROBE, &fields, decode_probe, create_probe).map(|_| ()),
        Err(BehaviorTaskTypeError::DuplicateField {
            task: PROBE.to_string(),
            field: "Ticks".to_string(),
        })
    );
    assert_eq!(
        NativeTaskType::of(PROBE, idle).map(|task_type| task_type.id().to_string()),
        Ok(PROBE.to_string())
    );
}

#[test]
fn a_type_lists_each_component_its_tasks_write_once() {
    let task_type = probe_type()
        .with_write::<Written>()
        .with_write::<Log>()
        .with_write::<Written>();

    assert_eq!(task_type.writes(), ["Written", "Log"]);
    assert!(probe_type().writes().is_empty());
}

#[test]
fn a_set_refuses_a_second_type_with_one_id() {
    let mut set = NativeTaskSet::default();
    assert!(set.is_empty());
    set.register(probe_type()).expect("the first registers");

    assert_eq!(
        set.register(probe_type()),
        Err(BehaviorTaskTypeError::DuplicateTaskType(PROBE.to_string()))
    );
    assert!(!set.is_empty());
}

#[test]
fn issued_owners_are_distinct_and_apart_from_game_owners() {
    let set = NativeTaskSet::default();
    let first = set.issue_owner().value();
    let second = set.issue_owner().value();

    assert_eq!(first, (1 << 63) | 1);
    assert_eq!(second, (1 << 63) | 2);
    assert_eq!(
        NativeTaskSet::default().issue_owner().value(),
        first,
        "each world counts its own"
    );
}

#[test]
fn only_configured_nodes_under_the_engine_id_space_bind_natively() {
    let graph = tree(|bytes| {
        node(bytes, BtNodeKind::Parallel, None, None, 4);
        task(bytes, PROBE, Some(&probe("native", 0)));
        task(bytes, "acacia.test.untyped", None);
        task(bytes, "game.typed", Some(&probe("managed", 0)));
        task(bytes, "Managed", None);
    });

    let tasks = probe_set().bind(&graph, &any_graph).expect("the graph binds");

    assert!(tasks.factory(0).is_some());
    for index in 1..4 {
        assert!(tasks.factory(index).is_none(), "leaf {index} is the host's");
    }
}

#[test]
fn binding_names_every_problem_in_leaf_order() {
    let asset = AssetId::from_stable_name("graph");
    let graph = tree(|bytes| {
        node(bytes, BtNodeKind::Parallel, None, None, 4);
        task(bytes, "acacia.test.missing", Some(&probe("missing", 0)));
        let bad = config(&[
            ("Extra", Value::Int(1)),
            ("Graph", Value::Asset(asset)),
            ("Mode", Value::Choice("Asleep")),
            ("Ticks", Value::Text("two")),
        ]);
        task(bytes, PROBE, Some(&bad));
        task(bytes, "acacia.test.unreadable", Some(&[1, 0]));
        task(bytes, PROBE, Some(&probe("fine", 1)));
    });
    let refuse = |id: AssetId| -> Result<String, String> { Err(format!("asset {id} is not in the catalog")) };

    let error = probe_set().bind(&graph, &refuse).expect_err("the graph does not bind");

    let problems: Vec<_> = error
        .problems()
        .iter()
        .map(|problem| (problem.kind, problem.leaf.as_str(), problem.field.as_deref()))
        .collect();
    assert_eq!(
        problems,
        [
            (Kind::MissingTaskType, "acacia.test.missing", None),
            (Kind::UnknownField, PROBE, Some("Extra")),
            (Kind::UnresolvedAsset, PROBE, Some("Graph")),
            (Kind::IncompatibleValue, PROBE, Some("Mode")),
            (Kind::IncompatibleValue, PROBE, Some("Ticks")),
            (Kind::IncompatibleValue, "acacia.test.unreadable", None),
        ]
    );
    let message = error.to_string();
    assert!(message.starts_with("Behavior graph cannot bind its engine tasks. "));
    for problem in error.problems() {
        assert!(
            message.contains(&problem.message),
            "{message} names {}",
            problem.message
        );
    }
    assert!(message.contains(&format!("asset {asset} is not in the catalog")));
}

#[test]
fn an_asset_field_binds_only_to_an_asset_of_its_type() {
    let asset = AssetId::from_stable_name("graph");
    let graph = tree(|bytes| task(bytes, PROBE, Some(&config(&[("Graph", Value::Asset(asset))]))));
    let texture = |_: AssetId| -> Result<String, String> { Ok(String::from("Texture")) };

    let error = probe_set().bind(&graph, &texture).expect_err("a texture is no graph");

    assert_eq!(error.problems().len(), 1);
    assert_eq!(error.problems()[0].kind, Kind::UnresolvedAsset);
    assert!(probe_set().bind(&graph, &any_graph).is_ok());
}

#[test]
fn an_empty_asset_reference_leaves_an_optional_field_unset() {
    let graph = tree(|bytes| task(bytes, PROBE, Some(&config(&[("Graph", Value::Asset(AssetId::NIL))]))));
    let refuse = |_: AssetId| -> Result<String, String> { Err(String::from("no catalog")) };

    assert!(probe_set().bind(&graph, &refuse).is_ok());
}
