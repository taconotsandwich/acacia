//! What a document holds besides nodes and edges: the settings and variables its
//! schema lets an author declare, along the paths the side panel calls.

use crate::session::GraphEditing;
use std::collections::BTreeMap;

use acacia_graph::{
    GraphListValue, GraphMapValue, GraphSchema, GraphTypeDescriptor, GraphValue, GraphVariable,
    PropertyDescriptor, VariableId, VariableScope, VariableTypeDescriptor,
};

use super::empty_domain::{created_from, key, node, property, schema};
use super::schemas::{created_node, kind};
use super::*;
use acacia_editor::state::ComponentArrayOp;

const OWNER: &str = "test.editor.authored.node.owner";
const AMOUNT: &str = "test.editor.authored.property.amount";
const POINTS: &str = "test.editor.authored.property.points";
const SPEED: &str = "test.editor.authored.setting.speed";
const TITLE: &str = "test.editor.authored.setting.title";
const WATCHED: &str = "test.editor.authored.setting.watched";
const FLOAT: &str = "test.editor.authored.type.float";
const FLAG: &str = "test.editor.authored.type.flag";
const FLOAT_FIELD: &str = "test.editor.authored.type.float_field";
const POINT: &str = "test.editor.authored.type.point";

fn blank(key: &str, label: &str, value: GraphValue) -> PropertyDescriptor {
    PropertyDescriptor {
        blank: Some(value),
        required: false,
        ..property(key, label, None, Vec::new())
    }
}

fn no_variable() -> GraphValue {
    GraphValue::Variable(VariableId::NIL)
}

fn point(at: f64, amount: GraphValue) -> GraphValue {
    GraphValue::Map(GraphMapValue {
        value_type: descriptor(POINT).unwrap(),
        values: BTreeMap::from([
            ("at".to_string(), GraphValue::F64(at)),
            ("amount".to_string(), amount),
        ]),
    })
}

/// A document with three settings and two offered variable types, and a kind
/// holding a field typed as naming float variables and a list of map elements.
fn document_schema() -> GraphSchema {
    let mut schema = schema();
    schema.settings = vec![
        property(SPEED, "Speed", Some(GraphValue::F64(1.0)), Vec::new()),
        blank(TITLE, "Title", GraphValue::String(String::new())),
        blank(WATCHED, "Watched", no_variable()),
    ];
    schema.variable_types = vec![
        VariableTypeDescriptor {
            data_type: descriptor(FLOAT).unwrap(),
            display_name: "Float".to_string(),
            default_value: Some(GraphValue::F64(0.0)),
        },
        VariableTypeDescriptor {
            data_type: descriptor(FLAG).unwrap(),
            display_name: "Flag".to_string(),
            default_value: None,
        },
    ];
    schema.types.push(GraphTypeDescriptor {
        reference: descriptor(FLOAT_FIELD).unwrap(),
        display_name: "Float Field".to_string(),
        color: None,
        variable_type: Some(descriptor(FLOAT).unwrap()),
    });
    schema.nodes.push(kind(
        OWNER,
        "Owner",
        Vec::new(),
        vec![
            PropertyDescriptor {
                value_type: descriptor(FLOAT_FIELD).unwrap(),
                ..blank(AMOUNT, "Amount", no_variable())
            },
            PropertyDescriptor {
                element: Some(point(0.0, no_variable())),
                ..blank(
                    POINTS,
                    "Points",
                    GraphValue::List(GraphListValue {
                        element_type: descriptor(POINT).unwrap(),
                        values: Vec::new(),
                    }),
                )
            },
        ],
    ));
    schema
}

fn variables(session: &EditorSession) -> Vec<GraphVariable> {
    session
        .graphs()
        .graph_snapshot()
        .unwrap()
        .document
        .variables
}

fn added(session: &mut EditorSession, data_type: &str) -> VariableId {
    let before = variables(session).len();
    let (result, _) = session.graphs_mut().create_graph_variable(data_type);
    assert!(result.is_success(), "{}", result.message);
    let held = variables(session);
    assert_eq!(held.len(), before + 1);
    held.last().unwrap().id
}

