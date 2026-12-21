//! What each presentation write puts on the wire. The paired CoreClr and Rust
//! windows in the editor tests hold the same writes to what they do to a
//! mounted document; these hold the messages and the edges no document reaches.

use crate::gui::{entity_to_wire, wire_to_entity};
use crate::native::{HostRequest, PresentationOperation};
use crate::ui::{
    UIBindingId, UICollectionChangeData, UICollectionFieldId, UICollectionId, UICollectionKeyKind, UICommandError,
    UICommandResult, UICommandResultValue, UICommandResultValueData, UIDirectResult, UIDocumentInstanceId, UIMessage,
    UIMessageRootKind, UIMessageWriter, UIPresentationCommandData, UIPropertyId, UIPropertyValueData, UIStateId,
    UIValueData,
    presentation::{
        UIBindingWrite, UICollectionChange, UICollectionField, UICollectionKey, UICollectionRecord, UIValue,
    },
};
use crate::{EditorGui, EditorPluginSession, EditorWindow, UIPresentation, editor_window, json};
use acacia_core::Entity;
use std::{cell::RefCell, rc::Rc};

thread_local! {
    static GUI: RefCell<Option<EditorGui<WriterWindow>>> = const { RefCell::new(None) };
    static OUTCOME: RefCell<Option<Result<(), crate::UIPresentationError>>> = const { RefCell::new(None) };
}

#[derive(Default)]
struct WriterWindow;
#[editor_window(id = "presentation-writer")]
impl EditorWindow for WriterWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        GUI.with(|held| *held.borrow_mut() = Some(gui.clone()));
        Ok(())
    }
}

const INSTANCE: UIDocumentInstanceId = UIDocumentInstanceId::new(9);

fn element() -> Entity {
    Entity::new(7, 1)
}

fn presentation() -> UIPresentation {
    GUI.with(|held| held.borrow().as_ref().unwrap().presentation().unwrap().unwrap())
}

fn row(key: impl Into<UICollectionKey>, label: &str) -> UICollectionRecord {
    UICollectionRecord::new(key, vec![UICollectionField::new("label", label)])
}

#[acacia_script_rs::script::editor::menu_item("Tests/Presentation Writes")]
fn writes() {
    let outcome = (|| {
        let ui = presentation();
        let target = element();
        assert!(ui.set_class(target, "armed", true)?);
        let state = ui.resolve_state("hot")?;
        assert_eq!(state, UIStateId::new(5));
        assert!(ui.set_state(target, state, true)?);
        assert!(ui.set_binding("caption", "managed title")?);
        assert!(ui.apply_bindings(&[
            UIBindingWrite::new("first", 3_i64),
            UIBindingWrite::new("second", "two"),
        ])?);
        assert!(ui.replace_collection("rows", &[row(4_i64, "four"), row("text", "text")])?);
        assert!(ui.apply_collection_diff(
            "rows",
            &[
                UICollectionChange::Insert {
                    record: row("new", "inserted"),
                    after: Some(4_i64.into()),
                },
                UICollectionChange::Update {
                    key: "text".into(),
                    fields: vec![UICollectionField::new("label", "updated")],
                },
                UICollectionChange::Move {
                    key: "new".into(),
                    after: None,
                },
                UICollectionChange::Remove(4_i64.into()),
                UICollectionChange::Clear,
            ],
        )?);
        assert!(ui.set_number(target, 0.5)?);
        assert!(ui.set_checked(target, true)?);
        assert!(ui.set_enabled(target, false)?);
        assert!(ui.set_hidden(target, true)?);
        Ok(())
    })();
    OUTCOME.with(|held| *held.borrow_mut() = Some(outcome));
}

#[acacia_script_rs::script::editor::menu_item("Tests/Presentation Refusals")]
fn refusals() {
    let outcome = (|| {
        let ui = presentation();
        let target = element();
        assert!(!ui.set_text(target, "refused")?);
        assert_eq!(ui.last_command_error(), Some(UICommandError::UnknownElement));
        assert!(!ui.set_number(target, 7.0)?);
        assert_eq!(ui.last_command_error(), Some(UICommandError::UnknownElement));
        assert!(ui.resolve_state("hot").is_err());
        Ok(())
    })();
    OUTCOME.with(|held| *held.borrow_mut() = Some(outcome));
}

#[acacia_script_rs::script::editor::menu_item("Tests/Presentation Bad Arguments")]
fn bad_arguments() {
    let outcome = {
        let ui = presentation();
        let target = element();
        assert!(ui.set_number(target, f64::NAN).is_err());
        assert!(ui.set_number(target, f64::INFINITY).is_err());
        assert!(ui.set_binding("caption", f64::NAN).is_err());
        assert!(
            ui.replace_collection(
                "rows",
                &[UICollectionRecord::new(
                    1_i64,
                    vec![UICollectionField::new("value", f64::INFINITY)],
                )],
            )
            .is_err()
        );
        assert!(ui.resolve_state("  ").is_err());
        Ok(())
    };
    OUTCOME.with(|held| *held.borrow_mut() = Some(outcome));
}

