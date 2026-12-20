use crate::action_events::UIActionQueueExt;
use acacia_core::Entity;
use acacia_events::EngineEventQueue;
use acacia_ui_api::{
    UIActionBatch, UIActionCursor, UIActionModifiers, UIActionPayload, UIActionPayloadData, UIActionReadErrorData,
    UIActionScroll, UIElementId, UIEventId, UIEventKey, UIEventPhase, UIMessage, UIPointerButton, UIPointerButtons,
    UIPointerFacts, UIPointerId, UIPointerType, UIPropertyId, UIUnitScalar, UIValue, UIValueData,
};

use super::*;

fn canvas_entity() -> Entity {
    Entity::new(1, 1)
}

fn other_entity() -> Entity {
    Entity::new(2, 1)
}

fn facts(x: f32, y: f32) -> UIPointerFacts {
    UIPointerFacts {
        pointer: UIPointerId::new(1),
        pointer_type: UIPointerType::Mouse,
        button: UIPointerButton::Primary,
        buttons: UIPointerButtons::EMPTY,
        window_x: x,
        window_y: y,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: UIUnitScalar::ZERO,
        click_count: 1,
    }
}

fn push_click(stream: &mut EngineEventQueue, canvas: Entity, node: u32) -> bool {
    stream.push_ui_action(
        canvas,
        crate::UIActionSource {
            node,
            element: UIElementId::NONE,
            ..Default::default()
        },
        0,
        UIEventId::Click.at(UIEventPhase::End),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Pointer(facts(1.0, 2.0))),
    )
}

fn push_text(stream: &mut EngineEventQueue, canvas: Entity, node: u32, text: &str) -> bool {
    let mut sink = crate::action_events::UIActionSink::new(stream);
    let Some(text) = sink.push_text(text) else {
        return false;
    };
    sink.push(
        canvas,
        crate::UIActionSource {
            node,
            element: UIElementId::NONE,
            ..Default::default()
        },
        0,
        UIEventKey::change(UIPropertyId::TEXT),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Value(UIValue::text(text))),
    )
}

/// Decode one batch message into its error and its events.
fn batch(bytes: &[u8]) -> (Option<UIActionReadErrorData>, Vec<UIActionEvent>, u64) {
    let message = UIMessage::parse(bytes).expect("a batch read is a well-formed message");
    let batch = message
        .root::<UIActionBatch>()
        .expect("the root decodes as an action batch");
    let error = batch
        .error
        .get()
        .map(|error| error.data().expect("the read error decodes"));
    let events = message.list(batch.events).expect("the events decode");
    (error, events, batch.next_cursor.value())
}

#[test]
fn reads_do_not_drain_and_a_cursor_replays_the_same_actions() {
    let mut stream = acacia_events::EngineEventQueue::new();
    assert!(push_click(&mut stream, canvas_entity(), 7));
    assert!(push_click(&mut stream, canvas_entity(), 8));

    let first = stream.read_ui_actions(UIActionCursor::new(0), None).expect("reads");
    let again = stream.read_ui_actions(UIActionCursor::new(0), None).expect("reads");
    assert_eq!(
        first, again,
        "a read never drains, so the same cursor answers the same bytes"
    );

    let (error, events, next) = batch(&first);
    assert!(error.is_none());
    assert_eq!(events.len(), 2);
    assert_eq!(next, 2, "the batch reports where the reader should resume");

    let (error, events, _) = batch(&stream.read_ui_actions(UIActionCursor::new(next), None).expect("reads"));
    assert!(error.is_none());
    assert!(events.is_empty(), "resuming at the reported cursor yields nothing new");
}

