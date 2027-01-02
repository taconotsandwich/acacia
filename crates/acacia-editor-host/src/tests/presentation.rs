//! Unit tests for the editor session-thread DOM forwarder, proxy, and main-thread
//! replay (`EditorDomForwarder`, `EditorDomProxy`, `apply_editor_dom_ops`).

use acacia_core::engine::EntityBits;
use std::sync::Arc;

use acacia_console::LogLevel;
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_events::{
    EngineEventQueue, EventBlock, EventDraft, EventId, EventPhase, RETAINED_EVENT_FRAMES, entity_to_u64,
};
use acacia_ui_api::{
    UIActionModifiers, UIActionPayload, UIActionPayloadData, UIBindingId, UIBindingWrite, UICollectionChange,
    UICollectionField, UICollectionId, UICollectionKey, UICollectionRecord, UICommandError, UIEventId, UIEventPhase,
    UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerId, UIPointerType, UIValue,
};
use acacia_ui_mount::dom::ops::{get_bounding_client_rect, scroll_offset};
use acacia_ui_mount::test_support::systems::{input_canvas, node_index, settle_documents, with_canvas_mut};
use acacia_ui_mount::{
    MountedUIInstance, UIActionQueueExt, UIActionSource, UIDocumentStore, presentation_binding, presentation_checked,
    presentation_collection, presentation_enabled, presentation_hidden, presentation_number, presentation_state,
    presentation_text,
};

use super::proxy::MAX_FORWARDED_EVENTS;
use crate::presentation::{
    EditorDomForwarder, EditorDomOp, EditorDomProxy, EditorElementImage, EditorTextUnit, apply_editor_dom_ops,
};

const MARKUP: &str = concat!(
    r#"<!DOCTYPE html><html><head><template name="row">"#,
    r#"<div acacia-item-key="$key"><span acacia-bind-text="$item.label"></span></div>"#,
    r#"</template></head><body>"#,
    r#"<label id="title" acacia-bind-text="caption">initial</label>"#,
    r#"<label id="note">authored</label>"#,
    r#"<input id="gain" type="range" min="0" max="1" step="0.01" value="0.2" />"#,
    r#"<input id="mute" type="checkbox" />"#,
    r#"<button id="go">Go</button>"#,
    r#"<input id="name" type="text" value="a😀é" />"#,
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
    assert!(delivery.mounts_changed(), "initial mount reports mounts_changed");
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
    assert!(withdrawn.mounts_changed(), "withdraw reports mounts_changed");
    proxy.receive(withdrawn);
    assert!(!proxy.presents(canvas));
    assert!(!proxy.is_mounted(canvas));
    assert_eq!(proxy.root(canvas), None);
}

/// Push a primary click on `go`, the `#go` button of `canvas`.
fn push_click(world: &mut World, canvas: Entity, go: Entity) {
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
        acacia_core::engine::window_id_from_raw(1),
        UIEventId::Click.at(UIEventPhase::End),
        UIActionModifiers::NONE,
        UIActionPayload::new(UIActionPayloadData::Pointer(pointer)),
    ));
}