fn setting(session: &EditorSession, setting: &str) -> Option<GraphValue> {
    session
        .graphs()
        .graph_snapshot()
        .unwrap()
        .document
        .settings
        .get(&key(setting))
        .cloned()
}

fn points(session: &EditorSession, owner: NodeId) -> Vec<GraphValue> {
    match node(session, owner).properties.get(&key(POINTS)) {
        Some(GraphValue::List(list)) => list.values.clone(),
        held => panic!("{held:?}"),
    }
}

fn element_field(element: &GraphValue, field: &str) -> GraphValue {
    match element {
        GraphValue::Map(map) => map.values[field].clone(),
        held => panic!("{held:?}"),
    }
}

#[test]
fn a_setting_commits_from_text_and_undoes_as_one_edit() {
    let (_temp, mut session) = created_from(document_schema());
    let id = session
        .graphs()
        .graph_snapshot()
        .unwrap()
        .document
        .id
        .to_string();
    assert!(session.graphs().graph_is_document(&id));
    assert!(
        !session
            .graphs()
            .graph_is_document(&NodeId::new().to_string())
    );
    assert_eq!(setting(&session, SPEED), None);

    let (result, _) = session
        .graphs_mut()
        .set_graph_setting_by_text(SPEED, None, "2.5");
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(setting(&session, SPEED), Some(GraphValue::F64(2.5)));
    let (invalid, _) = session
        .graphs_mut()
        .set_graph_setting_by_text(SPEED, None, "fast");
    assert!(!invalid.is_success());
    assert_eq!(setting(&session, SPEED), Some(GraphValue::F64(2.5)));
    assert!(session.undo().is_success());
    assert_eq!(setting(&session, SPEED), None);

    let (titled, _) = session
        .graphs_mut()
        .set_graph_setting_by_text(TITLE, None, "Walk");
    assert!(titled.is_success(), "{}", titled.message);
    assert_eq!(
        setting(&session, TITLE),
        Some(GraphValue::String("Walk".to_string()))
    );
    let (unset, _) = session
        .graphs_mut()
        .set_graph_setting_by_text(TITLE, None, "");
    assert!(unset.is_success(), "{}", unset.message);
    assert_eq!(setting(&session, TITLE), None);

    let (undeclared, _) = session
        .graphs_mut()
        .set_graph_setting_by_text(OWNER, None, "1");
    assert!(!undeclared.is_success());
}

#[test]
fn a_variable_is_created_renamed_and_given_a_default_one_edit_each() {
    let (_temp, mut session) = created_from(document_schema());
    let first = added(&mut session, FLOAT);
    let second = added(&mut session, FLOAT);
    let flag = added(&mut session, FLAG);
    let held = variables(&session);
    assert_eq!(held[0].name, "Float");
    assert_eq!(held[1].name, "Float 2");
    assert_eq!(held[2].name, "Flag");
    assert_eq!(held[0].scope, VariableScope::Input);
    assert_eq!(held[0].default_value, Some(GraphValue::F64(0.0)));
    assert_eq!(held[2].default_value, None);
    assert!(held[0].order < held[1].order && held[1].order < held[2].order);
    assert!(session.graphs().graph_has_variable(&first.to_string()));
    assert!(
        !session
            .graphs()
            .graph_has_variable(&NodeId::new().to_string())
    );

    let (refused, _) = session.graphs_mut().create_graph_variable(POINT);
    assert!(!refused.is_success());

    let (renamed, _) = session
        .graphs_mut()
        .rename_graph_variable(&first.to_string(), "  Speed ");
    assert!(renamed.is_success(), "{}", renamed.message);
    assert_eq!(variables(&session)[0].name, "Speed");
    let (nameless, _) = session
        .graphs_mut()
        .rename_graph_variable(&first.to_string(), "  ");
    assert!(!nameless.is_success());

    let (set, _) =
        session
            .graphs_mut()
            .set_graph_variable_default_by_text(&second.to_string(), None, "0.75");
    assert!(set.is_success(), "{}", set.message);
    assert_eq!(
        variables(&session)[1].default_value,
        Some(GraphValue::F64(0.75))
    );
    let (invalid, _) =
        session
            .graphs_mut()
            .set_graph_variable_default_by_text(&second.to_string(), None, "x");
    assert!(!invalid.is_success());
    let (no_default, _) =
        session
            .graphs_mut()
            .set_graph_variable_default_by_text(&flag.to_string(), None, "1");
    assert!(!no_default.is_success());

    assert!(session.undo().is_success());
    assert_eq!(
        variables(&session)[1].default_value,
        Some(GraphValue::F64(0.0))
    );
    assert!(session.undo().is_success());
    assert_eq!(variables(&session)[0].name, "Float");
    assert!(session.undo().is_success());
    assert_eq!(variables(&session).len(), 2);
}