#[acacia_script_rs::script::editor::menu_item("Tests/Presentation Unmounted")]
fn unmounted() {
    let outcome = (|| {
        let ui = presentation();
        assert!(!ui.set_binding("caption", true)?);
        assert!(!ui.apply_bindings(&[UIBindingWrite::new("first", true)])?);
        assert!(!ui.replace_collection("rows", &[])?);
        assert!(!ui.apply_collection_diff("rows", &[UICollectionChange::Clear])?);
        Ok(())
    })();
    OUTCOME.with(|held| *held.borrow_mut() = Some(outcome));
}

#[derive(Clone, Copy)]
pub(super) enum Host {
    /// The UI proxy: lookups answer, writes are taken.
    Takes,
    /// Every command but the document lookup refused, as the world refuses.
    Refuses,
    /// The canvas shows no document.
    Unmounted,
}

pub(super) fn answer(host: Host, message: &[u8]) -> Vec<u8> {
    let parsed = UIMessage::parse(message).unwrap();
    let commands = parsed.presentation_commands().unwrap();
    let id = commands[0].command().unwrap();
    let result = match (host, commands[0].data().unwrap()) {
        (Host::Unmounted, UIPresentationCommandData::TryGetDocumentInstance(_)) => {
            UICommandResult::refused(id, UICommandError::StaleGeneration)
        }
        (_, UIPresentationCommandData::TryGetDocumentInstance(_)) => UICommandResult::served(
            id,
            UICommandResultValue::new(UICommandResultValueData::DocumentInstance(INSTANCE)),
        ),
        (Host::Refuses, _) => UICommandResult::refused(id, UICommandError::UnknownElement),
        (Host::Takes, UIPresentationCommandData::ResolveState(_)) => UICommandResult::served(
            id,
            UICommandResultValue::new(UICommandResultValueData::State(UIStateId::new(5))),
        ),
        (Host::Takes, _) => UICommandResult::served(id, UICommandResultValue::none()),
        (Host::Unmounted, data) => panic!("a write reached an unmounted canvas: {data:?}"),
    };
    let mut writer = UIMessageWriter::new(UIMessageRootKind::DirectResult);
    let results = writer.push_list(&[result]).unwrap();
    writer.finish(&UIDirectResult { results }).unwrap()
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
            operation: PresentationOperation::TakeEvents,
            ..
        } => Ok(json!([])),
        _ => panic!("unexpected host call"),
    });
    session.call("windowOpen", &json!("presentation-writer")).unwrap();
    session
        .call("windowPresent", &json!({"presentation-writer": 1}))
        .unwrap();
    session.call("command", &json!(command)).unwrap();
    OUTCOME
        .with(|held| held.borrow_mut().take())
        .expect("the menu item ran")
        .unwrap();
    GUI.with(|held| held.borrow_mut().take());
    session.call("windowRetire", &json!("presentation-writer")).unwrap();
    drop(session);
    let sent = sent.borrow().clone();
    sent.into_iter()
        .filter(|message| {
            !matches!(
                UIMessage::parse(message).unwrap().presentation_commands().unwrap()[0]
                    .data()
                    .unwrap(),
                UIPresentationCommandData::TryGetDocumentInstance(_)
            )
        })
        .collect()
}