#[test]
fn a_read_narrows_to_one_canvas_without_hiding_it_from_another_reader() {
    let mut stream = acacia_events::EngineEventQueue::new();
    assert!(push_click(&mut stream, canvas_entity(), 1));
    assert!(push_click(&mut stream, other_entity(), 2));

    let (_, mine, _) = batch(
        &stream
            .read_ui_actions(UIActionCursor::new(0), Some(canvas_entity()))
            .expect("reads"),
    );
    let (_, theirs, _) = batch(
        &stream
            .read_ui_actions(UIActionCursor::new(0), Some(other_entity()))
            .expect("reads"),
    );
    let (_, all, _) = batch(&stream.read_ui_actions(UIActionCursor::new(0), None).expect("reads"));
    assert_eq!(mine.len(), 1);
    assert_eq!(theirs.len(), 1);
    assert_eq!(all.len(), 2, "narrowing one reader hides nothing from another");
}

#[test]
fn a_cursor_that_fell_out_of_retention_overruns_instead_of_going_silent() {
    let mut stream = acacia_events::EngineEventQueue::new();
    assert!(push_click(&mut stream, canvas_entity(), 1));
    for _ in 0..(UI_RETAINED_ACTION_FRAMES + 1) {
        stream.begin_frame();
        assert!(push_click(&mut stream, canvas_entity(), 2));
    }

    let (error, events, _) = batch(&stream.read_ui_actions(UIActionCursor::new(0), None).expect("reads"));
    assert!(
        events.is_empty(),
        "an overrun answers no actions, so a reader cannot mistake a gap for a quiet frame"
    );
    match error {
        Some(UIActionReadErrorData::CursorOverrun(overrun)) => {
            assert_eq!(overrun.oldest_available.value(), stream.ui_oldest_cursor());
            assert_eq!(overrun.oldest_frame, stream.ui_oldest_frame());
            assert!(
                overrun.oldest_available.value() > 0,
                "the overrun names a cursor ahead of the one that was asked for"
            );
        }
        other => panic!("a retired cursor must overrun, got {other:?}"),
    }

    let (error, _, _) = batch(
        &stream
            .read_ui_actions(UIActionCursor::new(stream.ui_oldest_cursor()), None)
            .expect("reads"),
    );
    assert!(
        error.is_none(),
        "the cursor the overrun names is one the stream can serve"
    );
}

#[test]
fn a_cursor_beyond_the_stream_is_an_invalid_cursor() {
    let mut stream = acacia_events::EngineEventQueue::new();
    assert!(push_click(&mut stream, canvas_entity(), 1));
    let (error, events, _) = batch(&stream.read_ui_actions(UIActionCursor::new(99), None).expect("reads"));
    assert!(events.is_empty());
    assert!(matches!(error, Some(UIActionReadErrorData::InvalidCursor)));
}

#[test]
fn payload_text_is_copied_into_the_message_and_outlives_its_frame() {
    let mut stream = acacia_events::EngineEventQueue::new();
    assert!(push_text(&mut stream, canvas_entity(), 3, "héllo"));

    let bytes = stream.read_ui_actions(UIActionCursor::new(0), None).expect("reads");
    // Retire the frame that owns the arena the action was published into.
    for _ in 0..(UI_RETAINED_ACTION_FRAMES + 1) {
        stream.begin_frame();
    }

    let message = UIMessage::parse(&bytes).expect("the message parses");
    let root = message.root::<UIActionBatch>().expect("the root decodes");
    let events = message.list(root.events).expect("the events decode");
    let text = match events[0].payload.data().expect("the payload decodes") {
        UIActionPayloadData::Value(value) => match value.data().expect("the value decodes") {
            UIValueData::Text(text) => text,
            other => panic!("a text change carries text, got {other:?}"),
        },
        other => panic!("a text change carries a value, got {other:?}"),
    };
    assert_eq!(
        message.string(text).expect("the text decodes"),
        "héllo",
        "the message owns its bytes, so it stays readable after its frame retires"
    );
}

