//! What each presentation write puts on the wire. The paired CoreClr and Rust
//! windows in the editor tests hold the same writes to what they do to a
//! mounted document; these hold the messages and the edges no document reaches.

use crate::native::{HostRequest, PresentationOperation};
use crate::ui::{
    UiBindingId, UiCollectionChangeData, UiCollectionFieldId, UiCollectionId, UiCollectionKeyKind,
    UiCommandError, UiCommandResult, UiCommandResultValue, UiCommandResultValueData,
    UiDirectResult, UiDocumentInstanceId, UiElementId, UiLengthPercentageUnit, UiMessage,
    UiMessageRootKind, UiMessageWriter, UiPresentationCommandData, UiPropertyId,
    UiPropertyValueData, UiStateId, UiValueData,
};
use crate::{
    BindingWrite, CollectionChange, CollectionField, CollectionKey, CollectionRecord, EditorGui,
    EditorPluginSession, EditorWindow, PresentationValue, StyleValue, UiPresentation,
    editor_window, json,
};
use std::{cell::RefCell, rc::Rc};

thread_local! {
    static GUI: RefCell<Option<EditorGui<WriterWindow>>> = const { RefCell::new(None) };
    static OUTCOME: RefCell<Option<Result<(), String>>> = const { RefCell::new(None) };
}

#[derive(Default)]
struct WriterWindow;
#[editor_window(id = "presentation-writer")]
impl EditorWindow for WriterWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), String> {
        GUI.with(|held| *held.borrow_mut() = Some(gui.clone()));
        Ok(())
    }
}

const WIDTH: UiPropertyId = UiPropertyId::new(60);
const ELEMENT: UiElementId = UiElementId::new(7, 1);
const INSTANCE: UiDocumentInstanceId = UiDocumentInstanceId::new(9);

fn presentation() -> UiPresentation {
    GUI.with(|held| held.borrow().as_ref().unwrap().presentation().unwrap())
}

fn row(key: impl Into<CollectionKey>, label: &str) -> CollectionRecord {
    CollectionRecord::new(key, vec![CollectionField::new("label", label)])
}

#[acacia_script_rs::editor::menu_item("Tests/Presentation Writes")]
fn writes() {
    let outcome = (|| {
        let ui = presentation();
        assert!(ui.set(ELEMENT, WIDTH, &StyleValue::Pixels(137.0))?);
        assert!(ui.clear(ELEMENT, WIDTH)?);
        assert!(ui.set_class(ELEMENT, "armed", true)?);
        let state = ui.resolve_state("hot")?;
        assert_eq!(state, UiStateId::new(5));
        assert!(ui.set_state(ELEMENT, state, true)?);
        assert!(ui.set_binding("caption", "managed title")?);
        assert!(ui.apply_bindings(&[
            BindingWrite::new("first", 3_i64),
            BindingWrite::new("second", "two"),
        ])?);
        assert!(ui.replace_collection("rows", &[row(4_i64, "four"), row("text", "text")])?);
        assert!(ui.apply_collection_diff(
            "rows",
            &[
                CollectionChange::Insert {
                    record: row("new", "inserted"),
                    after: Some(4_i64.into()),
                },
                CollectionChange::Update {
                    key: "text".into(),
                    fields: vec![CollectionField::new("label", "updated")],
                },
                CollectionChange::Move {
                    key: "new".into(),
                    after: None,
                },
                CollectionChange::Remove(4_i64.into()),
                CollectionChange::Clear,
            ],
        )?);
        assert!(ui.set_number(ELEMENT, 0.5)?);
        assert!(ui.set_checked(ELEMENT, true)?);
        assert!(ui.set_enabled(ELEMENT, false)?);
        assert!(ui.set_visible(ELEMENT, false)?);
        Ok(())
    })();
    OUTCOME.with(|held| *held.borrow_mut() = Some(outcome));
}

