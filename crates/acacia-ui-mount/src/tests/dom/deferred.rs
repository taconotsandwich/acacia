//! What a document that queues its writes answers at the call, and what it
//! logs of the ones refused when they run.

use std::cell::RefCell;
use std::sync::{Arc, Mutex};

use acacia_core::Entity;
use acacia_ecs::{World, WorldAccess};
use acacia_ui_api::{
    UIBindingId, UIBindingWrite, UICollectionChange, UICollectionField, UICollectionId, UICollectionKey,
    UICollectionRecord, UICommandError, UIEvent, UITextRange, UIValue,
};
use glam::Vec2;
use tracing::field::{Field, Visit};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

use super::mount_world;
use crate::dom::{DeferredDomOp, Document, Element, UICollectionRow, UICollectionRows};
use crate::engine::{document_deferred, document_from_world, set_element_number};

const MARKUP: &str = r#"<!DOCTYPE html><html><head><template name="row">
<div acacia-item-key="$key"><span id="cell" acacia-bind-text="$item.label"></span></div>
</template></head><body>
<label id="title" acacia-bind-text="caption">initial</label>
<div id="panel"><span id="inner">inner</span></div>
<input id="gain" type="range" min="0" max="1" step="0.01" value="0.2" />
<canvas id="graph"></canvas>
<acacia-list-view id="rows" acacia-items="rows" acacia-item-template="row"></acacia-list-view>
<div id="cells" acacia-items="cells" acacia-item-template="row"></div>
</body></html>"#;

thread_local! {
    static QUEUED: RefCell<Vec<DeferredDomOp>> = const { RefCell::new(Vec::new()) };
}

fn push(_reserved: Vec<Entity>, op: DeferredDomOp) {
    QUEUED.with(|queued| queued.borrow_mut().push(op));
}

fn queued() -> Vec<DeferredDomOp> {
    QUEUED.with(|queued| queued.take())
}

fn deferred(world: &World, canvas: Entity) -> Document<'_> {
    document_deferred(WorldAccess::from_shared(world), canvas, push)
}

/// Every message logged for UI writes.
#[derive(Clone, Default)]
struct Logged(Arc<Mutex<Vec<String>>>);

impl<S: tracing::Subscriber> Layer<S> for Logged {
    fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
        struct Message(String);
        impl Visit for Message {
            fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
                if field.name() == "message" {
                    self.0 = format!("{value:?}");
                }
            }
        }
        if event.metadata().target() == "acacia_ui::dom" {
            let mut message = Message(String::new());
            event.record(&mut message);
            self.0.lock().unwrap().push(message.0);
        }
    }
}

/// What `run` logs of refused UI writes.
fn logged(run: impl FnOnce()) -> Vec<String> {
    let log = Logged::default();
    let subscriber = tracing_subscriber::registry().with(log.clone());
    acacia_tracing_test_support::with_subscriber(subscriber, run);
    log.0.lock().unwrap().clone()
}

fn element<'a, 'w>(doc: &'a Document<'w>, id: &str) -> Element<'a, 'w> {
    doc.get_element_by_id(id).expect(id)
}

fn record(key: i64, field: &str) -> UICollectionRecord {
    UICollectionRecord::new(key, vec![UICollectionField::new(field, "text")])
}

#[test]
fn a_queued_write_answers_what_is_certain_at_the_call() {
    let (world, canvas) = mount_world(MARKUP);
    let doc = deferred(&world, canvas);
    let caption = UIBindingId::from_name("caption");
    let missing = UIBindingId::from_name("missing");
    let rows = UICollectionId::from_name("rows");

    assert_eq!(
        doc.set_binding(missing, UIValue::Text("text".into())),
        Err(UICommandError::UnknownBinding)
    );
    assert_eq!(
        doc.set_binding(caption, UIValue::Boolean(true)),
        Err(UICommandError::WrongValueKind)
    );
    assert_eq!(
        doc.apply_bindings(&[
            UIBindingWrite::new("caption", "text"),
            UIBindingWrite::new("missing", "text")
        ]),
        Err(UICommandError::UnknownBinding)
    );
    assert_eq!(
        doc.replace_collection(UICollectionId::from_name("missing"), &[]),
        Err(UICommandError::UnknownCollection)
    );
    assert_eq!(
        doc.replace_collection(rows, &[record(1, "label"), record(1, "label")]),
        Err(UICommandError::DuplicateKey)
    );
    assert_eq!(
        doc.replace_collection(
            rows,
            &[UICollectionRecord {
                parent: Some(UICollectionKey::Integer(9)),
                ..record(1, "label")
            }]
        ),
        Err(UICommandError::MissingKey)
    );
    assert_eq!(
        doc.apply_collection_diff(
            rows,
            &[UICollectionChange::Update {
                key: 1_i64.into(),
                fields: vec![UICollectionField::new("other", "text")],
            }],
        ),
        Err(UICommandError::UnknownField)
    );
    assert_eq!(
        set_element_number(&element(&doc, "gain"), f64::NAN),
        Err(UICommandError::WrongValueKind)
    );
    assert_eq!(
        element(&doc, "gain").set_value_as_number(Some(f64::INFINITY)),
        Err(UICommandError::WrongValueKind)
    );
    assert_eq!(
        element(&doc, "panel").set_scroll_offset(Vec2::new(f32::NAN, 0.0)),
        Err(UICommandError::WrongValueKind)
    );
    assert_eq!(
        element(&doc, "gain").set_selected_index(Some(-1)),
        Err(UICommandError::WrongValueKind)
    );
    assert_eq!(
        element(&doc, "rows").set_selected_keys(&[1_i64.into(), 1_i64.into()]),
        Err(UICommandError::WrongValueKind)
    );
    let range = |start, end| UITextRange {
        start,
        end,
        class: "hot".into(),
    };
    assert_eq!(
        element(&doc, "title").set_text_ranges(&[range(3, 5), range(0, 2)]),
        Err(UICommandError::WrongValueKind)
    );
    assert_eq!(
        element(&doc, "panel").replace_draw_list(&[]),
        Err(UICommandError::WrongValueKind)
    );
    assert!(queued().is_empty(), "a refused write is not queued");

    assert_eq!(doc.set_binding(caption, UIValue::Text("text".into())), Ok(true));
    assert_eq!(doc.replace_collection(rows, &[record(1, "label")]), Ok(true));
    assert_eq!(element(&doc, "graph").replace_draw_list(&[]), Ok(true));
    assert_eq!(queued().len(), 3);
}