#[test]
fn writes_put_the_canonical_commands_on_the_wire() {
    let sent = sent_by(Host::Takes, "menu:Tests/Presentation Writes");
    let messages: Vec<UIMessage<'_>> = sent.iter().map(|message| UIMessage::parse(message).unwrap()).collect();
    let commands: Vec<UIPresentationCommandData> = messages
        .iter()
        .map(|message| message.presentation_commands().unwrap()[0].data().unwrap())
        .collect();
    assert_eq!(commands.len(), 11);

    let UIPresentationCommandData::TrySetClass(class) = commands[0] else {
        panic!("{:?}", commands[0]);
    };
    assert_eq!(class.element, entity_to_wire(element()));
    assert_eq!(messages[0].string(class.class), Ok("armed"));
    assert!(class.enabled.get());

    let UIPresentationCommandData::ResolveState(name) = commands[1] else {
        panic!("{:?}", commands[1]);
    };
    assert_eq!(messages[1].string(name.name), Ok("hot"));
    let UIPresentationCommandData::TrySetState(state) = commands[2] else {
        panic!("{:?}", commands[2]);
    };
    assert_eq!(state.element, entity_to_wire(element()));
    assert_eq!(state.state, UIStateId::new(5));
    assert!(state.enabled.get());

    let UIPresentationCommandData::TrySetBinding(binding) = commands[3] else {
        panic!("{:?}", commands[3]);
    };
    assert_eq!(binding.document_instance, INSTANCE);
    assert_eq!(binding.binding, UIBindingId::from_name("caption"));
    let UIValueData::Text(title) = binding.value.data().unwrap() else {
        panic!("{:?}", binding.value);
    };
    assert_eq!(messages[3].string(title), Ok("managed title"));

    let UIPresentationCommandData::ApplyBindings(bindings) = commands[4] else {
        panic!("{:?}", commands[4]);
    };
    let updates = messages[4].list(bindings.updates).unwrap();
    assert_eq!(updates[0].binding, UIBindingId::from_name("first"));
    assert!(matches!(updates[0].value.data().unwrap(), UIValueData::Integer(3)));
    let UIValueData::Text(second) = updates[1].value.data().unwrap() else {
        panic!("{:?}", updates[1].value);
    };
    assert_eq!(messages[4].string(second), Ok("two"));

    let UIPresentationCommandData::ReplaceCollection(replace) = commands[5] else {
        panic!("{:?}", commands[5]);
    };
    assert_eq!(replace.collection, UICollectionId::from_name("rows"));
    let records = messages[5].list(replace.records).unwrap();
    assert_eq!(records[0].key.kind, UICollectionKeyKind::Integer);
    assert_eq!(records[0].key.integer, 4);
    assert_eq!(records[1].key.kind, UICollectionKeyKind::Text);
    assert_eq!(messages[5].string(records[1].key.text), Ok("text"));
    assert!(!records[0].parent.is_present());
    let fields = messages[5].list(records[0].fields).unwrap();
    assert_eq!(fields[0].field, UICollectionFieldId::from_name("label"));

    let UIPresentationCommandData::ApplyCollectionDiff(diff) = commands[6] else {
        panic!("{:?}", commands[6]);
    };
    let changes = messages[6].list(diff.changes).unwrap();
    let UICollectionChangeData::Insert(insert) = changes[0].data().unwrap() else {
        panic!("{:?}", changes[0]);
    };
    assert_eq!(insert.after_key.get().unwrap().integer, 4);
    assert_eq!(messages[6].string(insert.record.key.text), Ok("new"));
    let UICollectionChangeData::Update(update) = changes[1].data().unwrap() else {
        panic!("{:?}", changes[1]);
    };
    assert_eq!(messages[6].string(update.key.text), Ok("text"));
    assert_eq!(messages[6].list(update.fields).unwrap().len(), 1);
    let UICollectionChangeData::Move(moved) = changes[2].data().unwrap() else {
        panic!("{:?}", changes[2]);
    };
    assert!(!moved.after_key.is_present());
    let UICollectionChangeData::Remove(removed) = changes[3].data().unwrap() else {
        panic!("{:?}", changes[3]);
    };
    assert_eq!(removed.integer, 4);
    assert!(matches!(changes[4].data().unwrap(), UICollectionChangeData::Clear));

    let typed = |index: usize| {
        let UIPresentationCommandData::WriteControlProperty(set) = commands[index] else {
            panic!("{:?}", commands[index]);
        };
        assert_eq!(set.element, entity_to_wire(element()));
        (set.property, set.value.data().unwrap())
    };
    let (property, value) = typed(7);
    assert_eq!(property, UIPropertyId::VALUE);
    assert!(matches!(value, UIPropertyValueData::Number(number) if number == 0.5));
    for (index, expected) in [
        (8, (UIPropertyId::CHECKED, true)),
        (9, (UIPropertyId::ENABLED, false)),
        (10, (UIPropertyId::HIDDEN, true)),
    ] {
        let (property, value) = typed(index);
        let UIPropertyValueData::Boolean(flag) = value else {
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
    assert_eq!(sent_by(Host::Takes, "menu:Tests/Presentation Bad Arguments").len(), 0);
}

#[test]
fn document_writes_on_an_unmounted_canvas_are_refused() {
    assert_eq!(sent_by(Host::Unmounted, "menu:Tests/Presentation Unmounted").len(), 0);
}

#[test]
fn owned_values_convert_from_their_plain_spellings() {
    assert_eq!(UIValue::from("text"), UIValue::Text("text".into()));
    assert_eq!(UICollectionKey::from(3_i64), UICollectionKey::Integer(3));
    assert_eq!(
        UICollectionKey::from("key".to_string()),
        UICollectionKey::Text("key".into())
    );
}

#[test]
fn entity_wire_helpers_round_trip_live_and_placeholder_entities() {
    let live = Entity::new(7, 2);
    let bits = entity_to_wire(live);
    assert_eq!(bits, (2_u64 << 32) | 7);
    assert_eq!(wire_to_entity(bits), live);
    assert_eq!(entity_to_wire(Entity::PLACEHOLDER), 0);
    assert_eq!(wire_to_entity(0), Entity::PLACEHOLDER);
}