#[acacia_script_rs::editor::menu_item("Tests/Presentation Refusals")]
fn refusals() {
    let outcome = (|| {
        let ui = presentation();
        assert!(!ui.set_text(ELEMENT, "refused")?);
        assert_eq!(
            ui.last_command_error(),
            Some(UiCommandError::UnknownElement)
        );
        assert!(!ui.set(ELEMENT, WIDTH, &StyleValue::Number(7.0))?);
        assert_eq!(
            ui.last_command_error(),
            Some(UiCommandError::UnknownElement)
        );
        assert!(ui.resolve_state("hot").is_err());
        Ok(())
    })();
    OUTCOME.with(|held| *held.borrow_mut() = Some(outcome));
}

#[acacia_script_rs::editor::menu_item("Tests/Presentation Bad Arguments")]
fn bad_arguments() {
    let outcome = {
        let ui = presentation();
        assert!(ui.set_number(ELEMENT, f64::NAN).is_err());
        assert!(
            ui.set(ELEMENT, WIDTH, &StyleValue::Pixels(f32::INFINITY))
                .is_err()
        );
        assert!(ui.set_binding("caption", f64::NAN).is_err());
        assert!(
            ui.replace_collection(
                "rows",
                &[CollectionRecord::new(
                    1_i64,
                    vec![CollectionField::new("value", f64::INFINITY)],
                )],
            )
            .is_err()
        );
        assert!(ui.resolve_state("  ").is_err());
        Ok(())
    };
    OUTCOME.with(|held| *held.borrow_mut() = Some(outcome));
}

#[acacia_script_rs::editor::menu_item("Tests/Presentation Unmounted")]
fn unmounted() {
    let outcome = (|| {
        let ui = presentation();
        assert!(!ui.set_binding("caption", true)?);
        assert!(!ui.apply_bindings(&[BindingWrite::new("first", true)])?);
        assert!(!ui.replace_collection("rows", &[])?);
        assert!(!ui.apply_collection_diff("rows", &[CollectionChange::Clear])?);
        Ok(())
    })();
    OUTCOME.with(|held| *held.borrow_mut() = Some(outcome));
}

#[derive(Clone, Copy)]
enum Host {
    /// The UI proxy: lookups answer, writes are taken.
    Takes,
    /// Every command but the document lookup refused, as the world refuses.
    Refuses,
    /// The canvas shows no document.
    Unmounted,
}

fn answer(host: Host, message: &[u8]) -> Vec<u8> {
    let parsed = UiMessage::parse(message).unwrap();
    let commands = parsed.presentation_commands().unwrap();
    let id = commands[0].command().unwrap();
    let result = match (host, commands[0].data().unwrap()) {
        (Host::Unmounted, UiPresentationCommandData::TryGetDocumentInstance(_)) => {
            UiCommandResult::refused(id, UiCommandError::StaleGeneration)
        }
        (_, UiPresentationCommandData::TryGetDocumentInstance(_)) => UiCommandResult::served(
            id,
            UiCommandResultValue::new(UiCommandResultValueData::DocumentInstance(INSTANCE)),
        ),
        (Host::Refuses, _) => UiCommandResult::refused(id, UiCommandError::UnknownElement),
        (Host::Takes, UiPresentationCommandData::ResolveState(_)) => UiCommandResult::served(
            id,
            UiCommandResultValue::new(UiCommandResultValueData::State(UiStateId::new(5))),
        ),
        (Host::Takes, _) => UiCommandResult::served(id, UiCommandResultValue::none()),
        (Host::Unmounted, data) => panic!("a write reached an unmounted canvas: {data:?}"),
    };
    let mut writer = UiMessageWriter::new(UiMessageRootKind::DirectResult);
    let results = writer.push_list(&[result]).unwrap();
    writer.finish(&UiDirectResult { results }).unwrap()
}