#[test]
fn a_queued_write_answers_for_the_elements_it_names() {
    let (mut world, canvas) = mount_world(MARKUP);
    let unmounted = world.reserve_entity();
    let doc = deferred(&world, canvas);
    let gone = Element {
        doc: &doc,
        entity: Entity::PLACEHOLDER,
    };
    assert_eq!(gone.set_text_content("text"), Err(UICommandError::UnknownElement));
    assert_eq!(gone.focus(), Err(UICommandError::UnknownElement));

    let nowhere = deferred(&world, unmounted);
    assert_eq!(
        nowhere.set_binding(UIBindingId::from_name("caption"), UIValue::Text("text".into())),
        Err(UICommandError::UnknownElement)
    );
    assert_eq!(nowhere.clear_focus(), Err(UICommandError::UnknownElement));
    assert!(queued().is_empty(), "a refused write is not queued");

    let panel = element(&doc, "panel");
    assert_eq!(element(&doc, "inner").set_text_content("text"), Ok(true));
    assert_eq!(panel.focus(), Ok(true));
    assert_eq!(queued().len(), 2, "an element in the document takes writes");
}

#[test]
fn queued_focus_and_events_answer_success_and_log_what_refuses_them() {
    let (mut world, canvas) = mount_world(MARKUP);
    let writes = {
        let doc = deferred(&world, canvas);
        let panel = element(&doc, "panel");
        assert_eq!(panel.focus(), Ok(true));
        assert_eq!(panel.dispatch_event(&mut UIEvent::new("ping", true, true)), Ok(true));
        queued()
    };
    assert_eq!(writes.len(), 2);
    let messages = logged(|| {
        for write in writes {
            write(&mut world);
        }
    });
    assert_eq!(
        messages,
        [r#"UI write focus on <div id="panel"> in tests/document.html failed: UI property is not writable"#]
    );
}

#[test]
fn a_write_refused_when_it_runs_is_logged_with_what_failed_and_where() {
    let (mut world, canvas) = mount_world(MARKUP);
    let cells = UICollectionId::from_name("cells");
    let cell = {
        let doc = document_from_world(&mut world, canvas);
        assert_eq!(doc.replace_collection(cells, &[record(1, "label")]), Ok(true));
        let view = element(&doc, "cells");
        doc.find_collection_item(&view, &UICollectionKey::Integer(1), "cell")
            .expect("the published row holds its cell")
            .entity()
    };
    let writes = {
        let doc = deferred(&world, canvas);
        let inner = element(&doc, "inner");
        let cell = doc.get_element(cell).expect("the row is in the document");
        assert_eq!(inner.set_checked(true), Ok(true));
        assert_eq!(doc.replace_collection(cells, &[]), Ok(true));
        assert_eq!(cell.set_text_content("late"), Ok(true));
        assert_eq!(
            doc.apply_collection_diff(
                UICollectionId::from_name("rows"),
                &[UICollectionChange::Remove(7_i64.into())],
            ),
            Ok(true)
        );
        queued()
    };
    let messages = logged(|| {
        for write in writes {
            write(&mut world);
        }
    });
    let told = [
        r#"UI write set_checked on <span id="inner"> in tests/document.html failed: "#.to_owned(),
        format!("UI write set_text_content on {cell:?}, which is gone, in tests/document.html failed: "),
        "UI write apply_collection_diff in tests/document.html failed: ".to_owned(),
    ];
    assert_eq!(messages.len(), told.len(), "{messages:?}");
    for (message, told) in messages.iter().zip(told) {
        assert!(message.starts_with(&told), "{message:?} tells {told:?}");
    }
}

#[test]
fn published_rows_the_document_refuses_are_logged_once() {
    let (mut world, canvas) = mount_world(MARKUP);
    let mut rows = UICollectionRows::default();
    let twice = || vec![UICollectionRow::new("one").text("label", "text"); 2];
    let messages = logged(|| {
        let doc = document_from_world(&mut world, canvas);
        assert!(!rows.publish(&doc, "rows", twice()));
        assert!(!rows.publish(&doc, "rows", twice()));
    });
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains(r#""rows""#), "{messages:?}");
}
