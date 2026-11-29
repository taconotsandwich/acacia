//! Properties with no default and no choices. Each field edits from the blank its
//! schema declares, which stays out of the document until the author commits.

use crate::session::GraphEditing;
use acacia_core::AssetId;
use acacia_graph::{
    GraphAssetValue, GraphCommand, GraphListValue, GraphSchema, GraphValue, GraphVariable,
    PropertyDescriptor, VariableId, VariableScope,
};

use super::empty_domain::{created_from, key, missing, node, property, schema};
use super::schemas::{created_node, kind};
use super::*;
use acacia_editor::state::ComponentArrayOp;

const HOLDER: &str = "test.editor.authored.node.holder";
const CLIP: &str = "test.editor.authored.property.clip";
const MASK: &str = "test.editor.authored.property.mask";
const SPEED: &str = "test.editor.authored.property.speed";
const SLOT: &str = "test.editor.authored.property.slot";
const BONE: &str = "test.editor.authored.property.bone";
const STEPS: &str = "test.editor.authored.property.steps";
const CLIP_TYPE: &str = "test.editor.authored.type.clip";
const STEP_TYPE: &str = "test.editor.authored.type.step";

fn asset(id: AssetId, expected: Option<&str>) -> GraphValue {
    GraphValue::Asset(GraphAssetValue {
        asset: id,
        expected: expected.map(|key| descriptor(key).unwrap()),
    })
}

fn steps(values: &[&str]) -> GraphValue {
    GraphValue::List(GraphListValue {
        element_type: descriptor(STEP_TYPE).unwrap(),
        values: values
            .iter()
            .map(|value| GraphValue::String(value.to_string()))
            .collect(),
    })
}

fn blank(key: &str, label: &str, required: bool, value: GraphValue) -> PropertyDescriptor {
    PropertyDescriptor {
        required,
        blank: Some(value),
        ..property(key, label, None, Vec::new())
    }
}

fn holder_schema() -> GraphSchema {
    let mut schema = schema();
    schema.nodes.push(kind(
        HOLDER,
        "Holder",
        Vec::new(),
        vec![
            blank(CLIP, "Clip", true, asset(AssetId::NIL, Some(CLIP_TYPE))),
            blank(MASK, "Mask", false, asset(AssetId::NIL, None)),
            blank(SPEED, "Speed", true, GraphValue::Variable(VariableId::NIL)),
            blank(SLOT, "Slot", true, GraphValue::String(String::new())),
            blank(BONE, "Bone", true, GraphValue::U64(0)),
            PropertyDescriptor {
                element: Some(GraphValue::String("step".to_string())),
                ..blank(STEPS, "Steps", true, steps(&[]))
            },
        ],
    ));
    schema
}

/// A new graph holding one node that holds nothing.
fn authored(schema: GraphSchema) -> (tempfile::TempDir, EditorSession, NodeId) {
    let (temp, mut session) = created_from(schema);
    let holder = created_node(&mut session, HOLDER);
    assert!(holder.properties.is_empty(), "{:?}", holder.properties);
    (temp, session, holder.id)
}

/// The project as its next launch opens it.
fn reopened(session: EditorSession, temp: &tempfile::TempDir) -> EditorSession {
    crate::initialize_editor_registry();
    let selected = session.snapshot().selected_asset_id.clone();
    drop(session);
    let (mut session, _) = EditorSession::open_project(temp.path().join("sample-project")).unwrap();
    session
        .graphs_mut()
        .replace_graph_schemas(vec![holder_schema()], None);
    assert!(session.select_asset(&selected).is_success());
    session
}

fn source(session: &EditorSession, temp: &tempfile::TempDir) -> String {
    let path = session.graphs().graph_snapshot().unwrap().source_path;
    std::fs::read_to_string(temp.path().join("sample-project").join(path)).unwrap()
}

fn held(session: &EditorSession, id: NodeId, property: &str) -> Option<GraphValue> {
    node(session, id).properties.get(&key(property)).cloned()
}

fn set(session: &mut EditorSession, id: NodeId, property: &str, text: &str) -> EditorCommandResult {
    session
        .graphs_mut()
        .set_graph_node_property_by_text(&id.to_string(), property, text)
        .0
}

fn is_missing(session: &EditorSession, id: NodeId, property: &str) -> bool {
    missing(session, id).iter().any(|key| key == property)
}

