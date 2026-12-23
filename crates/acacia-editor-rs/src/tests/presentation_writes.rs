//! What each editor DOM write sends to the host transport. The paired CoreClr
//! and Rust windows in the editor tests hold the same writes to what they do to
//! a mounted document; these hold the typed operations and the edges no
//! document reaches.

use crate::gui::{entity_to_wire, wire_to_entity};
use crate::native::{EditorDomOp, HostRequest, PresentationOperation};
use crate::ui::{
    UIBindingId, UIBindingWrite, UICollectionChange, UICollectionField, UICollectionId, UICollectionKey,
    UICollectionRecord, UICommandError, UIDocumentInstanceId, UIStateId, UIValue,
};
use crate::{Document, EditorDomError, EditorGui, EditorPluginSession, EditorWindow, editor_window, json};
use acacia_core::Entity;
use std::{cell::RefCell, rc::Rc};

thread_local! {
    static GUI: RefCell<Option<EditorGui<WriterWindow>>> = const { RefCell::new(None) };
    static OUTCOME: RefCell<Option<Result<(), EditorDomError>>> = const { RefCell::new(None) };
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

fn document() -> Document {
    GUI.with(|held| held.borrow().as_ref().unwrap().document().unwrap().unwrap())
}

fn row(key: impl Into<UICollectionKey>, label: &str) -> UICollectionRecord {
    UICollectionRecord::new(key, vec![UICollectionField::new("label", label)])
}

#[acacia_script_rs::script::editor::menu_item("Tests/Presentation Writes")]
fn writes() {
    let outcome = (|| {
        let doc = document();
        let target = doc.root()?.expect("mounted root element");
        assert!(target.class_list().add("armed")?);
        let state = doc.resolve_state("hot")?;
        assert_eq!(state, UIStateId::new(5));
        assert!(target.set_state("hot", true)?);
        assert!(doc.set_binding("caption", "managed title")?);
        assert!(doc.apply_bindings(&[
            UIBindingWrite::new("first", 3_i64),
            UIBindingWrite::new("second", "two"),
        ])?);
        assert!(doc.replace_collection("rows", &[row(4_i64, "four"), row("text", "text")])?);
        assert!(doc.apply_collection_diff(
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
        assert!(target.set_number(0.5)?);
        assert!(target.set_checked(true)?);
        assert!(target.set_enabled(false)?);
        assert!(target.set_hidden(true)?);
        Ok(())
    })();
    OUTCOME.with(|held| *held.borrow_mut() = Some(outcome));
}

#[acacia_script_rs::script::editor::menu_item("Tests/Presentation Refusals")]
fn refusals() {
    let outcome = (|| {
        let doc = document();
        let target = doc.root()?.expect("root element");
        for write in [target.set_text_content("refused"), target.set_number(7.0)] {
            assert!(matches!(
                write,
                Err(EditorDomError::UICommand(UICommandError::UnknownElement))
            ));
        }
        assert!(matches!(doc.resolve_state("hot"), Err(EditorDomError::UnresolvedState)));
        Ok(())
    })();
    OUTCOME.with(|held| *held.borrow_mut() = Some(outcome));
}

#[acacia_script_rs::script::editor::menu_item("Tests/Presentation Bad Arguments")]
fn bad_arguments() {
    let outcome = (|| {
        let doc = document();
        let target = doc.root()?.expect("root element");
        assert!(matches!(
            target.set_number(f64::NAN),
            Err(EditorDomError::NonFiniteNumber)
        ));
        assert!(matches!(
            target.set_number(f64::INFINITY),
            Err(EditorDomError::NonFiniteNumber)
        ));
        assert!(matches!(
            doc.set_binding("caption", f64::NAN),
            Err(EditorDomError::NonFiniteNumber)
        ));
        assert!(matches!(
            doc.replace_collection(
                "rows",
                &[UICollectionRecord::new(
                    1_i64,
                    vec![UICollectionField::new("value", f64::INFINITY)],
                )],
            ),
            Err(EditorDomError::NonFiniteNumber)
        ));
        assert!(matches!(doc.resolve_state("  "), Err(EditorDomError::EmptyStateName)));
        assert!(matches!(
            target.set_state("  ", true),
            Err(EditorDomError::EmptyStateName)
        ));
        assert!(matches!(
            doc.get_element_by_id(" "),
            Err(EditorDomError::EmptyElementId)
        ));
        Ok(())
    })();
    OUTCOME.with(|held| *held.borrow_mut() = Some(outcome));
}

#[acacia_script_rs::script::editor::menu_item("Tests/Presentation Unmounted")]
fn unmounted() {
    let outcome = (|| {
        let doc = document();
        assert!(!doc.set_binding("caption", true)?);
        assert!(!doc.apply_bindings(&[UIBindingWrite::new("first", true)])?);
        assert!(!doc.replace_collection("rows", &[])?);
        assert!(!doc.apply_collection_diff("rows", &[UICollectionChange::Clear])?);
        Ok(())
    })();
    OUTCOME.with(|held| *held.borrow_mut() = Some(outcome));
}

#[derive(Clone, Copy)]
pub(super) enum Host {
    /// The UI proxy: lookups answer, writes are taken.
    Takes,
    /// Every write and state lookup is refused.
    Refuses,
    /// The canvas shows no document.
    Unmounted,
}

pub(super) fn answer(host: Host, operation: &PresentationOperation) -> serde_json::Value {
    match (host, operation) {
        (Host::Unmounted, PresentationOperation::DocumentInstance) => json!(null),
        (_, PresentationOperation::DocumentInstance) => json!(INSTANCE.value()),
        (Host::Unmounted, PresentationOperation::Root) => json!(null),
        (_, PresentationOperation::Root) => json!(entity_to_wire(element())),
        (Host::Takes, PresentationOperation::GetElement { .. }) => json!(true),
        (_, PresentationOperation::GetElement { .. }) => json!(false),
        (Host::Takes, PresentationOperation::GetElementById { .. }) => json!(entity_to_wire(element())),
        (_, PresentationOperation::GetElementById { .. }) => json!(null),
        (Host::Takes, PresentationOperation::ResolveState { .. }) => json!(5_u32),
        (_, PresentationOperation::ResolveState { .. }) => json!(null),
        (Host::Takes, PresentationOperation::Apply { .. }) => json!(Ok::<(), UICommandError>(())),
        (Host::Refuses, PresentationOperation::Apply { .. }) => {
            json!(Err::<(), _>(UICommandError::UnknownElement))
        }
        (Host::Unmounted, PresentationOperation::Apply { op }) => {
            panic!("a write reached an unmounted canvas: {op:?}")
        }
        (_, PresentationOperation::TakeEvents) => json!([]),
    }
}

/// Run the menu item in a window on a canvas, returning every non-lookup
/// presentation operation it sent.
fn sent_by(host: Host, command: &str) -> Vec<PresentationOperation> {
    let sent = Rc::new(RefCell::new(Vec::new()));
    let log = sent.clone();
    let session = EditorPluginSession::with_transport(move |request| match request {
        HostRequest::ClaimToken => Ok(json!(10)),
        HostRequest::Presentation { operation, .. } => {
            let reply = answer(host, &operation);
            if !matches!(
                operation,
                PresentationOperation::DocumentInstance
                    | PresentationOperation::Root
                    | PresentationOperation::TakeEvents
            ) {
                log.borrow_mut().push(operation);
            }
            Ok(reply)
        }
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
    sent.borrow().clone()
}

#[test]
fn writes_send_canonical_typed_dom_operations() {
    let sent = sent_by(Host::Takes, "menu:Tests/Presentation Writes");
    assert_eq!(sent.len(), 11);

    let target = entity_to_wire(element());
    assert_eq!(
        sent[0],
        PresentationOperation::Apply {
            op: EditorDomOp::SetClass {
                canvas: 1,
                element: target,
                token: "armed".into(),
                enabled: true,
            }
        }
    );
    assert_eq!(sent[1], PresentationOperation::ResolveState { name: "hot".into() });
    assert_eq!(
        sent[2],
        PresentationOperation::Apply {
            op: EditorDomOp::SetState {
                canvas: 1,
                element: target,
                name: "hot".into(),
                enabled: true,
            }
        }
    );
    assert_eq!(
        sent[3],
        PresentationOperation::Apply {
            op: EditorDomOp::SetBinding {
                canvas: 1,
                binding: UIBindingId::from_name("caption"),
                value: UIValue::Text("managed title".into()),
            }
        }
    );
    assert_eq!(
        sent[4],
        PresentationOperation::Apply {
            op: EditorDomOp::ApplyBindings {
                canvas: 1,
                writes: vec![
                    UIBindingWrite::new("first", 3_i64),
                    UIBindingWrite::new("second", "two"),
                ],
            }
        }
    );
    assert_eq!(
        sent[5],
        PresentationOperation::Apply {
            op: EditorDomOp::ReplaceCollection {
                canvas: 1,
                collection: UICollectionId::from_name("rows"),
                records: vec![row(4_i64, "four"), row("text", "text")],
            }
        }
    );
    assert_eq!(
        sent[6],
        PresentationOperation::Apply {
            op: EditorDomOp::ApplyCollectionDiff {
                canvas: 1,
                collection: UICollectionId::from_name("rows"),
                changes: vec![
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
            }
        }
    );
    assert_eq!(
        sent[7],
        PresentationOperation::Apply {
            op: EditorDomOp::SetNumber {
                canvas: 1,
                element: target,
                value: 0.5,
            }
        }
    );
    assert_eq!(
        sent[8],
        PresentationOperation::Apply {
            op: EditorDomOp::SetChecked {
                canvas: 1,
                element: target,
                value: true,
            }
        }
    );
    assert_eq!(
        sent[9],
        PresentationOperation::Apply {
            op: EditorDomOp::SetEnabled {
                canvas: 1,
                element: target,
                value: false,
            }
        }
    );
    assert_eq!(
        sent[10],
        PresentationOperation::Apply {
            op: EditorDomOp::SetHidden {
                canvas: 1,
                element: target,
                value: true,
            }
        }
    );
}

#[test]
fn a_refused_write_answers_why_and_unresolved_state_errors() {
    let sent = sent_by(Host::Refuses, "menu:Tests/Presentation Refusals");
    assert_eq!(sent.len(), 3);
}

#[test]
fn values_the_dom_cannot_carry_stop_before_the_host() {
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
