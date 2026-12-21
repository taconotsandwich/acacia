//! Unit tests for the editor session-thread DOM forwarder, proxy, and main-thread
//! replay (`EditorDomForwarder`, `EditorDomProxy`, `apply_editor_dom_ops`).

use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_events::{EngineEventQueue, entity_to_u64};
use acacia_ui_api::{
    UIActionModifiers, UIActionPayload, UIActionPayloadData, UIBindingId, UIBindingWrite, UICollectionChange,
    UICollectionField, UICollectionId, UICollectionKey, UICollectionRecord, UIEventId, UIEventPhase, UIPointerButton,
    UIPointerButtons, UIPointerFacts, UIPointerId, UIPointerType, UIValue,
};
use acacia_ui_mount::{
    MountedUIInstance, UIActionQueueExt, UIActionSource, UIDocumentStore, presentation_binding, presentation_checked,
    presentation_collection, presentation_enabled, presentation_hidden, presentation_number, presentation_state,
    presentation_text,
};

use crate::presentation::{EditorDomForwarder, EditorDomOp, EditorDomProxy, apply_editor_dom_ops};

const MARKUP: &str = concat!(
    r#"<!DOCTYPE html><html><head><template name="row">"#,
    r#"<div acacia-item-key="$key"><span acacia-bind-text="$item.label"></span></div>"#,
    r#"</template></head><body>"#,
    r#"<label id="title" acacia-bind-text="caption">initial</label>"#,
    r#"<label id="note">authored</label>"#,
    r#"<input id="gain" type="range" min="0" max="1" step="0.01" value="0.2" />"#,
    r#"<input id="mute" type="checkbox" />"#,
    r#"<button id="go">Go</button>"#,
    r#"<acacia-list-view id="rows" acacia-items="rows" acacia-item-template="row"></acacia-list-view>"#,
    r#"</body></html>"#,
);

fn mount_world() -> (World, Entity) {
    let mut world = World::new();
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(EngineEventQueue::new());
    let canvas = world.spawn();
    let doc = Arc::new(acacia_editor_test_support::ui_documents::document(MARKUP));
    let instance = MountedUIInstance::mount(&mut world, canvas, doc, None);
    world.resource_mut::<UIDocumentStore>().insert(canvas, instance);
    (world, canvas)
}

#[test]
fn forwarder_and_proxy_track_mount_metadata_withdraw_and_remount() {
    let (world, canvas) = mount_world();
    let mut forwarder = EditorDomForwarder::default();
    let proxy = EditorDomProxy::default();

    assert!(!proxy.presents(canvas));
    assert!(!proxy.is_mounted(canvas));
    assert!(forwarder.forward(&world).is_some());

    forwarder.present(canvas);
    let delivery = forwarder.forward(&world).expect("present triggers delivery");
    proxy.receive(delivery);

    assert!(proxy.presents(canvas));
    assert!(proxy.is_mounted(canvas));
    assert!(proxy.document_instance(canvas).is_some());
    let root = proxy.root(canvas).expect("root forwarded");
    let title = proxy.get_element_by_id(canvas, "title").expect("title forwarded");
    assert!(proxy.get_element(canvas, root));
    assert!(proxy.get_element(canvas, title));
    assert!(proxy.get_element(Entity::PLACEHOLDER, title));
    assert!(!proxy.get_element(canvas, Entity::new(999, 99)));
    assert_eq!(proxy.get_element_by_id(canvas, "missing"), None);

    assert!(forwarder.forward(&world).is_none(), "steady state sends nothing");

    forwarder.withdraw(canvas);
    let withdrawn = forwarder.forward(&world).expect("withdraw triggers delivery");
    proxy.receive(withdrawn);
    assert!(!proxy.presents(canvas));
    assert!(!proxy.is_mounted(canvas));
    assert_eq!(proxy.root(canvas), None);
}

#[test]
fn forwarder_and_proxy_stream_canvas_events_in_order() {
    let (mut world, canvas) = mount_world();
    let mut forwarder = EditorDomForwarder::default();
    let proxy = EditorDomProxy::default();
    forwarder.present(canvas);
    proxy.receive(forwarder.forward(&world).unwrap());

    let go = proxy.get_element_by_id(canvas, "go").unwrap();
    let pointer = UIPointerFacts {
        pointer: UIPointerId::new(1),
        pointer_type: UIPointerType::Mouse,
        button: UIPointerButton::Primary,
        buttons: UIPointerButtons::PRIMARY,
        window_x: 12.0,
        window_y: 24.0,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: 1.0,
        click_count: 1,
    };
    assert!(world.resource_mut::<EngineEventQueue>().push_ui_action(
        canvas,
        UIActionSource {
            node: go,
            authored_id: "go".into(),
            ..Default::default()
        },
        1,
        UIEventId::Click.at(UIEventPhase::End),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Pointer(pointer)),
    ));

    let delivery = forwarder.forward(&world).expect("click forwarded");
    assert_eq!(delivery.events().len(), 1);
    proxy.receive(delivery);

    let events = proxy.take_events(canvas);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event_type(), "click");
    assert_eq!(events[0].target(), go);
    assert_eq!(events[0].authored_id(), "go");
    assert!(proxy.take_events(canvas).is_empty(), "drain empties queue");
}