#[test]
fn a_graph_nothing_was_edited_in_keeps_its_bytes() {
    let (temp, mut session, id) = authored(holder_schema());
    let created = source(&session, &temp);
    for property in [CLIP, MASK, SPEED, SLOT, BONE] {
        let result = set(&mut session, id, property, "");
        assert_eq!(result.status, EditorCommandStatus::NoOp, "{property}");
    }
    assert_eq!(source(&session, &temp), created);

    let session = reopened(session, &temp);
    assert_eq!(source(&session, &temp), created);
    assert!(node(&session, id).properties.is_empty());
    assert_eq!(missing(&session, id), [CLIP, SPEED, SLOT, BONE, STEPS]);
}

#[test]
fn a_required_asset_without_a_default_picks_and_clears_with_one_undo_each() {
    let (temp, mut session, id) = authored(holder_schema());
    let before = source(&session, &temp);
    let clip = AssetId::new();
    let picked = asset(clip, Some(CLIP_TYPE));

    let result = set(&mut session, id, CLIP, &clip.to_string());
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(held(&session, id, CLIP).as_ref(), Some(&picked));
    assert!(!is_missing(&session, id, CLIP));

    assert!(session.undo().is_success());
    assert_eq!(source(&session, &temp), before);
    assert_eq!(held(&session, id, CLIP), None);
    assert!(is_missing(&session, id, CLIP));

    assert!(set(&mut session, id, CLIP, &clip.to_string()).is_success());
    let with_clip = source(&session, &temp);
    let mut session = reopened(session, &temp);
    assert_eq!(held(&session, id, CLIP).as_ref(), Some(&picked));

    let result = set(&mut session, id, CLIP, "");
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(held(&session, id, CLIP), None);
    assert!(is_missing(&session, id, CLIP));
    assert!(!source(&session, &temp).contains(CLIP));

    assert!(session.undo().is_success());
    assert_eq!(source(&session, &temp), with_clip);
    assert!(!is_missing(&session, id, CLIP));

    assert!(set(&mut session, id, CLIP, "").is_success());
    let session = reopened(session, &temp);
    assert_eq!(held(&session, id, CLIP), None);
    assert!(is_missing(&session, id, CLIP));
}

#[test]
fn a_required_string_without_a_default_edits_and_empties_back_to_unset() {
    let (temp, mut session, id) = authored(holder_schema());
    let before = source(&session, &temp);
    let text = GraphValue::String("Upper Body".to_string());

    let result = set(&mut session, id, SLOT, "Upper Body");
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(held(&session, id, SLOT).as_ref(), Some(&text));
    assert!(!is_missing(&session, id, SLOT));

    assert!(session.undo().is_success());
    assert_eq!(source(&session, &temp), before);
    assert!(is_missing(&session, id, SLOT));

    assert!(set(&mut session, id, SLOT, "Upper Body").is_success());
    let mut session = reopened(session, &temp);
    assert_eq!(held(&session, id, SLOT).as_ref(), Some(&text));

    assert!(set(&mut session, id, SLOT, "  ").is_success());
    assert_eq!(held(&session, id, SLOT), None);
    assert!(is_missing(&session, id, SLOT));
    assert!(!source(&session, &temp).contains(SLOT));
}

#[test]
fn a_value_equal_to_its_blank_is_still_a_value_the_author_typed() {
    let (temp, mut session, id) = authored(holder_schema());
    let before = source(&session, &temp);
    let result = set(&mut session, id, BONE, "x");
    assert!(!result.is_success());
    assert_eq!(source(&session, &temp), before);

    assert!(set(&mut session, id, BONE, "0").is_success());
    assert_eq!(held(&session, id, BONE), Some(GraphValue::U64(0)));
    assert!(!is_missing(&session, id, BONE));

    assert!(set(&mut session, id, BONE, "").is_success());
    assert_eq!(held(&session, id, BONE), None);
    assert!(is_missing(&session, id, BONE));
}

#[test]
fn an_empty_list_gets_its_first_element_from_its_schema_and_each_later_one_too() {
    let (temp, mut session, id) = authored(holder_schema());
    let before = source(&session, &temp);
    let target = id.to_string();

    let (result, _) =
        session
            .graphs_mut()
            .edit_graph_node_list(&target, STEPS, ComponentArrayOp::Insert);
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(held(&session, id, STEPS), Some(steps(&["step"])));
    assert!(!is_missing(&session, id, STEPS));

    assert!(session.undo().is_success());
    assert_eq!(source(&session, &temp), before);
    assert_eq!(held(&session, id, STEPS), None);
    assert!(is_missing(&session, id, STEPS));

    assert!(
        session
            .graphs_mut()
            .edit_graph_node_list(&target, STEPS, ComponentArrayOp::Insert)
            .0
            .is_success()
    );
    let (result, _) = session.graphs_mut().set_graph_node_list_element_by_text(
        &target,
        STEPS,
        0,
        &[],
        None,
        "walk",
    );
    assert!(result.is_success(), "{}", result.message);
    let (result, _) =
        session
            .graphs_mut()
            .edit_graph_node_list(&target, STEPS, ComponentArrayOp::Insert);
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(held(&session, id, STEPS), Some(steps(&["walk", "step"])));

    let session = reopened(session, &temp);
    assert_eq!(held(&session, id, STEPS), Some(steps(&["walk", "step"])));
}