#[test]
fn a_payload_that_does_not_belong_to_the_kind_is_refused() {
    let mut stream = acacia_events::EngineEventQueue::new();
    assert!(
        !stream.push_ui_action(
            canvas_entity(),
            crate::UIActionSource {
                node: 1,
                element: UIElementId::NONE,
                ..Default::default()
            },
            0,
            UIEventId::Click.at(UIEventPhase::End),
            UIActionModifiers::EMPTY,
            UIActionPayload::new(UIActionPayloadData::Scroll(UIActionScroll {
                delta_x: 0.0,
                delta_y: 1.0,
            })),
        ),
        "a click does not carry scroll facts"
    );
    assert_eq!(stream.ui_actions().len(), 0);
    assert_eq!(
        stream.ui_next_cursor(),
        0,
        "a refused action consumes no sequence number"
    );
}

#[test]
fn a_payload_that_breaks_a_field_constraint_is_refused() {
    let mut stream = acacia_events::EngineEventQueue::new();
    assert!(
        !stream.push_ui_action(
            canvas_entity(),
            crate::UIActionSource {
                node: 1,
                element: UIElementId::NONE,
                ..Default::default()
            },
            0,
            UIEventId::Hover.at(UIEventPhase::Update),
            UIActionModifiers::EMPTY,
            UIActionPayload::new(UIActionPayloadData::Pointer(facts(f32::NAN, 0.0))),
        ),
        "a non-finite coordinate is not a decodable pointer position"
    );
    assert_eq!(stream.ui_actions().len(), 0);
    assert!(
        stream.read_ui_actions(UIActionCursor::new(0), None).is_ok(),
        "nothing malformed was retained, so the read cannot fail on it"
    );
}

#[test]
fn a_full_frame_arena_refuses_the_text_rather_than_publishing_a_dangling_reference() {
    let mut stream = acacia_events::EngineEventQueue::new();
    let chunk = "x".repeat(64 * 1024);
    let mut published = 0;
    while push_text(&mut stream, canvas_entity(), 1, &chunk) {
        published += 1;
        assert!(published < 1024, "the arena must be bounded");
    }
    assert!(published > 0, "the arena holds at least one payload");
    let (error, events, _) = batch(&stream.read_ui_actions(UIActionCursor::new(0), None).expect("reads"));
    assert!(error.is_none());
    assert_eq!(
        events.len(),
        published,
        "every retained action names bytes the arena really holds"
    );
}

#[test]
fn mount_actions_stay_readable_from_a_later_frame() {
    let mut stream = acacia_events::EngineEventQueue::new();
    // The generation is the mounted instance's; the stream only carries it.
    assert!(stream.push_ui_action(
        canvas_entity(),
        crate::UIActionSource {
            node: 0,
            element: UIElementId::NONE,
            ..Default::default()
        },
        0,
        UIEventId::Reset.at(UIEventPhase::End),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::None),
    ));

    stream.begin_frame();
    let (error, events, _) = batch(&stream.read_ui_actions(UIActionCursor::new(0), None).expect("reads"));
    assert!(error.is_none());
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].what(), (UIEventId::Reset, UIEventPhase::End));
    assert_eq!(
        events[0].payload.data().expect("the payload decodes"),
        UIActionPayloadData::None,
        "the next frame reads the event the previous frame published"
    );
}

#[test]
fn target_event_carries_text_payload_and_single_target_record() {
    let mut stream = acacia_events::EngineEventQueue::new();
    let mut sink = crate::action_events::UIActionSink::new(&mut stream);
    let text = sink.push_text("héllo").expect("the text fits");
    let happened_at = UIElementId::new(3, 1);
    assert!(sink.push(
        canvas_entity(),
        crate::UIActionSource {
            node: 3,
            element: happened_at,
            authored_id: "field".to_owned(),
            ..Default::default()
        },
        0,
        UIEventKey::change(UIPropertyId::TEXT),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Value(UIValue::text(text))),
    ));

    let bytes = stream.read_ui_actions(UIActionCursor::new(0), None).expect("reads");
    let message = UIMessage::parse(&bytes).expect("the message parses");
    let root = message.root::<UIActionBatch>().expect("the root decodes");
    let events = message.list(root.events).expect("the events decode");
    let read: Vec<_> = events
        .iter()
        .map(|event| {
            let text = match event.payload.data().expect("the payload decodes") {
                UIActionPayloadData::Value(value) => match value.data().expect("decodes") {
                    UIValueData::Text(text) => message.string(text).expect("the text decodes"),
                    other => panic!("a text change carries text, got {other:?}"),
                },
                other => panic!("a text change carries a value, got {other:?}"),
            };
            (
                event.source,
                event.origin,
                message.string(event.authored_id).expect("the name decodes"),
                text,
            )
        })
        .collect();
    assert_eq!(read, [(happened_at, happened_at, "field", "héllo")]);
}