#[test]
fn deleting_a_variable_leaves_what_named_it_naming_nothing_as_one_edit() {
    let (_temp, mut session) = created_from(document_schema());
    let gone = added(&mut session, FLOAT);
    let kept = added(&mut session, FLOAT);
    let owner = created_node(&mut session, OWNER).id;
    let owner_id = owner.to_string();

    let (named, _) =
        session
            .graphs_mut()
            .set_graph_node_property_by_text(&owner_id, AMOUNT, &gone.to_string());
    assert!(named.is_success(), "{}", named.message);
    let (watched, _) =
        session
            .graphs_mut()
            .set_graph_setting_by_text(WATCHED, None, &gone.to_string());
    assert!(watched.is_success(), "{}", watched.message);
    for _ in 0..2 {
        let (inserted, _) =
            session
                .graphs_mut()
                .edit_graph_node_list(&owner_id, POINTS, ComponentArrayOp::Insert);
        assert!(inserted.is_success(), "{}", inserted.message);
    }
    for (index, variable) in [(0, gone), (1, kept)] {
        let (set, _) = session.graphs_mut().set_graph_node_list_element_by_text(
            &owner_id,
            POINTS,
            index,
            &["amount"],
            None,
            &variable.to_string(),
        );
        assert!(set.is_success(), "{}", set.message);
    }

    let (deleted, _) = session
        .graphs_mut()
        .delete_graph_variable(&gone.to_string());
    assert!(deleted.is_success(), "{}", deleted.message);
    assert_eq!(variables(&session).len(), 1);
    assert_eq!(
        node(&session, owner).properties[&key(AMOUNT)],
        no_variable()
    );
    assert_eq!(setting(&session, WATCHED), Some(no_variable()));
    let held = points(&session, owner);
    assert_eq!(element_field(&held[0], "amount"), no_variable());
    assert_eq!(
        element_field(&held[1], "amount"),
        GraphValue::Variable(kept)
    );
    let core = session
        .graphs()
        .graph_snapshot()
        .unwrap()
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == "graph.missing_variable_reference")
        .count();
    assert_eq!(core, 0);

    assert!(session.undo().is_success());
    assert_eq!(variables(&session).len(), 2);
    assert_eq!(
        node(&session, owner).properties[&key(AMOUNT)],
        GraphValue::Variable(gone)
    );
    assert_eq!(setting(&session, WATCHED), Some(GraphValue::Variable(gone)));
    assert_eq!(
        element_field(&points(&session, owner)[0], "amount"),
        GraphValue::Variable(gone)
    );
}

#[test]
fn a_field_offers_nothing_and_the_variables_of_its_type() {
    let (_temp, mut session) = created_from(document_schema());
    let float = added(&mut session, FLOAT);
    let flag = added(&mut session, FLAG);
    let owner = created_node(&mut session, OWNER).id;
    let owner_id = owner.to_string();

    let values = |options: Vec<crate::graph_authoring::GraphEnumOption>| {
        options
            .into_iter()
            .map(|option| (option.value, option.label, option.selected))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        values(
            session
                .graphs()
                .graph_node_property_options(&owner_id, AMOUNT)
        ),
        [
            (String::new(), "None".to_string(), true),
            (float.to_string(), "Float".to_string(), false),
        ]
    );

    let (named, _) =
        session
            .graphs_mut()
            .set_graph_node_property_by_text(&owner_id, AMOUNT, &flag.to_string());
    assert!(named.is_success(), "{}", named.message);
    assert_eq!(
        values(
            session
                .graphs()
                .graph_node_property_options(&owner_id, AMOUNT)
        ),
        [
            (String::new(), "None".to_string(), false),
            (float.to_string(), "Float".to_string(), false),
            (flag.to_string(), "Flag".to_string(), true),
        ],
        "a field keeps offering the variable it names, whatever its type"
    );
    let (cleared, _) = session
        .graphs_mut()
        .set_graph_node_property_by_text(&owner_id, AMOUNT, "");
    assert!(cleared.is_success(), "{}", cleared.message);
    assert_eq!(node(&session, owner).properties.get(&key(AMOUNT)), None);
}