#[test]
fn recorded_dom_ops_replay_onto_mounted_world() {
    let (mut world, canvas) = mount_world();
    let mut forwarder = EditorDomForwarder::default();
    let proxy = EditorDomProxy::default();
    forwarder.present(canvas);
    proxy.receive(forwarder.forward(&world).unwrap());

    let title = proxy.get_element_by_id(canvas, "title").unwrap();
    let note = proxy.get_element_by_id(canvas, "note").unwrap();
    let gain = proxy.get_element_by_id(canvas, "gain").unwrap();
    let mute = proxy.get_element_by_id(canvas, "mute").unwrap();
    let c_bits = entity_to_u64(canvas);

    assert!(proxy.record(EditorDomOp::SetTextContent {
        canvas: c_bits,
        element: entity_to_u64(note),
        text: "updated".into(),
    }));
    assert!(proxy.record(EditorDomOp::SetClass {
        canvas: c_bits,
        element: entity_to_u64(title),
        token: "accent".into(),
        enabled: true,
    }));
    assert!(proxy.record(EditorDomOp::SetState {
        canvas: c_bits,
        element: entity_to_u64(title),
        name: "armed".into(),
        enabled: true,
    }));
    assert!(proxy.record(EditorDomOp::SetNumber {
        canvas: c_bits,
        element: entity_to_u64(gain),
        value: 0.75,
    }));
    assert!(proxy.record(EditorDomOp::SetChecked {
        canvas: c_bits,
        element: entity_to_u64(mute),
        value: true,
    }));
    assert!(proxy.record(EditorDomOp::SetEnabled {
        canvas: c_bits,
        element: entity_to_u64(mute),
        value: false,
    }));
    assert!(proxy.record(EditorDomOp::SetHidden {
        canvas: c_bits,
        element: entity_to_u64(gain),
        value: true,
    }));
    assert!(proxy.record(EditorDomOp::SetBinding {
        canvas: c_bits,
        binding: UIBindingId::from_name("caption"),
        value: UIValue::Text("bound".into()),
    }));
    assert!(proxy.record(EditorDomOp::ApplyBindings {
        canvas: c_bits,
        writes: vec![UIBindingWrite::new("caption", "bound twice")],
    }));
    assert!(proxy.record(EditorDomOp::ReplaceCollection {
        canvas: c_bits,
        collection: UICollectionId::from_name("rows"),
        records: vec![UICollectionRecord::new(
            1_i64,
            vec![UICollectionField::new("label", "first")],
        )],
    }));
    assert!(proxy.record(EditorDomOp::ApplyCollectionDiff {
        canvas: c_bits,
        collection: UICollectionId::from_name("rows"),
        changes: vec![UICollectionChange::Insert {
            record: UICollectionRecord::new(2_i64, vec![UICollectionField::new("label", "second")]),
            after: Some(UICollectionKey::Integer(1)),
        }],
    }));

    let ops = proxy.take_recorded();
    assert_eq!(ops.len(), 11);
    assert!(proxy.take_recorded().is_empty());

    apply_editor_dom_ops(&mut world, &ops);

    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(presentation_text(&world, state, note).unwrap(), "updated");
    assert_eq!(presentation_text(&world, state, title).unwrap(), "bound twice");
    assert!(acacia_ui_mount::dom::ops::class_contains(&world, state, title, "accent").unwrap());
    assert!(presentation_state(&world, state, title, "armed").unwrap());
    assert!((presentation_number(&world, state, gain).unwrap() - 0.75).abs() < 1e-6);
    assert!(presentation_checked(&world, state, mute).unwrap());
    assert!(!presentation_enabled(&world, state, mute).unwrap());
    assert!(presentation_hidden(&world, state, gain).unwrap());
    assert_eq!(
        presentation_binding(state, UIBindingId::from_name("caption")),
        Ok(Some(acacia_ui_mount::UIBindingValue::text("bound twice".to_owned())))
    );
    assert_eq!(
        presentation_collection(state, UICollectionId::from_name("rows")).map(|items| items.len()),
        Ok(2)
    );
}
