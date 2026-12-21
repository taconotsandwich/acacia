use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use acacia_editor_protocol::routes::api::EDITOR_APPLICATION_PLAY_INSPECTION_SESSION;
use acacia_editor_rs::native::{EditorDomOp, HostRequest, PresentationOperation, PresentationUIEvent};
use acacia_editor_rs::ui::{UIBindingId, UICollectionId, UIValue};
use acacia_editor_rs::{DeclaredEditorWindow, LinkedEditorSession, LinkedEditors, json};

use super::UILiveDebuggerWindow;

#[test]
fn window_update_paints_bindings_and_collections() {
    let bindings = Rc::new(RefCell::new(BTreeMap::<UIBindingId, String>::new()));
    let collections = Rc::new(RefCell::new(Vec::<UICollectionId>::new()));
    let tokens = Cell::new(1_u64 << 62);
    let bindings_ref = Rc::clone(&bindings);
    let collections_ref = Rc::clone(&collections);

    let host = Box::new(move |request| match request {
        HostRequest::Editor { api, .. } if api == EDITOR_APPLICATION_PLAY_INSPECTION_SESSION => {
            Ok(json!({ "session": null }))
        }
        HostRequest::Editor { api, .. } => Err(format!("unexpected route '{api}'")),
        HostRequest::ClaimToken => Ok(json!(tokens.replace(tokens.get() + 1))),
        HostRequest::Presentation {
            operation: PresentationOperation::TakeEvents,
            ..
        } => Ok(json!(Vec::<PresentationUIEvent>::new())),
        HostRequest::Presentation {
            operation: PresentationOperation::DocumentInstance,
            ..
        } => Ok(json!(1_u64)),
        HostRequest::Presentation {
            operation: PresentationOperation::Apply { op },
            ..
        } => {
            match op {
                EditorDomOp::ApplyBindings { writes, .. } => {
                    for write in writes {
                        if let UIValue::Text(text) = write.value {
                            bindings_ref.borrow_mut().insert(write.binding, text);
                        }
                    }
                }
                EditorDomOp::ReplaceCollection { collection, .. } => {
                    collections_ref.borrow_mut().push(collection);
                }
                _ => {}
            }
            Ok(json!(true))
        }
        HostRequest::Presentation {
            operation: PresentationOperation::GetElement { .. },
            ..
        } => Ok(json!(false)),
        HostRequest::Presentation {
            operation:
                PresentationOperation::Root
                | PresentationOperation::GetElementById { .. }
                | PresentationOperation::ResolveState { .. },
            ..
        } => Ok(json!(null)),
        HostRequest::PluginFunction { .. } => Err("no plugin function".into()),
    });

    let session = LinkedEditorSession::default();
    let plugins = BTreeSet::from(["acacia_ui_editor".to_owned()]);
    let failures = session
        .initialize(&plugins, None, &serde_json::Value::Null, host)
        .unwrap();
    assert_eq!(failures, json!([]));

    let window_id = <UILiveDebuggerWindow as DeclaredEditorWindow>::ID;
    session.call("windowOpen", &json!(window_id)).unwrap();
    session.call("windowVisibility", &json!([window_id])).unwrap();
    session.call("windowPresent", &json!({ window_id: 1 })).unwrap();
    session.call("windowUpdate", &json!(0.0)).unwrap();
    assert_eq!(session.call("windowUpdate", &json!(200.0)).unwrap(), json!(true));

    assert_eq!(
        bindings
            .borrow()
            .get(&UIBindingId::from_name("ui_debug_status"))
            .map(String::as_str),
        Some("Not playing — enter Play mode to inspect live UI")
    );
    assert_eq!(
        bindings
            .borrow()
            .get(&UIBindingId::from_name("ui_debug_canvas_label"))
            .map(String::as_str),
        Some("Canvas: none")
    );
    assert_eq!(
        collections.borrow().as_slice(),
        &[
            UICollectionId::from_name("ui-debug-elements"),
            UICollectionId::from_name("ui-debug-styles"),
        ]
    );
}