/// Run the menu item in a window on a canvas, returning every command message
/// it sent but the document lookups.
fn sent_by(host: Host, command: &str) -> Vec<Vec<u8>> {
    let sent = Rc::new(RefCell::new(Vec::new()));
    let log = sent.clone();
    let session = EditorPluginSession::with_transport(move |request| match request {
        HostRequest::ClaimToken => Ok(json!(10)),
        HostRequest::Presentation {
            operation: PresentationOperation::Execute { message },
            ..
        } => {
            log.borrow_mut().push(message.clone());
            Ok(json!(answer(host, &message)))
        }
        HostRequest::Presentation {
            operation: PresentationOperation::ReadActions { .. },
            ..
        } => {
            let bytes = UiMessageWriter::new(UiMessageRootKind::ActionBatch)
                .finish(&crate::ui::UiActionBatch {
                    first_cursor: crate::ui::UiActionCursor::new(0),
                    next_cursor: crate::ui::UiActionCursor::new(0),
                    error: crate::ui::UiOptionActionReadError::none(),
                    events: crate::ui::UiSliceRef::EMPTY,
                })
                .unwrap();
            Ok(json!(bytes))
        }
        _ => panic!("unexpected host call"),
    });
    session
        .call("windowOpen", &json!("presentation-writer"))
        .unwrap();
    session
        .call("windowPresent", &json!({"presentation-writer": 1}))
        .unwrap();
    session.call("command", &json!(command)).unwrap();
    OUTCOME
        .with(|held| held.borrow_mut().take())
        .expect("the menu item ran")
        .unwrap();
    GUI.with(|held| held.borrow_mut().take());
    session
        .call("windowRetire", &json!("presentation-writer"))
        .unwrap();
    drop(session);
    let sent = sent.borrow().clone();
    sent.into_iter()
        .filter(|message| {
            !matches!(
                UiMessage::parse(message)
                    .unwrap()
                    .presentation_commands()
                    .unwrap()[0]
                    .data()
                    .unwrap(),
                UiPresentationCommandData::TryGetDocumentInstance(_)
            )
        })
        .collect()
}

