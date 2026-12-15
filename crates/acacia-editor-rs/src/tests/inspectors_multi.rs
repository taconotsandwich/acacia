//! Component editors and field drawers that opt in to editing several
//! selected nodes at once, and the defaults of those that do not.

use crate::{
    ComponentEditor, EditorContext, EditorGui, EditorPluginSession, FieldDrawer, FieldHandle, InspectorGui,
    LinkedEditorSession, LinkedEditors, PropertyValue, Value, json,
};
use acacia_script_manifest::editor::{
    ComponentEditorDeclaration, DeclarationLevel, FieldDrawerDeclaration, ManagedEditorDeclarations,
};
use std::{cell::RefCell, collections::BTreeSet, rc::Rc};

const SHARED: &str = "tests.shared";
const SHARED_ATTRIBUTE: &str = "script://Tests/SharedAttribute";
const GET_VALUE: &str = "Acacia.Editor.Inspection.Inspector.GetValue";

fn heard(value: Value) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    EditorContext::current()?.invoke("inspector.multi", value)?;
    Ok(())
}

#[derive(Default)]
struct Shared;
#[crate::component_editor("tests.shared")]
impl ComponentEditor for Shared {
    fn supports_multi_edit(&self) -> bool {
        true
    }
    fn on_enable(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        heard(json!("enable"))
    }
    fn on_disable(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        heard(json!("disable"))
    }
    fn create_inspector_gui(&self, gui: &InspectorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        heard(json!(["gui", gui.node(), gui.nodes()]))
    }
}

#[derive(Default)]
struct SharedDrawer;
#[crate::custom_field_drawer("script://Tests/SharedAttribute")]
impl FieldDrawer for SharedDrawer {
    fn supports_multi_edit(&self) -> bool {
        true
    }
    fn create_field_gui(
        &mut self,
        _: &EditorGui<Self>,
        field: &FieldHandle,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        heard(json!([
            "drawer",
            field.node(),
            field.nodes(),
            field.has_multiple_values()?
        ]))?;
        field.set_value(PropertyValue::int(4))?;
        Ok(())
    }
}

/// A session whose host records every request it gets and answers GetValue
/// from `values`, by node.
fn session(values: Value) -> (EditorPluginSession, Rc<RefCell<Vec<Value>>>) {
    let calls = Rc::new(RefCell::new(vec![]));
    let heard = calls.clone();
    let session = EditorPluginSession::new(move |api, arguments| {
        heard.borrow_mut().push(json!([api, arguments]));
        if api == GET_VALUE {
            return Ok(values[arguments["node"].as_str().unwrap()].clone());
        }
        Ok(Value::Null)
    });
    (session, calls)
}

fn reads(calls: &[Value]) -> Vec<&str> {
    calls
        .iter()
        .filter(|call| call[0] == GET_VALUE)
        .map(|call| call[1]["node"].as_str().unwrap())
        .collect()
}

fn heard_values(calls: &[Value]) -> Vec<Value> {
    calls
        .iter()
        .filter(|call| call[0] == "inspector.multi")
        .map(|call| call[1].clone())
        .collect()
}

fn int(value: i64) -> Value {
    serde_json::to_value(PropertyValue::int(value)).unwrap()
}

#[test]
fn editors_and_drawers_leave_multi_edit_off_unless_they_opt_in() {
    #[derive(Default)]
    struct Plain;
    impl ComponentEditor for Plain {}
    impl FieldDrawer for Plain {}
    assert!(!ComponentEditor::supports_multi_edit(&Plain));
    assert!(!FieldDrawer::supports_multi_edit(&Plain));

    let image: Value = serde_json::from_str(&crate::declarations().unwrap()).unwrap();
    let linked = LinkedEditorSession::default()
        .declarations(&BTreeSet::from(["acacia_editor_rs".to_owned()]))
        .unwrap();
    for document in [image, linked] {
        let opt_in = |kind: &str, key: &str, target: &str| {
            let entries = document[kind].as_array().unwrap();
            let entry = entries.iter().find(|entry| entry[key] == target);
            entry.unwrap_or_else(|| panic!("{target} in {entries:?}"))["supportsMultiEdit"].clone()
        };
        assert_eq!(opt_in("componentEditors", "componentType", SHARED), true);
        assert_eq!(opt_in("componentEditors", "componentType", "tests.counter"), false);
        assert_eq!(opt_in("fieldDrawers", "attribute", SHARED_ATTRIBUTE), true);
        assert_eq!(
            opt_in("fieldDrawers", "attribute", "script://Tests/RangeAttribute"),
            false
        );
    }
}

