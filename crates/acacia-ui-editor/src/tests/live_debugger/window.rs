use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use acacia_editor_protocol::routes::api::EDITOR_APPLICATION_PLAY_INSPECTION_SESSION;
use acacia_editor_rs::native::{HostRequest, PresentationOperation};
use acacia_editor_rs::ui::{
    UIActionBatch, UIActionCursor, UIActionEvent, UIBindingId, UICollectionId, UICommandResult, UICommandResultValue,
    UICommandResultValueData, UIDirectResult, UIDocumentInstanceId, UIMessage, UIMessageRootKind, UIMessageWriter,
    UIOptionActionReadError, UIPresentationCommandData, UIValueData,
};
use acacia_editor_rs::{DeclaredEditorWindow, LinkedEditorSession, LinkedEditors, json};

use super::UILiveDebuggerWindow;

fn empty_actions(cursor: u64) -> Vec<u8> {
    let mut writer = UIMessageWriter::new(UIMessageRootKind::ActionBatch);
    let events = writer.push_list::<UIActionEvent>(&[]).unwrap();
    writer
        .finish(&UIActionBatch {
            first_cursor: UIActionCursor::new(cursor),
            next_cursor: UIActionCursor::new(cursor),
            error: UIOptionActionReadError::none(),
            events,
        })
        .unwrap()
}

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
            operation: PresentationOperation::ReadActions { cursor },
            ..
        } => Ok(json!(empty_actions(cursor))),
        HostRequest::Presentation {
            operation: PresentationOperation::Execute { message },
            ..
        } => {
            let parsed = UIMessage::parse(&message).unwrap();
            let commands = parsed.presentation_commands().unwrap();
            let id = commands[0].command().unwrap();
            let value = match commands[0].data().unwrap() {
                UIPresentationCommandData::TryGetDocumentInstance(_) => {
                    UICommandResultValue::new(UICommandResultValueData::DocumentInstance(UIDocumentInstanceId::new(1)))
                }
                UIPresentationCommandData::ApplyBindings(batch) => {
                    for update in parsed.list(batch.updates).unwrap() {
                        if let Ok(UIValueData::Text(text)) = update.value.data() {
                            bindings_ref
                                .borrow_mut()
                                .insert(update.binding, parsed.string(text).unwrap().to_owned());
                        }
                    }
                    UICommandResultValue::none()
                }
                UIPresentationCommandData::ReplaceCollection(replace) => {
                    collections_ref.borrow_mut().push(replace.collection);
                    UICommandResultValue::none()
                }
                _ => UICommandResultValue::none(),
            };
            let mut writer = UIMessageWriter::new(UIMessageRootKind::DirectResult);
            let results = writer.push_list(&[UICommandResult::served(id, value)]).unwrap();
            Ok(json!(writer.finish(&UIDirectResult { results }).unwrap()))
        }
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