#[test]
fn forwarder_and_proxy_stream_canvas_events_in_order() {
    let (mut world, canvas) = mount_world();
    let mut forwarder = EditorDomForwarder::default();
    let proxy = EditorDomProxy::default();
    forwarder.present(canvas);
    proxy.receive(forwarder.forward(&world).unwrap());

    let go = proxy.get_element_by_id(canvas, "go").unwrap();
    push_click(&mut world, canvas, go);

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

    assert_eq!(
        proxy.record(EditorDomOp::SetTextContent {
            canvas: c_bits,
            element: entity_to_u64(note),
            text: "updated".into(),
        }),
        Ok(())
    );
    assert_eq!(
        proxy.record(EditorDomOp::SetClass {
            canvas: c_bits,
            element: entity_to_u64(title),
            token: "accent".into(),
            enabled: true,
        }),
        Ok(())
    );
    assert_eq!(
        proxy.record(EditorDomOp::SetState {
            canvas: c_bits,
            element: entity_to_u64(title),
            name: "armed".into(),
            enabled: true,
        }),
        Ok(())
    );
    assert_eq!(
        proxy.record(EditorDomOp::SetNumber {
            canvas: c_bits,
            element: entity_to_u64(gain),
            value: 0.75,
        }),
        Ok(())
    );
    assert_eq!(
        proxy.record(EditorDomOp::SetChecked {
            canvas: c_bits,
            element: entity_to_u64(mute),
            value: true,
        }),
        Ok(())
    );
    assert_eq!(
        proxy.record(EditorDomOp::SetEnabled {
            canvas: c_bits,
            element: entity_to_u64(mute),
            value: false,
        }),
        Ok(())
    );
    assert_eq!(
        proxy.record(EditorDomOp::SetHidden {
            canvas: c_bits,
            element: entity_to_u64(gain),
            value: true,
        }),
        Ok(())
    );
    assert_eq!(
        proxy.record(EditorDomOp::SetBinding {
            canvas: c_bits,
            binding: UIBindingId::from_name("caption"),
            value: UIValue::Text("bound".into()),
        }),
        Ok(())
    );
    assert_eq!(
        proxy.record(EditorDomOp::ApplyBindings {
            canvas: c_bits,
            writes: vec![UIBindingWrite::new("caption", "bound twice")],
        }),
        Ok(())
    );
    assert_eq!(
        proxy.record(EditorDomOp::ReplaceCollection {
            canvas: c_bits,
            collection: UICollectionId::from_name("rows"),
            records: vec![UICollectionRecord::new(
                1_i64,
                vec![UICollectionField::new("label", "first")],
            )],
        }),
        Ok(())
    );
    assert_eq!(
        proxy.record(EditorDomOp::ApplyCollectionDiff {
            canvas: c_bits,
            collection: UICollectionId::from_name("rows"),
            changes: vec![UICollectionChange::Insert {
                record: UICollectionRecord::new(2_i64, vec![UICollectionField::new("label", "second")]),
                after: Some(UICollectionKey::Integer(1)),
            }],
        }),
        Ok(())
    );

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

#[test]
fn a_recorded_image_of_every_kind_replays_onto_its_element() {
    use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
    use acacia_ui_mount::{UIImage, UIImageParts, element_image, ui_image_from_parts};

    let (mut world, canvas) = mount_world();
    let proxy = presented(&world, canvas);
    let go = proxy.get_element_by_id(canvas, "go").unwrap();
    let id = acacia_core::AssetId::new();
    let texture = |parts| Some(UIImage::from(texture_ref_from_parts(parts)));
    let kinds = [
        (EditorElementImage::Asset { id }, texture(TextureRefParts::Texture(id))),
        (
            EditorElementImage::RenderAsset { id },
            texture(TextureRefParts::RenderTexture(id)),
        ),
        (
            EditorElementImage::Runtime { handle: 7 },
            texture(TextureRefParts::RuntimeTexture(7)),
        ),
        (
            EditorElementImage::Render { handle: 8 },
            texture(TextureRefParts::RuntimeRenderTexture(8)),
        ),
        (
            EditorElementImage::Sprite { id },
            ui_image_from_parts(UIImageParts::Sprite(id)),
        ),
    ];
    for (image, shown) in kinds {
        let replay = |world: &mut World, image| {
            assert_eq!(
                proxy.record(EditorDomOp::SetImage {
                    canvas: entity_to_u64(canvas),
                    element: entity_to_u64(go),
                    image,
                }),
                Ok(())
            );
            logged(LogLevel::Error, || apply_editor_dom_ops(world, &proxy.take_recorded()))
        };
        let refused = replay(&mut world, image);
        assert_eq!(element_image(&world, canvas, go), shown.unwrap_or(UIImage::nil()));
        match shown {
            Some(_) => assert!(refused.is_empty(), "{refused:?}"),
            None => assert!(
                refused[0].ends_with("a sprite needs the 2D rendering package"),
                "{refused:?}"
            ),
        }
        assert!(replay(&mut world, EditorElementImage::Nil).is_empty());
        assert_eq!(element_image(&world, canvas, go), UIImage::nil());
    }
}

#[test]
fn rgba8_element_images_interleave_with_ui_images_validate_and_free_dynamic_sources() {
    use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
    use acacia_ui_mount::test_support::dynamic_image_source_count;
    use acacia_ui_mount::{UIElementImages, UIImage, element_image, ui_element_image_system};

    let (mut world, canvas) = mount_world();
    let proxy = presented(&world, canvas);
    let go = proxy.get_element_by_id(canvas, "go").unwrap();
    let c_bits = entity_to_u64(canvas);
    let e_bits = entity_to_u64(go);
    let id = acacia_core::AssetId::new();
    let catalog_ui = UIImage::from(texture_ref_from_parts(TextureRefParts::Texture(id)));

    // Invalid RGBA8 payloads are refused on the session thread before replay.
    for invalid in [
        EditorElementImage::Rgba8 {
            width: 0,
            height: 1,
            pixels: Vec::new(),
        },
        EditorElementImage::Rgba8 {
            width: 4097,
            height: 1,
            pixels: vec![0_u8; 4097 * 4],
        },
        EditorElementImage::Rgba8 {
            width: 2,
            height: 2,
            pixels: vec![0_u8; 12],
        },
    ] {
        assert_eq!(
            proxy.record(EditorDomOp::SetImage {
                canvas: c_bits,
                element: e_bits,
                image: invalid,
            }),
            Err(UICommandError::WrongValueKind)
        );
    }
    assert!(proxy.take_recorded().is_empty());

    // Order 1: UIImage -> EditorImage::Rgba8 -> last call wins (Rgba8).
    let pixels = vec![12_u8, 34, 56, 255, 78, 90, 112, 255];
    assert_eq!(
        proxy.record(EditorDomOp::SetImage {
            canvas: c_bits,
            element: e_bits,
            image: EditorElementImage::Asset { id },
        }),
        Ok(())
    );
    assert_eq!(
        proxy.record(EditorDomOp::SetImage {
            canvas: c_bits,
            element: e_bits,
            image: EditorElementImage::Rgba8 {
                width: 2,
                height: 1,
                pixels: pixels.clone(),
            },
        }),
        Ok(())
    );
    let refused = logged(LogLevel::Error, || {
        apply_editor_dom_ops(&mut world, &proxy.take_recorded())
    });
    assert!(refused.is_empty(), "{refused:?}");
    let rev1 = world
        .resource::<UIElementImages>()
        .rgba8(canvas, go)
        .expect("Rgba8 must win when recorded after Asset")
        .3;
    assert_eq!(dynamic_image_source_count(&world), 1);
    assert_eq!(element_image(&world, canvas, go), UIImage::nil());

    // Replaying identical RGBA8 bytes keeps revision unchanged (no GPU re-upload).
    assert_eq!(
        proxy.record(EditorDomOp::SetImage {
            canvas: c_bits,
            element: e_bits,
            image: EditorElementImage::Rgba8 {
                width: 2,
                height: 1,
                pixels: pixels.clone(),
            },
        }),
        Ok(())
    );
    apply_editor_dom_ops(&mut world, &proxy.take_recorded());
    assert_eq!(world.resource::<UIElementImages>().rgba8(canvas, go).unwrap().3, rev1);

    // Order 2: EditorImage::Rgba8 -> UIImage -> last call wins (Asset), freeing dynamic source.
    assert_eq!(
        proxy.record(EditorDomOp::SetImage {
            canvas: c_bits,
            element: e_bits,
            image: EditorElementImage::Asset { id },
        }),
        Ok(())
    );
    apply_editor_dom_ops(&mut world, &proxy.take_recorded());
    assert_eq!(element_image(&world, canvas, go), catalog_ui);
    assert!(world.resource::<UIElementImages>().rgba8(canvas, go).is_none());
    assert_eq!(dynamic_image_source_count(&world), 0);

    // Unmounting the canvas (window close, script reload, session restart) returns source count to 0.
    assert_eq!(
        proxy.record(EditorDomOp::SetImage {
            canvas: c_bits,
            element: e_bits,
            image: EditorElementImage::Rgba8 {
                width: 2,
                height: 1,
                pixels,
            },
        }),
        Ok(())
    );
    apply_editor_dom_ops(&mut world, &proxy.take_recorded());
    assert_eq!(dynamic_image_source_count(&world), 1);
    UIDocumentStore::unmount(&mut world, canvas);
    ui_element_image_system(&mut world);
    assert_eq!(dynamic_image_source_count(&world), 0);
}

/// A page that scrolls, with a box in it.
const SCROLLED: &str = concat!(
    r#"<!DOCTYPE html><html><head><style>"#,
    r#"html, body { margin: 0; padding: 0; width: 100%; height: 100%; }"#,
    r#"#page { width: 200px; height: 100px; overflow: auto; }"#,
    r#"#box { width: 40px; height: 20px; } #tall { height: 400px; }"#,
    r#"</style></head><body><div id="page"><div id="box">text</div><div id="tall"></div></div></body></html>"#,
);

/// [`SCROLLED`] laid out on a window and presented, with a proxy that has
/// what the first forward sent.
fn presented_page() -> (World, Entity, EditorDomForwarder, EditorDomProxy) {
    let (mut world, canvas) = input_canvas(SCROLLED, 400, 300);
    settle_frame(&mut world);
    let mut forwarder = EditorDomForwarder::default();
    let proxy = EditorDomProxy::default();
    forwarder.present(canvas);
    proxy.receive(forwarder.forward(&world).expect("the page is sent"));
    (world, canvas, forwarder, proxy)
}

fn settle_frame(world: &mut World) {
    settle_documents(world);
    acacia_ui_mount::systems::ui_semantics_system(world);
}

fn scroll_page(world: &mut World, canvas: Entity, down: f32) {
    let page = node_index(world, canvas, "#page");
    with_canvas_mut(world, canvas, |world, state| {
        acacia_ui_mount::presentation::try_presentation_set_scroll_offset(
            world,
            state,
            None,
            canvas,
            page,
            [0.0, down],
        )
        .expect("the page scrolls");
    });
}

#[test]
fn the_proxy_answers_where_an_element_is_as_its_world_does() {
    let (mut world, canvas, mut forwarder, proxy) = presented_page();
    let page = node_index(&world, canvas, "#page");
    let boxed = node_index(&world, canvas, "#box");
    let agrees = |world: &World, proxy: &EditorDomProxy| {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).expect("the canvas mounts");
        for element in [page, boxed] {
            let rect = get_bounding_client_rect(world, state, element);
            assert!(rect.is_ok(), "the element is laid out");
            assert_eq!(proxy.get_bounding_client_rect(canvas, element), rect);
            assert_eq!(proxy.get_bounding_client_rect(Entity::PLACEHOLDER, element), rect);
            assert_eq!(
                proxy.scroll_offset(canvas, element),
                scroll_offset(world, state, element)
            );
        }
    };
    agrees(&world, &proxy);

    scroll_page(&mut world, canvas, 25.0);
    settle_frame(&mut world);
    proxy.receive(forwarder.forward_canvases(&world).expect("a scroll is sent"));
    assert_eq!(proxy.scroll_offset(canvas, page), Ok([0.0, 25.0]));
    assert_eq!(
        proxy.get_bounding_client_rect(canvas, boxed).map(|rect| rect.y),
        Ok(-25.0)
    );
    agrees(&world, &proxy);

    let missing = Entity::new(999, 99);
    assert_eq!(
        proxy.get_bounding_client_rect(canvas, missing),
        Err(UICommandError::UnknownElement)
    );
    assert_eq!(
        proxy.scroll_offset(canvas, missing),
        Err(UICommandError::UnknownElement)
    );
}