/// A sink stages over the stream it was opened on, so what it reads back is
/// that stream as the passes before it left it.
#[test]
fn a_sink_reads_the_stream_it_stages_for() {
    let mut stream = acacia_events::EngineEventQueue::new();
    assert!(push_click(&mut stream, canvas_entity(), 4));
    let sink = crate::action_events::UIActionSink::new(&mut stream);
    let published = sink.queue().current_frame_ui_actions();
    assert_eq!(published.len(), 1, "the click an earlier pass published is there");
    assert_eq!(published[0].node, 4);
}

#[test]
fn canvas_mount_and_unmount_emit_no_mount_events() {
    let mut world = acacia_ecs::World::new();
    crate::canvas::register_canvas_components(&mut world);
    world.insert_resource(acacia_events::EngineEventQueue::new());
    world.insert_resource(crate::UIDocumentStore::new());
    let doc = crate::test_support::document(
        r#"<!DOCTYPE html><html><body acacia-id="point-overlay"><div>hello</div></body></html>"#,
    );
    let doc_id = acacia_core::AssetId::new();
    let mut assets = crate::UIDocumentAssets::new();
    assets.insert(doc_id, doc);
    world.insert_resource(assets);
    let entity = world.spawn();
    world.add_component(
        entity,
        crate::canvas::UICanvas {
            document_id: acacia_loader::Handle::new(doc_id),
            mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: crate::canvas::CanvasScaleMode::ConstantPixelSize,
            target_window: acacia_window::PRIMARY_WINDOW_ID,
            sort_layer: 0,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [800.0, 600.0],
            screen_match_mode: crate::canvas::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
            clock: None,
        },
    );

    crate::systems::ui_canvas_sync_system(&mut world);
    assert!(world.resource::<crate::UIDocumentStore>().contains(entity));
    assert!(
        world
            .resource::<EngineEventQueue>()
            .current_frame_ui_actions()
            .is_empty()
    );

    world.despawn(entity);
    crate::systems::ui_canvas_sync_system(&mut world);
    assert!(!world.resource::<crate::UIDocumentStore>().contains(entity));
    assert!(
        world
            .resource::<EngineEventQueue>()
            .current_frame_ui_actions()
            .is_empty()
    );
}

fn mounted(html: &str) -> crate::MountedUIInstance {
    let doc = crate::test_support::document(html);
    let canvas = crate::canvas::UICanvas {
        document_id: acacia_loader::Handle::new(acacia_core::AssetId::new()),
        mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
        scale_mode: crate::canvas::CanvasScaleMode::ConstantPixelSize,
        target_window: acacia_window::PRIMARY_WINDOW_ID,
        sort_layer: 0,
        sort_order: 0,
        target_camera: None,
        world_placement: None,
        reference_resolution: [200.0, 200.0],
        screen_match_mode: crate::canvas::CanvasScreenMatchMode::MatchWidthOrHeight,
        match_width_or_height: 0.5,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: false,
        face_camera: false,
        clock: None,
    };
    crate::systems::build_canvas_state_from_doc(&doc, None, crate::systems::UICanvasBuildConfig::from_canvas(&canvas))
}