#[test]
fn writes_put_the_canonical_commands_on_the_wire() {
    let sent = sent_by(Host::Takes, "menu:Tests/Presentation Writes");
    let messages: Vec<UiMessage<'_>> = sent
        .iter()
        .map(|message| UiMessage::parse(message).unwrap())
        .collect();
    let commands: Vec<UiPresentationCommandData> = messages
        .iter()
        .map(|message| message.presentation_commands().unwrap()[0].data().unwrap())
        .collect();
    assert_eq!(commands.len(), 13);

    let UiPresentationCommandData::TrySet(style) = commands[0] else {
        panic!("{:?}", commands[0]);
    };
    assert_eq!((style.element, style.property), (ELEMENT, WIDTH));
    let UiPropertyValueData::LengthPercentage(length) = style.value.data().unwrap() else {
        panic!("{:?}", style.value);
    };
    assert_eq!(
        (length.value, length.unit),
        (137.0, UiLengthPercentageUnit::Px)
    );

    let UiPresentationCommandData::TryClear(clear) = commands[1] else {
        panic!("{:?}", commands[1]);
    };
    assert_eq!((clear.element, clear.property), (ELEMENT, WIDTH));

    let UiPresentationCommandData::TrySetClass(class) = commands[2] else {
        panic!("{:?}", commands[2]);
    };
    assert_eq!(messages[2].string(class.class), Ok("armed"));
    assert!(class.enabled.get());

    let UiPresentationCommandData::ResolveState(name) = commands[3] else {
        panic!("{:?}", commands[3]);
    };
    assert_eq!(messages[3].string(name.name), Ok("hot"));
    let UiPresentationCommandData::TrySetState(state) = commands[4] else {
        panic!("{:?}", commands[4]);
    };
    assert_eq!(state.state, UiStateId::new(5));
    assert!(state.enabled.get());

    let UiPresentationCommandData::TrySetBinding(binding) = commands[5] else {
        panic!("{:?}", commands[5]);
    };
    assert_eq!(binding.document_instance, INSTANCE);
    assert_eq!(binding.binding, UiBindingId::from_name("caption"));
    let UiValueData::Text(title) = binding.value.data().unwrap() else {
        panic!("{:?}", binding.value);
    };
    assert_eq!(messages[5].string(title), Ok("managed title"));

    let UiPresentationCommandData::ApplyBindings(bindings) = commands[6] else {
        panic!("{:?}", commands[6]);
    };
    let updates = messages[6].list(bindings.updates).unwrap();
    assert_eq!(updates[0].binding, UiBindingId::from_name("first"));
    assert!(matches!(
        updates[0].value.data().unwrap(),
        UiValueData::Integer(3)
    ));
    let UiValueData::Text(second) = updates[1].value.data().unwrap() else {
        panic!("{:?}", updates[1].value);
    };
    assert_eq!(messages[6].string(second), Ok("two"));

    let UiPresentationCommandData::ReplaceCollection(replace) = commands[7] else {
        panic!("{:?}", commands[7]);
    };
    assert_eq!(replace.collection, UiCollectionId::from_name("rows"));
    let records = messages[7].list(replace.records).unwrap();
    assert_eq!(records[0].key.kind, UiCollectionKeyKind::Integer);
    assert_eq!(records[0].key.integer, 4);
    assert_eq!(records[1].key.kind, UiCollectionKeyKind::Text);
    assert_eq!(messages[7].string(records[1].key.text), Ok("text"));
    assert!(!records[0].parent.is_present());
    let fields = messages[7].list(records[0].fields).unwrap();
    assert_eq!(fields[0].field, UiCollectionFieldId::from_name("label"));

    let UiPresentationCommandData::ApplyCollectionDiff(diff) = commands[8] else {
        panic!("{:?}", commands[8]);
    };
    let changes = messages[8].list(diff.changes).unwrap();
    let UiCollectionChangeData::Insert(insert) = changes[0].data().unwrap() else {
        panic!("{:?}", changes[0]);
    };
    assert_eq!(insert.after_key.get().unwrap().integer, 4);
    assert_eq!(messages[8].string(insert.record.key.text), Ok("new"));
    let UiCollectionChangeData::Update(update) = changes[1].data().unwrap() else {
        panic!("{:?}", changes[1]);
    };
    assert_eq!(messages[8].string(update.key.text), Ok("text"));
    assert_eq!(messages[8].list(update.fields).unwrap().len(), 1);
    let UiCollectionChangeData::Move(moved) = changes[2].data().unwrap() else {
        panic!("{:?}", changes[2]);
    };
    assert!(!moved.after_key.is_present());
    let UiCollectionChangeData::Remove(removed) = changes[3].data().unwrap() else {
        panic!("{:?}", changes[3]);
    };
    assert_eq!(removed.integer, 4);
    assert!(matches!(
        changes[4].data().unwrap(),
        UiCollectionChangeData::Clear
    ));

    let typed = |index: usize| {
        let UiPresentationCommandData::TrySet(set) = commands[index] else {
            panic!("{:?}", commands[index]);
        };
        assert_eq!(set.element, ELEMENT);
        (set.property, set.value.data().unwrap())
    };
    let (property, value) = typed(9);
    assert_eq!(property, UiPropertyId::VALUE);
    assert!(matches!(value, UiPropertyValueData::Number(number) if number == 0.5));
    for (index, expected) in [
        (10, (UiPropertyId::CHECKED, true)),
        (11, (UiPropertyId::ENABLED, false)),
        (12, (UiPropertyId::VISIBLE, false)),
    ] {
        let (property, value) = typed(index);
        let UiPropertyValueData::Boolean(flag) = value else {
            panic!("{value:?}");
        };
        assert_eq!((property, flag.get()), expected);
    }
}

#[test]
fn a_refused_write_answers_false_and_keeps_its_reason() {
    sent_by(Host::Refuses, "menu:Tests/Presentation Refusals");
}

#[test]
fn values_the_abi_cannot_carry_stop_before_the_host() {
    assert_eq!(
        sent_by(Host::Takes, "menu:Tests/Presentation Bad Arguments").len(),
        0
    );
}

#[test]
fn document_writes_on_an_unmounted_canvas_are_refused() {
    assert_eq!(
        sent_by(Host::Unmounted, "menu:Tests/Presentation Unmounted").len(),
        0
    );
}

#[test]
fn owned_values_convert_from_their_plain_spellings() {
    assert_eq!(
        PresentationValue::from("text"),
        PresentationValue::Text("text".into())
    );
    assert_eq!(CollectionKey::from(3_i64), CollectionKey::Integer(3));
    assert_eq!(
        CollectionKey::from("key".to_string()),
        CollectionKey::Text("key".into())
    );
}