#[test]
fn an_element_no_layout_placed_has_no_box_on_the_session_thread() {
    let (world, canvas) = mount_world();
    let mut forwarder = EditorDomForwarder::default();
    let proxy = EditorDomProxy::default();
    forwarder.present(canvas);
    proxy.receive(forwarder.forward(&world).expect("the document is sent"));
    let go = proxy.get_element_by_id(canvas, "go").expect("authored id");
    assert_eq!(
        proxy.get_bounding_client_rect(canvas, go),
        Err(UICommandError::WrongValueKind)
    );
    assert_eq!(proxy.scroll_offset(canvas, go), Ok([0.0, 0.0]));
}

#[test]
fn a_window_that_stays_where_it_is_sends_nothing() {
    let (mut world, canvas, mut forwarder, _proxy) = presented_page();
    settle_frame(&mut world);
    assert!(
        forwarder.forward_canvases(&world).is_none(),
        "a frame that changes nothing"
    );

    let boxed = node_index(&world, canvas, "#box");
    with_canvas_mut(&mut world, canvas, |world, state| {
        acacia_ui_mount::dom::style::set_inline_style_property(world, state, boxed, "color", "red")
            .expect("the style is set");
    });
    settle_frame(&mut world);
    assert!(
        forwarder.forward_canvases(&world).is_none(),
        "a repaint moves no element"
    );

    with_canvas_mut(&mut world, canvas, |world, state| {
        acacia_ui_mount::dom::style::set_inline_style_property(world, state, boxed, "transform", "translate(5px, 0)")
            .expect("the style is set");
    });
    settle_frame(&mut world);
    assert!(
        forwarder.forward_canvases(&world).is_some(),
        "a transform moves an element"
    );
    assert!(forwarder.forward_canvases(&world).is_none(), "and is sent once");
}