#[test]
fn a_list_element_field_commits_by_its_path_and_a_placed_element_is_one_edit() {
    let (_temp, mut session) = created_from(document_schema());
    let float = added(&mut session, FLOAT);
    let owner = created_node(&mut session, OWNER).id;
    let owner_id = owner.to_string();

    let (placed, _) = session
        .graphs_mut()
        .add_graph_node_list_element_with(&owner_id, POINTS, "at", "0.25");
    assert!(placed.is_success(), "{}", placed.message);
    assert_eq!(
        points(&session, owner),
        [point(0.25, no_variable())],
        "the element starts as declared with the one field placed"
    );
    assert!(session.undo().is_success());
    assert!(
        !session
            .graphs()
            .graph_snapshot()
            .unwrap()
            .document
            .node(owner)
            .unwrap()
            .properties
            .contains_key(&key(POINTS))
    );

    let (refused, _) = session.graphs_mut().add_graph_node_list_element_with(
        &owner_id,
        POINTS,
        "elsewhere",
        "0.25",
    );
    assert!(!refused.is_success());

    let (placed, _) = session
        .graphs_mut()
        .add_graph_node_list_element_with(&owner_id, POINTS, "at", "0.5");
    assert!(placed.is_success(), "{}", placed.message);
    let (moved, _) = session.graphs_mut().set_graph_node_list_element_by_text(
        &owner_id,
        POINTS,
        0,
        &["at"],
        None,
        "0.75",
    );
    assert!(moved.is_success(), "{}", moved.message);
    assert_eq!(points(&session, owner), [point(0.75, no_variable())]);
    let (invalid, _) = session.graphs_mut().set_graph_node_list_element_by_text(
        &owner_id,
        POINTS,
        0,
        &["at"],
        None,
        "far",
    );
    assert!(!invalid.is_success());
    let (nothing, _) = session.graphs_mut().set_graph_node_list_element_by_text(
        &owner_id,
        POINTS,
        0,
        &["elsewhere"],
        None,
        "1",
    );
    assert!(!nothing.is_success());

    let options = session
        .graphs()
        .graph_list_element_options(&owner_id, POINTS, 0, &["amount"]);
    assert_eq!(options.len(), 2, "{options:?}");
    assert!(options[0].selected && options[0].value.is_empty());
    assert_eq!(options[1].value, float.to_string());
    assert!(
        session
            .graphs()
            .graph_list_element_options(&owner_id, POINTS, 0, &["at"])
            .is_empty()
    );
    assert!(
        session
            .graphs()
            .graph_list_element_options(&owner_id, POINTS, 5, &["amount"])
            .is_empty()
    );

    let (chosen, _) = session.graphs_mut().set_graph_node_list_element_by_text(
        &owner_id,
        POINTS,
        0,
        &["amount"],
        None,
        &float.to_string(),
    );
    assert!(chosen.is_success(), "{}", chosen.message);
    assert_eq!(
        points(&session, owner),
        [point(0.75, GraphValue::Variable(float))]
    );
    let (none, _) = session.graphs_mut().set_graph_node_list_element_by_text(
        &owner_id,
        POINTS,
        0,
        &["amount"],
        None,
        "",
    );
    assert!(none.is_success(), "{}", none.message);
    assert_eq!(points(&session, owner), [point(0.75, no_variable())]);
}
