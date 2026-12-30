use crate::{
    ComponentEditor, EditorContext, EditorGui, FieldDrawer, FieldHandle, InspectorGui, InspectorTarget,
    ValidationResult, Value,
};
use crate::{EditorPluginSession, json};
use acacia_core::Aabb3D;
use glam::Vec3;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[test]
fn an_empty_inspector_has_no_live_sections() {
    let session = EditorPluginSession::new(|_, _| Ok(json!(null)));
    assert_eq!(session.call("inspectorShow", &json!([])).unwrap(), json!([]));
}

#[derive(Default)]
struct Counter {
    enables: Cell<u32>,
}
fn heard(value: Value) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    EditorContext::current()?.invoke("inspector.test", value)?;
    Ok(())
}
#[crate::component_editor("tests.counter")]
impl ComponentEditor for Counter {
    fn on_enable(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.enables.set(self.enables.get() + 1);
        heard(json!(["enable", self.enables.get()]))
    }
    fn on_disable(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        heard(json!(["disable", self.enables.get()]))
    }
    fn create_inspector_gui(&self, gui: &InspectorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if gui.node() == "before" {
            gui.add_default_fields()?;
        }
        gui.load("editor/Counter.html")?;
        if gui.node() != "before" {
            gui.add_default_fields()?;
        }
        assert!(gui.add_default_fields().is_err());
        heard(json!(["gui", gui.node()]))
    }
    fn on_added(&self, target: &mut InspectorTarget) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        target.set("Count", 5)?;
        Ok(())
    }
    fn validate(
        &self,
        target: &InspectorTarget,
        _: &str,
    ) -> Result<ValidationResult, Box<dyn std::error::Error + Send + Sync>> {
        let count: i64 = target.get("Count")?;
        Ok(if count < 0 {
            ValidationResult::refuse("negative", None)
        } else if count > 10 {
            ValidationResult::refuse(
                "capped",
                Some(Box::new(|target| {
                    target.set("Count", 10)?;
                    Ok(())
                })),
            )
        } else {
            ValidationResult::Ok
        })
    }
    fn on_changed(
        &self,
        target: &mut InspectorTarget,
        _: &str,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        target.set("Doubled", target.get::<i64>("Count")? * 2)?;
        Ok(())
    }
    fn frame_bounds(
        &self,
        target: &InspectorTarget,
    ) -> Result<Option<Aabb3D>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Some(Aabb3D::from_center_half_extents(
            Vec3::new(0.0, target.get::<f32>("Count")?, 0.0),
            Vec3::ONE,
        )))
    }
}
fn section(node: &str, component: &str) -> Value {
    json!({"id": format!("{node}:{component}"), "node": node, "nodes": [node], "componentType": component})
}
fn session() -> (EditorPluginSession, Rc<RefCell<Vec<Value>>>) {
    let calls = Rc::new(RefCell::new(vec![]));
    let heard = calls.clone();
    let session = EditorPluginSession::new(move |api, value| {
        assert_eq!(api, "inspector.test");
        heard.borrow_mut().push(value);
        Ok(Value::Null)
    });
    (session, calls)
}

#[test]
fn component_sections_alternate_enable_disable_retain_the_editor_and_order_default_rows() {
    let (session, calls) = session();
    let first = session
        .call("inspectorShow", &json!([section("before", "tests.counter")]))
        .unwrap();
    assert_eq!(first[0]["defaultFields"], "before");
    assert_eq!(first[0]["document"], "editor/Counter.html");
    session
        .call("inspectorShow", &json!([section("before", "tests.counter")]))
        .unwrap();
    assert_eq!(calls.borrow().len(), 2);
    let next = session
        .call("inspectorShow", &json!([section("after", "tests.counter")]))
        .unwrap();
    assert_eq!(next[0]["defaultFields"], "after");
    assert_ne!(first[0]["instance"], next[0]["instance"]);
    assert_eq!(
        *calls.borrow(),
        [
            json!(["enable", 1]),
            json!(["gui", "before"]),
            json!(["disable", 1]),
            json!(["enable", 2]),
            json!(["gui", "after"])
        ]
    );
    assert!(session.shutdown().is_empty());
    assert_eq!(calls.borrow().last(), Some(&json!(["disable", 2])));
}