#[test]
fn positions_leave_the_events_to_the_forward_that_carries_them() {
    let (mut world, canvas, mut forwarder, _proxy) = presented_page();
    let page = node_index(&world, canvas, "#page");
    assert!(world.resource_mut::<EngineEventQueue>().push_ui_action(
        canvas,
        UIActionSource {
            node: page,
            ..Default::default()
        },
        acacia_core::engine::window_id_from_raw(1),
        UIEventId::Scroll.at(UIEventPhase::End),
        UIActionModifiers::NONE,
        UIActionPayload::new(UIActionPayloadData::None),
    ));
    assert!(forwarder.forward_canvases(&world).is_none());
    let delivery = forwarder.forward(&world).expect("the event is still to send");
    assert_eq!(delivery.events().len(), 1);
}

/// A proxy that has been sent `canvas` of `world`.
fn presented(world: &World, canvas: Entity) -> EditorDomProxy {
    let mut forwarder = EditorDomForwarder::default();
    let proxy = EditorDomProxy::default();
    forwarder.present(canvas);
    proxy.receive(forwarder.forward(world).expect("the canvas is sent"));
    proxy
}

/// The messages `run` logs at `level`, as the editor Console shows them.
fn logged(level: LogLevel, run: impl FnOnce()) -> Vec<String> {
    use tracing_subscriber::layer::SubscriberExt;
    let (sender, logs) = acacia_console::LogCollector::channel();
    let subscriber = tracing_subscriber::registry().with(acacia_console::ConsoleTracingLayer::new(sender));
    acacia_tracing_test_support::with_subscriber(subscriber, run);
    logs.drain(100)
        .into_iter()
        .filter(|entry| entry.level == level)
        .map(|entry| entry.message.to_string())
        .collect()
}