#[test]
fn push_node_enforces_capture_target_bubble_and_non_bubbling_rules_via_code_listeners() {
    use acacia_ui_api::{UIDispatchPhase as DP, UIListenerOptions};
    use std::sync::{Arc, Mutex};

    let html = concat!(
        r#"<!DOCTYPE html><html><body>"#,
        r#"<div id="outer"><div id="middle"><div id="inner"></div></div></div></body></html>"#,
    );
    let mut world = acacia_ecs::World::new();
    let mut state = mounted(html);
    let [outer, middle, inner] = ["outer", "middle", "inner"].map(|id| {
        state
            .dom()
            .nodes
            .iter()
            .position(|node| node.id.as_deref() == Some(id))
            .unwrap() as u32
    });
    let log: Arc<Mutex<Vec<(usize, DP)>>> = Arc::default();
    let add =
        |state: &mut crate::MountedUIInstance, node: u32, idx: usize, event_type: &str, capture: bool, stop: bool| {
            let log = Arc::clone(&log);
            let calls = Arc::default();
            let recorder = listeners::Recorder {
                index: idx,
                stop,
                calls: Arc::clone(&calls),
                act: Some(Box::new(move |_| {
                    let recorded = calls.lock().unwrap().last().copied().unwrap();
                    log.lock().unwrap().push((recorded.0, recorded.1));
                })),
                ..listeners::Recorder::new(idx)
            };
            state
                .add_event_listener_by_name(
                    state.identify(node),
                    event_type,
                    UIListenerOptions {
                        capture: capture.into(),
                        passive: true.into(),
                        once: false.into(),
                    },
                    recorder.build(),
                )
                .unwrap();
        };
    add(&mut state, outer, 0, "click", true, false);
    add(&mut state, middle, 1, "click", true, false);
    add(&mut state, inner, 2, "click", false, false);
    add(&mut state, middle, 3, "click", false, false);
    add(&mut state, outer, 4, "click", false, false);
    add(&mut state, outer, 10, "scroll", true, false);
    add(&mut state, middle, 11, "scroll", true, false);
    add(&mut state, inner, 12, "scroll", false, false);
    add(&mut state, middle, 13, "scroll", false, false);
    add(&mut state, outer, 14, "scroll", false, false);

    let origin = state.identify(inner);
    let mut store = crate::UIDocumentStore::new();
    store.insert(canvas_entity(), state);
    world.insert_resource(store);
    world.insert_resource(EngineEventQueue::new());

    // Bubbling click: Capture(outer) -> Capture(middle) -> Target(inner) -> Bubble(middle) -> Bubble(outer),
    // and ONE EngineEventQueue record at target.
    {
        let store = world.resource::<crate::UIDocumentStore>();
        let mut queue = world.resources().borrow_mut::<EngineEventQueue>().unwrap();
        let mut sink = crate::action_events::UIActionSink::new(&mut queue);
        assert!(sink.push_node(
            store.get(canvas_entity()).unwrap(),
            canvas_entity(),
            inner,
            0,
            UIEventId::Click.at(UIEventPhase::End),
            UIActionModifiers::EMPTY,
            UIActionPayload::new(UIActionPayloadData::Pointer(facts(0.0, 0.0))),
        ));
    }
    assert!(crate::action_events::dispatch::dispatch_next(&mut world).is_some());
    assert_eq!(
        *log.lock().unwrap(),
        [
            (0, DP::Capture),
            (1, DP::Capture),
            (2, DP::Target),
            (3, DP::Bubble),
            (4, DP::Bubble),
        ]
    );
    let clicks: Vec<_> = world
        .resource::<EngineEventQueue>()
        .current_frame_ui_actions()
        .into_iter()
        .map(|rec| (rec.node, rec.event.dispatch_phase, rec.event.origin))
        .collect();
    assert_eq!(clicks, [(inner, DP::Target, origin)]);

    // Non-bubbling scroll: Capture(outer) -> Capture(middle) -> Target(inner); NO bubble!
    log.lock().unwrap().clear();
    world.resource_mut::<EngineEventQueue>().begin_frame();
    {
        let store = world.resource::<crate::UIDocumentStore>();
        let mut queue = world.resources().borrow_mut::<EngineEventQueue>().unwrap();
        let mut sink = crate::action_events::UIActionSink::new(&mut queue);
        assert!(sink.push_node(
            store.get(canvas_entity()).unwrap(),
            canvas_entity(),
            inner,
            0,
            UIEventId::Scroll.at(UIEventPhase::Update),
            UIActionModifiers::EMPTY,
            UIActionPayload::new(UIActionPayloadData::Scroll(acacia_ui_api::UIActionScroll {
                delta_x: 0.0,
                delta_y: 12.0,
            })),
        ));
    }
    assert!(crate::action_events::dispatch::dispatch_next(&mut world).is_some());
    assert_eq!(
        *log.lock().unwrap(),
        [(10, DP::Capture), (11, DP::Capture), (12, DP::Target)]
    );
}