#[test]
fn component_hooks_return_edits_refusals_fixes_and_frame_bounds() {
    let (session, _) = session();
    let call = |hook: &str, count| {
        session.call("componentHook", &json!({"componentType":"tests.counter", "hook":hook, "changed":"Count", "values":{"Count":count,"Doubled":0}})).unwrap()
    };
    assert_eq!(call("added", 0)["edits"], json!([{"path":"Count","value":"5"}]));
    assert_eq!(
        call("validate", -1)["refusal"],
        json!({"message":"negative","fixed":false})
    );
    let fixed = call("validate", 20);
    assert_eq!(fixed["refusal"], json!({"message":"capped","fixed":true}));
    assert_eq!(fixed["edits"], json!([{"path":"Count","value":"10"}]));
    assert_eq!(call("changed", 4)["edits"], json!([{"path":"Doubled","value":"8"}]));
    assert_eq!(
        call("frameBounds", 4)["frameBounds"],
        json!({"min":[-1.0,3.0,-1.0],"max":[1.0,5.0,1.0]})
    );
}

#[derive(Default)]
struct Broken;
#[crate::component_editor("tests.broken")]
impl ComponentEditor for Broken {
    fn on_enable(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        heard(json!("broken.enable"))
    }
    fn create_inspector_gui(&self, gui: &InspectorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        gui.load("editor/Broken.html")?;
        gui.on_action("apply", |_, _, _| Ok(()))?;
        Err("broken GUI".into())
    }
    fn on_disable(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        heard(json!("broken.disable"))
    }
}
#[test]
fn failed_inspector_gui_cleans_up_once_and_keeps_default_rows_until_the_section_changes() {
    let (session, calls) = session();
    let request = json!([section("node", "tests.broken")]);
    let layouts = session.call("inspectorShow", &request).unwrap();
    assert!(layouts[0]["document"].is_null());
    assert_eq!(layouts[0]["defaultFields"], "before");
    assert_eq!(*calls.borrow(), [json!("broken.enable"), json!("broken.disable")]);
    assert_eq!(
        session
            .call("inspectorFailures", &Value::Null)
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    session.call("inspectorShow", &request).unwrap();
    assert_eq!(session.call("inspectorFailures", &Value::Null).unwrap(), json!([]));
    session.call("inspectorShow", &json!([])).unwrap();
    assert_eq!(calls.borrow().len(), 2);
}

#[derive(Default)]
struct Drawer {
    builds: usize,
}
#[crate::custom_field_drawer("script://Tests/RangeAttribute")]
impl FieldDrawer for Drawer {
    fn create_field_gui(
        &mut self,
        gui: &EditorGui<Self>,
        field: &FieldHandle,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.builds += 1;
        assert_eq!(field.node(), "node");
        assert_eq!(field.component(), "tests.counter");
        assert_eq!(field.path(), "Count");
        assert_eq!(field.display_name(), "Counter");
        assert!(field.has_argument("min"));
        assert!(!field.has_argument("missing"));
        assert_eq!(field.argument::<i32>("min")?, 2);
        assert!(field.argument::<i32>("missing").is_err());
        heard(json!(["drawer", self.builds]))?;
        gui.load("editor/Field.html")?;
        Ok(())
    }
}
#[test]
fn field_drawers_use_canonical_attribute_keys_and_a_new_value_for_each_showing() {
    let (session, calls) = session();
    let mut field = section("node", "tests.counter");
    field["field"] =
        json!({"path":"Count", "label":"Counter", "attribute":"script://Tests/RangeAttribute", "arguments":{"min":2}});
    let first = session.call("inspectorShow", &json!([field.clone()])).unwrap();
    assert_eq!(first[0]["document"], "editor/Field.html");
    assert!(first[0]["defaultFields"].is_null());
    session.call("inspectorShow", &json!([])).unwrap();
    let second = session.call("inspectorShow", &json!([field])).unwrap();
    assert_ne!(first[0]["instance"], second[0]["instance"]);
    assert_eq!(*calls.borrow(), [json!(["drawer", 1]), json!(["drawer", 1])]);
}

#[acacia_script_rs::script::inspector_attribute]
struct RetainedAttribute;

#[derive(Default)]
struct RetainedDrawer;
#[crate::field_drawer(RetainedAttribute)]
impl FieldDrawer for RetainedDrawer {
    fn create_field_gui(
        &mut self,
        gui: &EditorGui<Self>,
        field: &FieldHandle,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        heard(json!([field.display_name(), field.argument::<i32>("min")?]))?;
        gui.load("editor/Field.html")?;
        Ok(())
    }
}

#[test]
fn drawer_sections_reopen_when_the_label_arguments_or_attribute_change() {
    let (session, calls) = session();
    let mut field = section("node", "tests.counter");
    field["field"] =
        json!({"path":"Count", "label":"Counter", "attribute":"script://Tests/RangeAttribute", "arguments":{"min":2}});
    let show = |field: &Value| session.call("inspectorShow", &json!([field])).unwrap()[0]["instance"].clone();
    let first = show(&field);
    assert_eq!(first, show(&field));
    field["field"]["attribute"] = json!(format!(
        "script://Rust/{}",
        <RetainedAttribute as acacia_script_rs::script::InspectorAttribute>::NAME
    ));
    let changed_attribute = show(&field);
    assert_ne!(first, changed_attribute);
    field["field"]["label"] = json!("Changed label");
    let changed_label = show(&field);
    assert_ne!(changed_attribute, changed_label);
    field["field"]["arguments"]["min"] = json!(7);
    assert_ne!(changed_label, show(&field));
    assert_eq!(calls.borrow().len(), 4);
    assert!(session.shutdown().is_empty());
}

#[derive(Default)]
struct MountedInspector {
    mounts: Cell<u32>,
}

#[crate::component_editor("tests.mounted")]
impl ComponentEditor for MountedInspector {
    fn create_inspector_gui(&self, gui: &InspectorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        gui.load("editor/Mounted.html")?;
        gui.on_mounted(|editor, _, doc| {
            let count = editor.mounts.get() + 1;
            editor.mounts.set(count);
            heard(json!(["mounted", count, doc.canvas_bits()]))?;
            if doc.canvas_bits() == 99 {
                return Err("mount failure".into());
            }
            Ok(())
        })?;
        Ok(())
    }
}

#[test]
fn inspector_on_mounted_fires_on_mount_and_remount_only() {
    use crate::native::{HostRequest, PresentationOperation};
    let calls = Rc::new(RefCell::new(Vec::new()));
    let heard_calls = calls.clone();
    let session = EditorPluginSession::with_transport(move |request| match request {
        HostRequest::ClaimToken => Ok(json!(42)),
        HostRequest::Editor { api, arguments } => {
            assert_eq!(api, "inspector.test");
            heard_calls.borrow_mut().push(arguments);
            Ok(Value::Null)
        }
        HostRequest::Presentation {
            operation: PresentationOperation::TakeEvents,
            ..
        } => Ok(json!([])),
        _ => panic!("unexpected presentation request"),
    });
    let req = json!([section("node", "tests.mounted")]);
    session.call("inspectorShow", &req).unwrap();
    assert!(calls.borrow().is_empty());

    session
        .call("inspectorPresent", &json!({"node:tests.mounted": 7}))
        .unwrap();
    session
        .call("inspectorPresent", &json!({"node:tests.mounted": 7}))
        .unwrap();
    assert_eq!(*calls.borrow(), [json!(["mounted", 1, 7])]);
    assert_eq!(session.call("inspectorFailures", &Value::Null).unwrap(), json!([]));

    session
        .call("inspectorPresent", &json!({"node:tests.mounted": 9}))
        .unwrap();
    assert_eq!(*calls.borrow(), [json!(["mounted", 1, 7]), json!(["mounted", 2, 9])]);
    assert_eq!(session.call("inspectorFailures", &Value::Null).unwrap(), json!([]));

    session
        .call("inspectorPresent", &json!({"node:tests.mounted": 99}))
        .unwrap();
    assert_eq!(
        *calls.borrow(),
        [
            json!(["mounted", 1, 7]),
            json!(["mounted", 2, 9]),
            json!(["mounted", 3, 99]),
        ]
    );
    assert_eq!(
        session.call("inspectorFailures", &Value::Null).unwrap(),
        json!(["mount failure"])
    );
    assert!(session.shutdown().is_empty());
}