/// Push a click of `canvas` with no payload, which the session thread cannot
/// decode.
fn push_undecodable(world: &mut World, canvas: Entity) {
    let draft = EventDraft {
        source_entity: canvas,
        ..EventDraft::new(EventId(EventBlock::UI + UIEventId::Click as u16), EventPhase::End)
    };
    assert!(world.resource_mut::<EngineEventQueue>().push(draft).is_some());
}

#[test]
fn a_full_proxy_drops_its_oldest_events_with_a_warning_that_counts_them() {
    let (mut world, canvas) = mount_world();
    let mut forwarder = EditorDomForwarder::default();
    let proxy = EditorDomProxy::default();
    forwarder.present(canvas);
    proxy.receive(forwarder.forward(&world).unwrap());
    for _ in 0..MAX_FORWARDED_EVENTS + 3 {
        push_undecodable(&mut world, canvas);
    }
    let delivery = forwarder.forward(&world).expect("the events are forwarded");
    let sequences: Vec<u64> = delivery.events().iter().map(|event| event.sequence).collect();
    assert_eq!(sequences.len(), MAX_FORWARDED_EVENTS + 3);

    let warnings = logged(LogLevel::Warning, || proxy.receive(delivery));
    assert_eq!(
        warnings,
        [format!(
            "3 UI events were dropped, oldest first: the editor session thread holds at most \
             {MAX_FORWARDED_EVENTS} undelivered"
        )]
    );
    let kept: Vec<u64> = proxy
        .take_event_wire(canvas)
        .iter()
        .map(|event| event.sequence)
        .collect();
    assert_eq!(kept, sequences[3..]);
}