#[test]
fn clearing_an_optional_reference_returns_it_to_unset() {
    let (temp, mut session, id) = authored(holder_schema());
    let before = source(&session, &temp);
    let mask = AssetId::new();

    assert!(set(&mut session, id, MASK, &mask.to_string()).is_success());
    assert_eq!(held(&session, id, MASK), Some(asset(mask, None)));
    let with_mask = source(&session, &temp);

    let result = set(&mut session, id, MASK, "");
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(held(&session, id, MASK), None);
    assert!(!source(&session, &temp).contains(MASK));
    assert!(!is_missing(&session, id, MASK));

    assert!(session.undo().is_success());
    assert_eq!(source(&session, &temp), with_mask);
    assert!(session.undo().is_success());
    assert_eq!(source(&session, &temp), before);
}

#[test]
fn clearing_a_reference_with_a_default_returns_it_to_that_default() {
    let default = asset(AssetId::new(), None);
    let mut schema = holder_schema();
    schema.nodes.last_mut().unwrap().properties = vec![PropertyDescriptor {
        required: false,
        ..property(MASK, "Mask", Some(default.clone()), Vec::new())
    }];
    let (temp, mut session) = created_from(schema);
    let id = created_node(&mut session, HOLDER).id;
    assert_eq!(held(&session, id, MASK).as_ref(), Some(&default));
    let before = source(&session, &temp);

    let result = set(&mut session, id, MASK, "");
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(held(&session, id, MASK), None);
    assert_ne!(source(&session, &temp), before);

    assert!(session.undo().is_success());
    assert_eq!(source(&session, &temp), before);
}

#[test]
fn a_required_reference_naming_nothing_is_diagnosed_until_it_names_something() {
    let (temp, mut session, id) = authored(holder_schema());
    let nil = asset(AssetId::NIL, Some(CLIP_TYPE));
    let clip = AssetId::new();

    let (result, _) =
        session
            .graphs_mut()
            .set_graph_node_property(id, key(CLIP), Some(nil.clone()));
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(held(&session, id, CLIP).as_ref(), Some(&nil));
    assert!(is_missing(&session, id, CLIP));

    assert!(set(&mut session, id, CLIP, &clip.to_string()).is_success());
    assert!(!is_missing(&session, id, CLIP));

    let (result, _) =
        session
            .graphs_mut()
            .set_graph_node_property(id, key(CLIP), Some(nil.clone()));
    assert!(result.is_success(), "{}", result.message);
    let (result, _) = session.graphs_mut().set_graph_node_property(
        id,
        key(MASK),
        Some(asset(AssetId::NIL, None)),
    );
    assert!(result.is_success(), "{}", result.message);
    let session = reopened(session, &temp);
    assert_eq!(held(&session, id, CLIP), Some(nil));
    assert!(is_missing(&session, id, CLIP));
    assert!(!is_missing(&session, id, MASK));
}

#[test]
fn a_required_variable_without_a_default_takes_one_the_graph_declares_and_clears() {
    let (_temp, mut session, id) = authored(holder_schema());
    let variable = GraphVariable {
        id: VariableId::new(),
        name: "Speed".to_string(),
        data_type: descriptor(STEP_TYPE).unwrap(),
        scope: VariableScope::Local,
        default_value: None,
        order: 0,
        extensions: Default::default(),
    };
    let speed = variable.id;
    let (result, _) = session.graphs_mut().apply_graph_commands(
        "Create variable",
        vec![GraphCommand::CreateVariable { variable }],
    );
    assert!(result.is_success(), "{}", result.message);

    assert!(!set(&mut session, id, SPEED, &VariableId::new().to_string()).is_success());
    assert!(is_missing(&session, id, SPEED));

    assert!(set(&mut session, id, SPEED, &speed.to_string()).is_success());
    assert_eq!(held(&session, id, SPEED), Some(GraphValue::Variable(speed)));
    assert!(!is_missing(&session, id, SPEED));

    assert!(set(&mut session, id, SPEED, "").is_success());
    assert_eq!(held(&session, id, SPEED), None);
    assert!(is_missing(&session, id, SPEED));

    assert!(session.undo().is_success());
    assert_eq!(held(&session, id, SPEED), Some(GraphValue::Variable(speed)));
}