#[test]
fn focus_change_emits_blur_focusout_focus_focusin_in_web_order_and_bubbles_only_in_out() {
    use acacia_ui_api::{UIDispatchPhase as DP, UIListenerOptions};
    use std::sync::{Arc, Mutex};

    let html = concat!(
        r#"<!DOCTYPE html><html><body>"#,
        r#"<div id="form">"#,
        r#"<input id="a"><input id="b">"#,
        r#"</div></body></html>"#,
    );
    let mut world = acacia_ecs::World::new();
    let mut state = mounted(html);
    let [form, a, b] = ["#form", "#a", "#b"].map(|sel| {
        state
            .dom()
            .nodes
            .iter()
            .position(|node| node.id.as_deref() == Some(&sel[1..]))
            .unwrap() as u32
    });
    let (a_id, b_id) = (state.identify(a), state.identify(b));
    let heard: Arc<Mutex<Vec<(UIEventId, UIEventPhase, DP)>>> = Arc::default();
    for event_type in ["focus", "blur", "focusin", "focusout"] {
        let heard = Arc::clone(&heard);
        struct FormListener(Arc<Mutex<Vec<(UIEventId, UIEventPhase, DP)>>>);
        impl acacia_ui_api::UIListenerCallback for FormListener {
            fn call(
                &self,
                _world: &mut acacia_ecs::World,
                call: acacia_ui_api::UIListenerCall<'_>,
                _outcome: &mut acacia_ui_api::UIDispatchOutcome,
            ) {
                self.0
                    .lock()
                    .unwrap()
                    .push((call.action.event, call.action.phase, call.action.dispatch_phase));
            }
            fn owner(&self) -> acacia_ui_api::UIListenerHostKind {
                acacia_ui_api::UIListenerHostKind::Engine
            }
        }
        state
            .add_event_listener_by_name(
                state.identify(form),
                event_type,
                UIListenerOptions {
                    capture: false.into(),
                    passive: true.into(),
                    once: false.into(),
                },
                Arc::new(FormListener(heard)),
            )
            .unwrap();
    }
    let mut store = crate::UIDocumentStore::new();
    store.insert(canvas_entity(), state);
    world.insert_resource(store);
    world.insert_resource(EngineEventQueue::new());
    {
        let store = world.resource::<crate::UIDocumentStore>();
        let state = store.get(canvas_entity()).unwrap();
        let mut queue = world.resources().borrow_mut::<EngineEventQueue>().unwrap();
        let mut sink = crate::action_events::UIActionSink::new(&mut queue);
        crate::systems::focus::push_focus_change(
            state,
            Some(&mut sink),
            canvas_entity(),
            acacia_window::PRIMARY_WINDOW_ID,
            UIActionModifiers::EMPTY,
            Some(crate::UIActionSource::new(state, a)),
            Some(crate::UIActionSource::new(state, b)),
        );
    }
    while crate::action_events::dispatch::dispatch_next(&mut world).is_some() {}
    let actions: Vec<_> = world
        .resource::<EngineEventQueue>()
        .current_frame_ui_actions()
        .into_iter()
        .map(|rec| {
            let related = match rec.event.payload.data().unwrap() {
                UIActionPayloadData::Focus(rel) => rel.get(),
                other => panic!("expected focus payload, got {other:?}"),
            };
            (rec.node, rec.event.what(), rec.event.dispatch_phase, related)
        })
        .collect();
    assert_eq!(
        actions,
        [
            (a, (UIEventId::Focus, UIEventPhase::End), DP::Target, Some(b_id)),
            (a, (UIEventId::FocusOut, UIEventPhase::End), DP::Target, Some(b_id)),
            (b, (UIEventId::Focus, UIEventPhase::Start), DP::Target, Some(a_id)),
            (b, (UIEventId::FocusIn, UIEventPhase::End), DP::Target, Some(a_id)),
        ]
    );
    assert_eq!(
        *heard.lock().unwrap(),
        [
            (UIEventId::FocusOut, UIEventPhase::End, DP::Bubble),
            (UIEventId::FocusIn, UIEventPhase::End, DP::Bubble),
        ]
    );
}