#[test]
fn events_the_proxy_cannot_decode_are_dropped_with_a_warning_that_counts_them() {
    let (mut world, canvas) = mount_world();
    let mut forwarder = EditorDomForwarder::default();
    let proxy = EditorDomProxy::default();
    forwarder.present(canvas);
    proxy.receive(forwarder.forward(&world).unwrap());
    let go = proxy.get_element_by_id(canvas, "go").unwrap();
    push_undecodable(&mut world, canvas);
    push_click(&mut world, canvas, go);
    push_undecodable(&mut world, canvas);
    proxy.receive(forwarder.forward(&world).expect("the events are forwarded"));

    let mut events = Vec::new();
    let warnings = logged(LogLevel::Warning, || events = proxy.take_events(canvas));
    assert_eq!(
        warnings,
        [format!(
            "2 UI events of canvas {canvas:?} were dropped: they could not be decoded (the first: UI codec payload \
             truncated)"
        )]
    );
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].authored_id(), "go");
}

#[test]
fn ui_events_retired_before_they_are_forwarded_are_named_in_the_warning() {
    let (mut world, canvas) = mount_world();
    let mut forwarder = EditorDomForwarder::default();
    forwarder.present(canvas);
    forwarder.forward(&world).expect("the canvas is sent");
    let first = world.resource::<EngineEventQueue>().next_cursor();
    push_undecodable(&mut world, canvas);
    push_undecodable(&mut world, canvas);
    for _ in 0..RETAINED_EVENT_FRAMES {
        world.resource_mut::<EngineEventQueue>().begin_frame();
    }
    let oldest = world.resource::<EngineEventQueue>().oldest_cursor();
    assert!(oldest > first + 1, "both events retired");

    let warnings = logged(LogLevel::Warning, || assert!(forwarder.forward(&world).is_none()));
    assert_eq!(
        warnings,
        [format!(
            "UI events retired before they were forwarded to the editor session thread cursor={first} \
             oldest={oldest}"
        )]
    );
}

