use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use acacia_editor_protocol::routes::api::EDITOR_APPLICATION_PLAY_INSPECTION_SESSION;
use acacia_editor_rs::native::{HostRequest, PresentationOperation};
use acacia_editor_rs::ui::{
    UiActionBatch, UiActionCursor, UiActionEvent, UiBindingId, UiCollectionId, UiCommandResult, UiCommandResultValue,
    UiCommandResultValueData, UiDirectResult, UiDocumentInstanceId, UiMessage, UiMessageRootKind, UiMessageWriter,
    UiOptionActionReadError, UiPresentationCommandData, UiValueData,
};
use acacia_editor_rs::{DeclaredEditorWindow, LinkedEditorSession, LinkedEditors, json};

use super::UiLiveDebuggerWindow;

fn empty_actions(cursor: u64) -> Vec<u8> {
    let mut writer = UiMessageWriter::new(UiMessageRootKind::ActionBatch);
    let events = writer.push_list::<UiActionEvent>(&[]).unwrap();
    writer
        .finish(&UiActionBatch {
            first_cursor: UiActionCursor::new(cursor),
            next_cursor: UiActionCursor::new(cursor),
            error: UiOptionActionReadError::none(),
            events,
        })
        .unwrap()
}

#[test]
fn window_update_paints_bindings_and_collections() {
    let bindings = Rc::new(RefCell::new(BTreeMap::<UiBindingId, String>::new()));
    let collections = Rc::new(RefCell::new(Vec::<UiCollectionId>::new()));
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
            let parsed = UiMessage::parse(&message).unwrap();
            let commands = parsed.presentation_commands().unwrap();
            let id = commands[0].command().unwrap();
            let value = match commands[0].data().unwrap() {
                UiPresentationCommandData::TryGetDocumentInstance(_) => {
                    UiCommandResultValue::new(UiCommandResultValueData::DocumentInstance(UiDocumentInstanceId::new(1)))
                }
                UiPresentationCommandData::ApplyBindings(batch) => {
                    for update in parsed.list(batch.updates).unwrap() {
                        if let Ok(UiValueData::Text(text)) = update.value.data() {
                            bindings_ref
                                .borrow_mut()
                                .insert(update.binding, parsed.string(text).unwrap().to_owned());
                        }
                    }
                    UiCommandResultValue::none()
                }
                UiPresentationCommandData::ReplaceCollection(replace) => {
                    collections_ref.borrow_mut().push(replace.collection);
                    UiCommandResultValue::none()
                }
                _ => UiCommandResultValue::none(),
            };
            let mut writer = UiMessageWriter::new(UiMessageRootKind::DirectResult);
            let results = writer.push_list(&[UiCommandResult::served(id, value)]).unwrap();
            Ok(json!(writer.finish(&UiDirectResult { results }).unwrap()))
        }
        HostRequest::PluginFunction { .. } => Err("no plugin function".into()),
    });

    let session = LinkedEditorSession::default();
    let plugins = BTreeSet::from(["acacia_ui_editor".to_owned()]);
    let failures = session
        .initialize(&plugins, None, &serde_json::Value::Null, host)
        .unwrap();
    assert_eq!(failures, json!([]));

    let window_id = <UiLiveDebuggerWindow as DeclaredEditorWindow>::ID;
    session.call("windowOpen", &json!(window_id)).unwrap();
    session.call("windowVisibility", &json!([window_id])).unwrap();
    session.call("windowPresent", &json!({ window_id: 1 })).unwrap();
    session.call("windowUpdate", &json!(0.0)).unwrap();
    assert_eq!(session.call("windowUpdate", &json!(200.0)).unwrap(), json!(true));

    assert_eq!(
        bindings
            .borrow()
            .get(&UiBindingId::from_name("ui_debug_status"))
            .map(String::as_str),
        Some("Not playing — enter Play mode to inspect live UI")
    );
    assert_eq!(
        bindings
            .borrow()
            .get(&UiBindingId::from_name("ui_debug_canvas_label"))
            .map(String::as_str),
        Some("Canvas: none")
    );
    assert_eq!(
        collections.borrow().as_slice(),
        &[
            UiCollectionId::from_name("ui-debug-elements"),
            UiCollectionId::from_name("ui-debug-styles"),
        ]
    );
}