#[test]
fn an_opt_in_reaches_only_the_declaration_of_its_own_target_and_type() {
    let image: ManagedEditorDeclarations = serde_json::from_str(&crate::declarations().unwrap()).unwrap();
    let editor_type = |target: &str| {
        let entry = image
            .component_editors
            .iter()
            .find(|entry| entry.component_type == target);
        entry.unwrap().editor_type.clone()
    };
    let drawer_type = |target: &str| {
        let entry = image.field_drawers.iter().find(|entry| entry.attribute == target);
        entry.unwrap().drawer_type.clone()
    };
    let editor = |component_type: &str, editor_type: String| ComponentEditorDeclaration {
        component_type: component_type.into(),
        editor_type,
        level: DeclarationLevel::Package,
        supports_multi_edit: false,
    };
    let drawer = |attribute: &str, drawer_type: String| FieldDrawerDeclaration {
        attribute: attribute.into(),
        drawer_type,
        level: DeclarationLevel::Package,
        supports_multi_edit: false,
    };
    let mut document = ManagedEditorDeclarations {
        component_editors: vec![
            editor(SHARED, editor_type(SHARED)),
            editor(SHARED, editor_type("tests.counter")),
            editor("tests.counter", editor_type(SHARED)),
        ],
        field_drawers: vec![
            drawer(SHARED_ATTRIBUTE, drawer_type(SHARED_ATTRIBUTE)),
            drawer(SHARED_ATTRIBUTE, drawer_type("script://Tests/RangeAttribute")),
            drawer("script://Tests/RangeAttribute", drawer_type(SHARED_ATTRIBUTE)),
        ],
        ..ManagedEditorDeclarations::default()
    };
    crate::inspectors::apply_multi_edit_declarations(&mut document, |_| true).unwrap();
    let editors: Vec<_> = document
        .component_editors
        .iter()
        .map(|entry| entry.supports_multi_edit)
        .collect();
    let drawers: Vec<_> = document
        .field_drawers
        .iter()
        .map(|entry| entry.supports_multi_edit)
        .collect();
    assert_eq!(editors, [true, false, false]);
    assert_eq!(drawers, [true, false, false]);
}

#[test]
fn an_opted_in_component_gui_sees_every_node_and_rebuilds_for_another_set() {
    let (session, calls) = session(Value::Null);
    let section = |nodes: &[&str]| json!([{"id": "shared", "node": nodes[0], "nodes": nodes, "componentType": SHARED}]);
    session.call("inspectorShow", &section(&["a", "b"])).unwrap();
    session.call("inspectorShow", &section(&["a", "b"])).unwrap();
    assert_eq!(
        heard_values(&calls.borrow()),
        [json!("enable"), json!(["gui", "a", ["a", "b"]])]
    );

    session.call("inspectorShow", &section(&["a", "c"])).unwrap();
    assert_eq!(
        heard_values(&calls.borrow())[2..],
        [json!("disable"), json!("enable"), json!(["gui", "a", ["a", "c"]])]
    );
    assert!(session.shutdown().is_empty());
    assert_eq!(heard_values(&calls.borrow()).last(), Some(&json!("disable")));
}

#[test]
fn a_section_must_list_its_own_node_first() {
    let (session, calls) = session(Value::Null);
    let error = session
        .call(
            "inspectorShow",
            &json!([{"id": "shared", "node": "a", "nodes": ["b", "a"], "componentType": SHARED}]),
        )
        .unwrap_err();
    assert!(
        matches!(error, crate::EditorSessionError::InspectorInvalidSection { ref id } if id == "shared"),
        "{error}"
    );
    assert!(calls.borrow().is_empty());
    let error = session
        .call(
            "inspectorShow",
            &json!([{"id": "shared", "node": "a", "nodes": [], "componentType": SHARED}]),
        )
        .unwrap_err();
    assert!(
        matches!(error, crate::EditorSessionError::InspectorInvalidSection { ref id } if id == "shared"),
        "{error}"
    );
}

#[test]
fn an_opted_in_field_drawer_reads_mixed_values_and_writes_every_node() {
    let drawn = |nodes: &[&str], values: Value| {
        let (session, calls) = session(values);
        let field = json!({"path": "Count", "label": "Count", "attribute": SHARED_ATTRIBUTE, "arguments": {}});
        let mut section = json!({"id": "drawn", "node": nodes[0], "nodes": nodes, "componentType": SHARED});
        section["field"] = field;
        session.call("inspectorShow", &json!([section])).unwrap();
        assert_eq!(session.call("inspectorFailures", &Value::Null).unwrap(), json!([]));
        let calls = calls.borrow().clone();
        (heard_values(&calls), calls)
    };

    let (heard, calls) = drawn(&["a", "b"], json!({"a": int(1), "b": int(2)}));
    assert_eq!(heard, [json!(["drawer", "a", ["a", "b"], true])]);
    assert_eq!(reads(&calls), ["a", "b"]);
    let write = json!({"nodes": ["a", "b"], "componentType": SHARED, "path": "Count", "value": int(4)});
    assert_eq!(
        calls.last(),
        Some(&json!(["Acacia.Editor.Inspection.Inspector.SetValue", write]))
    );

    let (heard, calls) = drawn(&["a", "b", "c"], json!({"a": int(3), "b": int(3), "c": int(3)}));
    assert_eq!(heard, [json!(["drawer", "a", ["a", "b", "c"], false])]);
    assert_eq!(reads(&calls), ["a", "b", "c"]);
    let (heard, _) = drawn(&["a", "b", "c"], json!({"a": int(3), "b": int(3), "c": int(5)}));
    assert_eq!(heard, [json!(["drawer", "a", ["a", "b", "c"], true])]);

    let (heard, calls) = drawn(&["a"], json!({"a": int(1)}));
    assert_eq!(heard, [json!(["drawer", "a", ["a"], false])]);
    assert!(reads(&calls).is_empty());
    let write = json!({"nodes": ["a"], "componentType": SHARED, "path": "Count", "value": int(4)});
    assert_eq!(
        calls.last(),
        Some(&json!(["Acacia.Editor.Inspection.Inspector.SetValue", write]))
    );
}