#[test]
fn a_write_the_window_cannot_take_is_refused_on_the_session_thread() {
    let (world, canvas) = mount_world();
    let proxy = presented(&world, canvas);
    let c_bits = entity_to_u64(canvas);
    let note = entity_to_u64(proxy.get_element_by_id(canvas, "note").unwrap());
    let text = |canvas, element| EditorDomOp::SetTextContent {
        canvas,
        element,
        text: "updated".into(),
    };
    let binding = |name, value| EditorDomOp::SetBinding {
        canvas: c_bits,
        binding: UIBindingId::from_name(name),
        value,
    };
    let rows = |name, records| EditorDomOp::ReplaceCollection {
        canvas: c_bits,
        collection: UICollectionId::from_name(name),
        records,
    };
    let row = |field| UICollectionRecord::new(1_i64, vec![UICollectionField::new(field, "text")]);
    let gone = entity_to_u64(Entity::new(999, 99));

    let refused = [
        (text(c_bits, gone), UICommandError::UnknownElement),
        (text(0, gone), UICommandError::UnknownElement),
        (
            EditorDomOp::Focus {
                canvas: c_bits,
                element: gone,
            },
            UICommandError::UnknownElement,
        ),
        (
            EditorDomOp::SetNumber {
                canvas: c_bits,
                element: note,
                value: f64::NAN,
            },
            UICommandError::WrongValueKind,
        ),
        (
            EditorDomOp::SetScrollOffset {
                canvas: c_bits,
                element: note,
                offset: [0.0, f32::INFINITY],
            },
            UICommandError::WrongValueKind,
        ),
        (
            binding("missing", UIValue::Text("text".into())),
            UICommandError::UnknownBinding,
        ),
        (
            binding("caption", UIValue::Boolean(true)),
            UICommandError::WrongValueKind,
        ),
        (rows("missing", Vec::new()), UICommandError::UnknownCollection),
        (rows("rows", vec![row("other")]), UICommandError::UnknownField),
        (
            rows("rows", vec![row("label"), row("label")]),
            UICommandError::DuplicateKey,
        ),
        (
            EditorDomOp::ApplyCollectionDiff {
                canvas: c_bits,
                collection: UICollectionId::from_name("missing"),
                changes: vec![UICollectionChange::Clear],
            },
            UICommandError::UnknownCollection,
        ),
    ];
    for (op, error) in refused {
        assert_eq!(proxy.record(op.clone()), Err(error), "{op:?}");
    }
    assert!(proxy.take_recorded().is_empty(), "a refused write is not replayed");

    assert_eq!(proxy.record(text(c_bits, note)), Ok(()));
    assert_eq!(proxy.record(text(0, note)), Ok(()));
    assert_eq!(proxy.record(text(entity_to_u64(Entity::new(998, 1)), gone)), Ok(()));
    assert_eq!(
        proxy.take_recorded().len(),
        3,
        "a canvas this thread has not been told of is the main thread's to judge"
    );
}

#[test]
fn a_recorded_selection_lands_on_the_same_characters_in_either_unit() {
    let (mut world, canvas) = mount_world();
    let proxy = presented(&world, canvas);
    let name = proxy.get_element_by_id(canvas, "name").unwrap();
    for (unit, anchor, focus) in [(EditorTextUnit::Utf8, 5, 1), (EditorTextUnit::Utf16, 3, 4)] {
        let op = EditorDomOp::SetTextSelection {
            canvas: entity_to_u64(canvas),
            element: entity_to_u64(name),
            anchor,
            focus,
            unit,
        };
        assert_eq!(proxy.record(op), Ok(()));
        apply_editor_dom_ops(&mut world, &proxy.take_recorded());
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        let expected = match unit {
            EditorTextUnit::Utf8 => (5, 1),
            EditorTextUnit::Utf16 => (5, 7),
        };
        assert_eq!(
            acacia_ui_mount::presentation_text_selection(&world, state, name),
            Ok(expected),
            "{unit:?}"
        );
    }
}