#[test]
fn a_listener_on_the_path_is_what_hears_an_event() {
    let html = concat!(
        r#"<!DOCTYPE html><html><body><div id="outer">"#,
        r#"<div id="middle"><button id="inner"><span id="child"></span></button></div></div>"#,
        r#"<div id="aside"><p id="note"></p></div><p id="loose"></p>"#,
        r#"</body></html>"#,
    );
    let mut state = mounted(html);
    use acacia_ui_api::UIListenerOptions;
    for (element, event, phase, capture) in [
        ("outer", UIEventId::Click, UIEventPhase::End, false),
        ("outer", UIEventId::Focus, UIEventPhase::Start, false),
        ("outer", UIEventId::Key, UIEventPhase::Start, true),
        ("child", UIEventId::Submit, UIEventPhase::End, false),
        ("aside", UIEventId::Reset, UIEventPhase::End, false),
    ] {
        let options = UIListenerOptions {
            capture: capture.into(),
            passive: false.into(),
            once: false.into(),
        };
        state
            .add_event_listener(
                state.element_handle(element).unwrap(),
                event,
                phase,
                options,
                listeners::Recorder::new(0).build(),
            )
            .unwrap();
    }
    let node = |id: &str| state.resolve(state.element_handle(id).unwrap()).unwrap();
    let heard = |id: &str, event: UIEventId, phase: UIEventPhase| {
        crate::action_events::has_listener(&state, node(id), event.at(phase))
    };
    assert!(heard("inner", UIEventId::Click, UIEventPhase::End), "a bubbling click");
    assert!(
        heard("outer", UIEventId::Click, UIEventPhase::End),
        "at the listener itself"
    );
    assert!(
        !heard("inner", UIEventId::Focus, UIEventPhase::Start),
        "focus does not bubble"
    );
    assert!(
        heard("outer", UIEventId::Focus, UIEventPhase::Start),
        "focus at its target"
    );
    assert!(
        heard("inner", UIEventId::Key, UIEventPhase::Start),
        "a capture listener"
    );
    assert!(!heard("inner", UIEventId::Key, UIEventPhase::End), "keyup is not named");
    assert!(
        !heard("inner", UIEventId::Submit, UIEventPhase::End),
        "a descendant hears nothing above it"
    );
    assert!(heard("note", UIEventId::Reset, UIEventPhase::End));
    assert!(
        !heard("loose", UIEventId::Reset, UIEventPhase::End),
        "a sibling's listener"
    );
    assert!(
        !heard("loose", UIEventId::Command, UIEventPhase::End),
        "no element names it"
    );
}

mod listeners;
