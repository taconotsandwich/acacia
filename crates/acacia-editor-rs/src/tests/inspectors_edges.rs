use crate::native::{HostRequest, PresentationOperation};
use crate::{ComponentEditor, Document, EditorPluginSession, InspectorGui, Value, component_editor, json};
use std::cell::{Cell, RefCell};

thread_local! {
    static KEPT: RefCell<Option<InspectorGui<Retiring>>> = const { RefCell::new(None) };
    static DOCUMENT: RefCell<Option<Document>> = const { RefCell::new(None) };
    static DROPS: Cell<usize> = const { Cell::new(0) };
}
struct DropAction(InspectorGui<Retiring>);
impl Drop for DropAction {
    fn drop(&mut self) {
        assert!(self.0.on_action("resurrect", |_, _, _| Ok(())).is_err());
        DROPS.with(|drops| drops.set(drops.get() + 1));
    }
}
#[derive(Default)]
struct Retiring;
#[component_editor("tests.retiring")]
impl ComponentEditor for Retiring {
    fn create_inspector_gui(&self, gui: &InspectorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        gui.load("editor/Retiring.html")?;
        let action = DropAction(gui.clone());
        gui.on_action("apply", move |_, _, _| {
            let _ = &action;
            Ok(())
        })?;
        KEPT.with(|kept| *kept.borrow_mut() = Some(gui.clone()));
        Ok(())
    }
    fn on_disable(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Err("fixture disable failed".into())
    }
}
#[crate::menu_item("Tests/Inspector Presentation")]
fn remember_presentation() {
    KEPT.with(|kept| {
        DOCUMENT.with(|held| *held.borrow_mut() = Some(kept.borrow().as_ref().unwrap().document().unwrap().unwrap()))
    });
}
#[crate::menu_item("Tests/Inspector Remounted")]
fn remounted_presentation() {
    DOCUMENT.with(|held| {
        assert!(matches!(
            held.borrow().as_ref().unwrap().is_mounted(),
            Err(crate::EditorDomError::Remounted)
        ))
    });
}
#[crate::menu_item("Tests/Inspector Retired")]
fn retired_gui() {
    KEPT.with(|kept| {
        assert!(matches!(
            kept.borrow().as_ref().unwrap().request_repaint(),
            Err(crate::EditorGuiError::SurfaceRetired)
        ))
    });
}
#[test]
fn retiring_an_inspector_drops_actions_after_disable_failure_and_rejects_old_canvases() {
    let session = EditorPluginSession::with_transport(|request| match request {
        HostRequest::ClaimToken => Ok(json!(10)),
        HostRequest::Presentation {
            operation: PresentationOperation::TakeEvents,
            ..
        } => Ok(json!([])),
        _ => panic!("a stale inspector presentation reached the host"),
    });
    let section = json!({"id":"section", "node":"node", "nodes":["node"], "componentType":"tests.retiring"});
    session.call("inspectorShow", &json!([section])).unwrap();
    session.call("inspectorPresent", &json!({"section":1})).unwrap();
    assert_eq!(
        session
            .call(
                "guiOwns",
                &json!({"owner":{"kind":"inspector","section":"section"},"instance":10,"canvas":1})
            )
            .unwrap(),
        true
    );
    session
        .call("command", &json!("menu:Tests/Inspector Presentation"))
        .unwrap();
    session.call("inspectorPresent", &json!({"section":2})).unwrap();
    session
        .call("command", &json!("menu:Tests/Inspector Remounted"))
        .unwrap();
    session.call("inspectorShow", &json!([])).unwrap();
    assert_eq!(DROPS.with(Cell::get), 1);
    session.call("command", &json!("menu:Tests/Inspector Retired")).unwrap();
    assert_eq!(
        session.call("inspectorFailures", &Value::Null).unwrap(),
        json!(["fixture disable failed"])
    );
    assert_eq!(
        session
            .call(
                "guiOwns",
                &json!({"owner":{"kind":"inspector","section":"section"},"instance":10,"canvas":2})
            )
            .unwrap(),
        false
    );
    assert!(session.shutdown().is_empty());
    KEPT.with(|kept| kept.borrow_mut().take());
    DOCUMENT.with(|held| held.borrow_mut().take());
}

#[test]
fn property_value_as_id_distinguishes_id_from_other_variants() {
    use crate::PropertyValue;
    assert_eq!(PropertyValue::Null.as_id(), None);
    assert_eq!(PropertyValue::int(7).as_id(), None);
    assert_eq!(PropertyValue::id(42).as_id(), Some(42));
    assert_eq!(PropertyValue::Null.as_items(), None);
    assert_eq!(
        PropertyValue::Array {
            items: vec![PropertyValue::int(5)]
        }
        .as_items(),
        Some([PropertyValue::int(5)].as_slice())
    );
}

#[test]
fn property_value_uint_and_reference_round_trip_wire_shape() {
    use crate::PropertyValue;
    let unsigned = PropertyValue::uint(u64::MAX);
    assert_eq!(unsigned.as_uint(), Some(u64::MAX));
    assert_eq!(PropertyValue::int(7).as_uint(), None);
    let unsigned_json = serde_json::to_value(&unsigned).unwrap();
    assert_eq!(unsigned_json, crate::json!({"kind": "UInt", "uintValue": u64::MAX}));
    assert_eq!(
        serde_json::from_value::<PropertyValue>(unsigned_json).unwrap(),
        unsigned
    );

    let reference = PropertyValue::reference(Some(42), Some("Game.ITarget".to_string()));
    assert_eq!(reference.type_name(), Some("Game.ITarget"));
    let ref_json = serde_json::to_value(&reference).unwrap();
    assert_eq!(
        ref_json,
        crate::json!({
            "kind": "Reference",
            "referenceId": 0,
            "concreteTypeId": 42,
            "typeName": "Game.ITarget",
        })
    );
    assert_eq!(serde_json::from_value::<PropertyValue>(ref_json).unwrap(), reference);
}
