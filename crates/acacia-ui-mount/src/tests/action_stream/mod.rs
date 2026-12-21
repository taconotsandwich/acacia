use crate::action_events::UIActionQueueExt;
use acacia_core::Entity;
use acacia_events::EngineEventQueue;
use acacia_ui_api::{
    UIActionModifiers, UIActionPayload, UIActionPayloadData, UIActionScroll, UIElementId, UIEvent, UIEventId,
    UIEventKey, UIEventPhase, UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerId, UIPointerType,
    UIPropertyId, UIUnitScalar, UIValue,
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

fn push_click(stream: &mut EngineEventQueue, canvas: Entity, node: Entity) -> bool {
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

fn push_text(stream: &mut EngineEventQueue, canvas: Entity, node: Entity, text: &str) -> bool {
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

fn read_events(stream: &EngineEventQueue, cursor: u64, canvas: Option<Entity>) -> (u64, Vec<UIEvent>) {
    stream.ui_events_since(cursor, canvas)
}

#[test]
fn reads_do_not_drain_and_a_cursor_replays_the_same_actions() {
    let mut stream = acacia_events::EngineEventQueue::new();
    assert!(push_click(&mut stream, canvas_entity(), Entity::new(7, 1)));
    assert!(push_click(&mut stream, canvas_entity(), Entity::new(8, 1)));

    let (next, first) = read_events(&stream, 0, None);
    let (again_next, again) = read_events(&stream, 0, None);
    assert_eq!(next, again_next);
    assert_eq!(
        first, again,
        "a read never drains, so the same cursor answers the same events"
    );
    assert_eq!(first.len(), 2);
    assert_eq!(first[0].event_type(), "click");
    assert_eq!(next, 2, "the read reports where the reader should resume");

    let (_, tail) = read_events(&stream, next, None);
    assert!(tail.is_empty(), "resuming at the reported cursor yields nothing new");
}

#[test]
fn a_read_narrows_to_one_canvas_without_hiding_it_from_another_reader() {
    let mut stream = acacia_events::EngineEventQueue::new();
    assert!(push_click(&mut stream, canvas_entity(), Entity::new(1, 1)));
    assert!(push_click(&mut stream, other_entity(), Entity::new(2, 1)));

    let (_, mine) = read_events(&stream, 0, Some(canvas_entity()));
    let (_, theirs) = read_events(&stream, 0, Some(other_entity()));
    let (_, all) = read_events(&stream, 0, None);
    assert_eq!(mine.len(), 1);
    assert_eq!(theirs.len(), 1);
    assert_eq!(all.len(), 2, "narrowing one reader hides nothing from another");
}

#[test]
fn wire_reads_decode_to_owned_ui_events_and_outlive_their_frame() {
    let mut stream = acacia_events::EngineEventQueue::new();
    assert!(push_text(&mut stream, canvas_entity(), Entity::new(3, 1), "héllo"));

    let (_, wire) = stream.ui_event_wire_since(0, None);
    for _ in 0..(UI_RETAINED_ACTION_FRAMES + 1) {
        stream.begin_frame();
    }

    assert_eq!(wire.len(), 1);
    let record = &wire[0];
    let event = UIEvent::from_wire_bytes(record.canvas, &record.wire, record.frame, record.sequence)
        .expect("wire bytes decode");
    assert_eq!(event.event_type(), "change");
    let input = event.as_input().expect("text change decodes as InputEvent");
    assert_eq!(
        input.value,
        acacia_ui_api::presentation::UIValue::Text("héllo".to_owned())
    );
}

#[test]
fn a_payload_that_does_not_belong_to_the_kind_is_refused() {
    let mut stream = acacia_events::EngineEventQueue::new();
    assert!(
        !stream.push_ui_action(
            canvas_entity(),
            crate::UIActionSource {
                node: Entity::new(1, 1),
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
}

#[test]
fn a_payload_that_breaks_a_field_constraint_is_refused() {
    let mut stream = acacia_events::EngineEventQueue::new();
    assert!(
        !stream.push_ui_action(
            canvas_entity(),
            crate::UIActionSource {
                node: Entity::new(1, 1),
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
    assert!(read_events(&stream, 0, None).1.is_empty());
}

#[test]
fn a_full_frame_arena_refuses_the_text_rather_than_publishing_a_dangling_reference() {
    let mut stream = acacia_events::EngineEventQueue::new();
    let chunk = "x".repeat(64 * 1024);
    let mut published = 0;
    while push_text(&mut stream, canvas_entity(), Entity::new(1, 1), &chunk) {
        published += 1;
        assert!(published < 1024, "the arena must be bounded");
    }
    assert!(published > 0, "the arena holds at least one payload");
    let (_, events) = read_events(&stream, 0, None);
    assert_eq!(
        events.len(),
        published,
        "every retained action names bytes the arena really holds"
    );
}

#[test]
fn reset_events_stay_readable_from_a_later_frame() {
    let mut stream = acacia_events::EngineEventQueue::new();
    assert!(stream.push_ui_action(
        canvas_entity(),
        crate::UIActionSource {
            node: Entity::new(1, 1),
            element: UIElementId::NONE,
            ..Default::default()
        },
        0,
        UIEventId::Reset.at(UIEventPhase::End),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::None),
    ));

    stream.begin_frame();
    let (_, events) = read_events(&stream, 0, None);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event_type(), "reset");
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
            node: Entity::new(3, 1),
            element: happened_at,
            authored_id: "field".to_owned(),
            ..Default::default()
        },
        0,
        UIEventKey::change(UIPropertyId::TEXT),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Value(UIValue::text(text))),
    ));

    let (_, events) = read_events(&stream, 0, None);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].target(), happened_at);
    assert_eq!(events[0].current_target(), happened_at);
    assert_eq!(events[0].authored_id(), "field");
    assert_eq!(
        events[0].as_input().map(|input| &input.value),
        Some(&acacia_ui_api::presentation::UIValue::Text("héllo".to_owned()))
    );
}

/// A sink stages over the stream it was opened on, so what it reads back is
/// that stream as the passes before it left it.
#[test]
fn a_sink_reads_the_stream_it_stages_for() {
    let mut stream = acacia_events::EngineEventQueue::new();
    let node = Entity::new(4, 1);
    assert!(push_click(&mut stream, canvas_entity(), node));
    let sink = crate::action_events::UIActionSink::new(&mut stream);
    let published = sink.queue().current_frame_ui_actions();
    assert_eq!(published.len(), 1, "the click an earlier pass published is there");
    assert_eq!(published[0].node, node);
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

fn mounted(world: &mut acacia_ecs::World, canvas: Entity, html: &str) -> crate::MountedUIInstance {
    let doc = crate::test_support::document(html);
    let canvas_cfg = crate::canvas::UICanvas {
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
    crate::systems::build_canvas_state_from_doc(
        world,
        canvas,
        &doc,
        None,
        crate::systems::UICanvasBuildConfig::from_canvas(&canvas_cfg),
    )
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
    let canvas = world.spawn();
    let mut state = mounted(&mut world, canvas, html);
    let [outer, middle, inner] = ["outer", "middle", "inner"].map(|id| state.find_authored_node(&world, id).unwrap());
    let log: Arc<Mutex<Vec<(usize, DP)>>> = Arc::default();
    let add = |world: &mut acacia_ecs::World,
               state: &mut crate::MountedUIInstance,
               node: Entity,
               idx: usize,
               event_type: &str,
               capture: bool,
               stop: bool| {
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
            .add_event_listener(
                world,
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
    add(&mut world, &mut state, outer, 0, "click", true, false);
    add(&mut world, &mut state, middle, 1, "click", true, false);
    add(&mut world, &mut state, inner, 2, "click", false, false);
    add(&mut world, &mut state, middle, 3, "click", false, false);
    add(&mut world, &mut state, outer, 4, "click", false, false);
    add(&mut world, &mut state, outer, 10, "scroll", true, false);
    add(&mut world, &mut state, middle, 11, "scroll", true, false);
    add(&mut world, &mut state, inner, 12, "scroll", false, false);
    add(&mut world, &mut state, middle, 13, "scroll", false, false);
    add(&mut world, &mut state, outer, 14, "scroll", false, false);

    let origin = state.identify(inner);
    let mut store = crate::UIDocumentStore::new();
    store.insert(canvas, state);
    world.insert_resource(store);
    world.insert_resource(EngineEventQueue::new());

    // Bubbling click: Capture(outer) -> Capture(middle) -> Target(inner) -> Bubble(middle) -> Bubble(outer),
    // and ONE EngineEventQueue record at target.
    world
        .resource_scope::<EngineEventQueue, _>(|world, queue| {
            let store = world.resource::<crate::UIDocumentStore>();
            let mut sink = crate::action_events::UIActionSink::new(queue);
            assert!(sink.push_node(
                world,
                store.get(canvas).unwrap(),
                canvas,
                inner,
                0,
                UIEventId::Click.at(UIEventPhase::End),
                UIActionModifiers::EMPTY,
                UIActionPayload::new(UIActionPayloadData::Pointer(facts(0.0, 0.0))),
            ));
        })
        .unwrap();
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
    world
        .resource_scope::<EngineEventQueue, _>(|world, queue| {
            let store = world.resource::<crate::UIDocumentStore>();
            let mut sink = crate::action_events::UIActionSink::new(queue);
            assert!(sink.push_node(
                world,
                store.get(canvas).unwrap(),
                canvas,
                inner,
                0,
                UIEventId::Scroll.at(UIEventPhase::Update),
                UIActionModifiers::EMPTY,
                UIActionPayload::new(UIActionPayloadData::Scroll(acacia_ui_api::UIActionScroll {
                    delta_x: 0.0,
                    delta_y: 12.0,
                })),
            ));
        })
        .unwrap();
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
    let canvas = world.spawn();
    let mut state = mounted(&mut world, canvas, html);
    let [form, a, b] = ["form", "a", "b"].map(|id| state.find_authored_node(&world, id).unwrap());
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
            .add_event_listener(
                &mut world,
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
    store.insert(canvas, state);
    world.insert_resource(store);
    world.insert_resource(EngineEventQueue::new());
    world
        .resource_scope::<EngineEventQueue, _>(|world, queue| {
            let store = world.resource::<crate::UIDocumentStore>();
            let state = store.get(canvas).unwrap();
            let mut sink = crate::action_events::UIActionSink::new(queue);
            crate::systems::focus::push_focus_change(
                world,
                state,
                Some(&mut sink),
                canvas,
                acacia_window::PRIMARY_WINDOW_ID,
                UIActionModifiers::EMPTY,
                Some(crate::UIActionSource::new(world, state, a)),
                Some(crate::UIActionSource::new(world, state, b)),
            );
        })
        .unwrap();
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
    let mut world = acacia_ecs::World::new();
    let canvas = world.spawn();
    let mut state = mounted(&mut world, canvas, html);
    use acacia_ui_api::UIListenerOptions;
    for (element, event_type, capture) in [
        ("outer", "click", false),
        ("outer", "focus", false),
        ("outer", "keydown", true),
        ("child", "submit", false),
        ("aside", "reset", false),
    ] {
        let options = UIListenerOptions {
            capture: capture.into(),
            passive: false.into(),
            once: false.into(),
        };
        let handle = state.element_handle(&world, element).unwrap();
        state
            .add_event_listener(
                &mut world,
                handle,
                event_type,
                options,
                listeners::Recorder::new(0).build(),
            )
            .unwrap();
    }
    let node = |id: &str| {
        state
            .resolve(&world, state.element_handle(&world, id).unwrap())
            .unwrap()
    };
    let heard = |id: &str, event: UIEventId, phase: UIEventPhase| {
        crate::action_events::has_listener(&world, &state, node(id), event.at(phase))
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