#[test]
fn a_write_refused_at_replay_is_logged_and_leaves_the_others_to_land() {
    let (mut world, canvas) = mount_world();
    let proxy = presented(&world, canvas);
    let c_bits = entity_to_u64(canvas);
    let note = proxy.get_element_by_id(canvas, "note").unwrap();
    let ops = [
        EditorDomOp::SetChecked {
            canvas: c_bits,
            element: entity_to_u64(note),
            value: true,
        },
        EditorDomOp::ApplyCollectionDiff {
            canvas: c_bits,
            collection: UICollectionId::from_name("rows"),
            changes: vec![UICollectionChange::Remove(UICollectionKey::Integer(7))],
        },
        EditorDomOp::SetTextContent {
            canvas: c_bits,
            element: entity_to_u64(note),
            text: "updated".into(),
        },
    ];
    for op in ops {
        assert_eq!(proxy.record(op), Ok(()));
    }
    let messages = logged(LogLevel::Error, || {
        apply_editor_dom_ops(&mut world, &proxy.take_recorded())
    });
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(
        messages[0].starts_with(r#"UI write setChecked on <label id="note"> in "#),
        "{messages:?}"
    );
    assert!(
        messages[1].starts_with("UI write applyCollectionDiff in "),
        "{messages:?}"
    );
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(presentation_text(&world, state, note).unwrap(), "updated");
}

#[test]
fn a_write_refused_at_replay_reports_its_surface_owner() {
    use crate::session_thread::{EditorOverlayCanvases, EditorSettingsPageCanvas, EditorWindowCanvases};

    let (mut world, canvas) = mount_world();
    let proxy = presented(&world, canvas);
    let c_bits = entity_to_u64(canvas);
    let note = entity_to_u64(proxy.get_element_by_id(canvas, "note").unwrap());
    let refused_op = || EditorDomOp::SetChecked {
        canvas: c_bits,
        element: note,
        value: true,
    };

    world.insert_resource(EditorWindowCanvases([("fixture.palette".into(), canvas)].into()));
    assert_eq!(proxy.record(refused_op()), Ok(()));
    let messages = logged(LogLevel::Error, || {
        apply_editor_dom_ops(&mut world, &proxy.take_recorded())
    });
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(
        messages[0].contains("editor window 'fixture.palette'"),
        "window owner must be named in replay refusal: {messages:?}"
    );

    for inspector_id in [
        "component-editor:a|script://GameAssembly/Game.Turret",
        "field-drawer:a|script://GameAssembly/Game.Turret|Range",
    ] {
        world.insert_resource(EditorWindowCanvases([(inspector_id.into(), canvas)].into()));
        assert_eq!(proxy.record(refused_op()), Ok(()));
        let messages = logged(LogLevel::Error, || {
            apply_editor_dom_ops(&mut world, &proxy.take_recorded())
        });
        assert_eq!(messages.len(), 1, "{messages:?}");
        assert!(
            messages[0].contains(&format!("inspector GUI '{inspector_id}'")),
            "inspector GUI owner must be named in replay refusal: {messages:?}"
        );
        assert!(
            !messages[0].contains("editor window"),
            "inspector GUI must not be reported as an editor window: {messages:?}"
        );
    }

    world.insert_resource(EditorWindowCanvases::default());
    world.insert_resource(EditorOverlayCanvases(
        [("world".into(), [("fixture.stats".into(), canvas)].into())].into(),
    ));
    assert_eq!(proxy.record(refused_op()), Ok(()));
    let messages = logged(LogLevel::Error, || {
        apply_editor_dom_ops(&mut world, &proxy.take_recorded())
    });
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(
        messages[0].contains("editor overlay 'fixture.stats' in viewport 'world'"),
        "overlay owner must be named in replay refusal: {messages:?}"
    );

    world.insert_resource(EditorOverlayCanvases::default());
    world.insert_resource(EditorSettingsPageCanvas(Some((4, canvas))));
    assert_eq!(proxy.record(refused_op()), Ok(()));
    let messages = logged(LogLevel::Error, || {
        apply_editor_dom_ops(&mut world, &proxy.take_recorded())
    });
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(
        messages[0].contains("editor settings page 4"),
        "settings page owner must be named in replay refusal: {messages:?}"
    );
}
