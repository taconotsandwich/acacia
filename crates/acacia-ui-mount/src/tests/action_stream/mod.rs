use crate::action_events::UiActionQueueExt;
use acacia_core::Entity;
use acacia_events::EngineEventQueue;
use acacia_ui_api::{
    UiActionBatch, UiActionCursor, UiActionModifiers, UiActionMount, UiActionPayload, UiActionPayloadData,
    UiActionReadErrorData, UiActionScroll, UiElementId, UiEventId, UiEventKey, UiEventPhase, UiEventSet, UiMessage,
    UiPointerButton, UiPointerButtons, UiPointerFacts, UiPointerId, UiPointerType, UiPropertyId, UiUnitScalar, UiValue,
    UiValueData,
};

use super::*;

fn canvas_entity() -> Entity {
    Entity::new(1, 1)
}

fn other_entity() -> Entity {
    Entity::new(2, 1)
}

fn facts(x: f32, y: f32) -> UiPointerFacts {
    UiPointerFacts {
        pointer: UiPointerId::new(1),
        pointer_type: UiPointerType::Mouse,
        button: UiPointerButton::Primary,
        buttons: UiPointerButtons::EMPTY,
        window_x: x,
        window_y: y,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: UiUnitScalar::ZERO,
        click_count: 1,
    }
}

fn push_click(stream: &mut EngineEventQueue, canvas: Entity, node: u32) -> bool {
    stream.push_ui_action(
        canvas,
        crate::UiActionSource {
            node,
            element: UiElementId::NONE,
            ..Default::default()
        },
        0,
        UiEventId::Click.at(UiEventPhase::End),
        UiActionModifiers::EMPTY,
        UiActionPayload::new(UiActionPayloadData::Pointer(facts(1.0, 2.0))),
    )
}

fn push_text(stream: &mut EngineEventQueue, canvas: Entity, node: u32, text: &str) -> bool {
    let mut sink = crate::action_events::UiActionSink::new(stream);
    let Some(text) = sink.push_text(text) else {
        return false;
    };
    sink.push(
        canvas,
        crate::UiActionSource {
            node,
            element: UiElementId::NONE,
            ..Default::default()
        },
        0,
        UiEventKey::change(UiPropertyId::TEXT),
        UiActionModifiers::EMPTY,
        UiActionPayload::new(UiActionPayloadData::Value(UiValue::text(text))),
    )
}

/// Decode one batch message into its error and its events.
fn batch(bytes: &[u8]) -> (Option<UiActionReadErrorData>, Vec<UiActionEvent>, u64) {
    let message = UiMessage::parse(bytes).expect("a batch read is a well-formed message");
    let batch = message
        .root::<UiActionBatch>()
        .expect("the root decodes as an action batch");
    let error = batch
        .error
        .get()
        .map(|error| error.data().expect("the read error decodes"));
    let events = message.list(batch.events).expect("the events decode");
    (error, events, batch.next_cursor.get())
}

#[test]
fn reads_do_not_drain_and_a_cursor_replays_the_same_actions() {
    let mut stream = acacia_events::EngineEventQueue::new();
    assert!(push_click(&mut stream, canvas_entity(), 7));
    assert!(push_click(&mut stream, canvas_entity(), 8));

    let first = stream.read_ui_actions(UiActionCursor::new(0), None).expect("reads");
    let again = stream.read_ui_actions(UiActionCursor::new(0), None).expect("reads");
    assert_eq!(
        first, again,
        "a read never drains, so the same cursor answers the same bytes"
    );

    let (error, events, next) = batch(&first);
    assert!(error.is_none());
    assert_eq!(events.len(), 2);
    assert_eq!(next, 2, "the batch reports where the reader should resume");

    let (error, events, _) = batch(&stream.read_ui_actions(UiActionCursor::new(next), None).expect("reads"));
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
            .read_ui_actions(UiActionCursor::new(0), Some(canvas_entity()))
            .expect("reads"),
    );
    let (_, theirs, _) = batch(
        &stream
            .read_ui_actions(UiActionCursor::new(0), Some(other_entity()))
            .expect("reads"),
    );
    let (_, all, _) = batch(&stream.read_ui_actions(UiActionCursor::new(0), None).expect("reads"));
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

    let (error, events, _) = batch(&stream.read_ui_actions(UiActionCursor::new(0), None).expect("reads"));
    assert!(
        events.is_empty(),
        "an overrun answers no actions, so a reader cannot mistake a gap for a quiet frame"
    );
    match error {
        Some(UiActionReadErrorData::CursorOverrun(overrun)) => {
            assert_eq!(overrun.oldest_available.get(), stream.ui_oldest_cursor());
            assert_eq!(overrun.oldest_frame, stream.ui_oldest_frame());
            assert!(
                overrun.oldest_available.get() > 0,
                "the overrun names a cursor ahead of the one that was asked for"
            );
        }
        other => panic!("a retired cursor must overrun, got {other:?}"),
    }

    let (error, _, _) = batch(
        &stream
            .read_ui_actions(UiActionCursor::new(stream.ui_oldest_cursor()), None)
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
    let (error, events, _) = batch(&stream.read_ui_actions(UiActionCursor::new(99), None).expect("reads"));
    assert!(events.is_empty());
    assert!(matches!(error, Some(UiActionReadErrorData::InvalidCursor)));
}

#[test]
fn payload_text_is_copied_into_the_message_and_outlives_its_frame() {
    let mut stream = acacia_events::EngineEventQueue::new();
    assert!(push_text(&mut stream, canvas_entity(), 3, "héllo"));

    let bytes = stream.read_ui_actions(UiActionCursor::new(0), None).expect("reads");
    // Retire the frame that owns the arena the action was published into.
    for _ in 0..(UI_RETAINED_ACTION_FRAMES + 1) {
        stream.begin_frame();
    }

    let message = UiMessage::parse(&bytes).expect("the message parses");
    let root = message.root::<UiActionBatch>().expect("the root decodes");
    let events = message.list(root.events).expect("the events decode");
    let text = match events[0].payload.data().expect("the payload decodes") {
        UiActionPayloadData::Value(value) => match value.data().expect("the value decodes") {
            UiValueData::Text(text) => text,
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
            crate::UiActionSource {
                node: 1,
                element: UiElementId::NONE,
                ..Default::default()
            },
            0,
            UiEventId::Click.at(UiEventPhase::End),
            UiActionModifiers::EMPTY,
            UiActionPayload::new(UiActionPayloadData::Scroll(UiActionScroll {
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
            crate::UiActionSource {
                node: 1,
                element: UiElementId::NONE,
                ..Default::default()
            },
            0,
            UiEventId::Hover.at(UiEventPhase::Update),
            UiActionModifiers::EMPTY,
            UiActionPayload::new(UiActionPayloadData::Pointer(facts(f32::NAN, 0.0))),
        ),
        "a non-finite coordinate is not a decodable pointer position"
    );
    assert!(
        !stream.push_ui_action(
            canvas_entity(),
            crate::UiActionSource {
                node: 1,
                element: UiElementId::NONE,
                ..Default::default()
            },
            0,
            UiEventId::Pan.at(UiEventPhase::Start),
            UiActionModifiers::EMPTY,
            UiActionPayload::new(UiActionPayloadData::Pointer(UiPointerFacts {
                delta_x: 4.0,
                ..facts(1.0, 1.0)
            })),
        ),
        "a still pan may not carry movement"
    );
    assert_eq!(stream.ui_actions().len(), 0);
    assert!(
        stream.read_ui_actions(UiActionCursor::new(0), None).is_ok(),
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
    let (error, events, _) = batch(&stream.read_ui_actions(UiActionCursor::new(0), None).expect("reads"));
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
    let generation = 2;
    assert!(stream.push_ui_action(
        canvas_entity(),
        crate::UiActionSource {
            node: 0,
            element: UiElementId::NONE,
            ..Default::default()
        },
        0,
        UiEventId::Mount.at(UiEventPhase::Start),
        UiActionModifiers::EMPTY,
        UiActionPayload::new(UiActionPayloadData::Mount(UiActionMount {
            mounted_generation: generation,
        })),
    ));

    stream.begin_frame();
    let (error, events, _) = batch(&stream.read_ui_actions(UiActionCursor::new(0), None).expect("reads"));
    assert!(error.is_none());
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].what(), (UiEventId::Mount, UiEventPhase::Start));
    assert_eq!(
        events[0].payload.data().expect("the payload decodes"),
        UiActionPayloadData::Mount(UiActionMount {
            mounted_generation: generation,
        }),
        "the next frame reads the mount the previous frame published"
    );
}

#[test]
fn a_copy_for_a_listening_ancestor_reads_back_whole() {
    let mut stream = acacia_events::EngineEventQueue::new();
    let mut sink = crate::action_events::UiActionSink::new(&mut stream);
    let text = sink.push_text("héllo").expect("the text fits");
    let heard_at = UiElementId::new(7, 1);
    let happened_at = UiElementId::new(3, 1);
    assert!(sink.push(
        canvas_entity(),
        crate::UiActionSource {
            node: 3,
            element: happened_at,
            authored_id: "field".to_owned(),
            listeners: vec![crate::action_events::UiActionListener {
                hears: UiEventSet::of(UiEventId::Change, UiEventPhase::End),
                source: crate::UiActionSource {
                    node: 7,
                    element: heard_at,
                    authored_id: "form".to_owned(),
                    ..Default::default()
                },
            }],
            ..Default::default()
        },
        0,
        UiEventKey::change(UiPropertyId::TEXT),
        UiActionModifiers::EMPTY,
        UiActionPayload::new(UiActionPayloadData::Value(UiValue::text(text))),
    ));

    let bytes = stream.read_ui_actions(UiActionCursor::new(0), None).expect("reads");
    let message = UiMessage::parse(&bytes).expect("the message parses");
    let root = message.root::<UiActionBatch>().expect("the root decodes");
    let events = message.list(root.events).expect("the events decode");
    let read: Vec<_> = events
        .iter()
        .map(|event| {
            let text = match event.payload.data().expect("the payload decodes") {
                UiActionPayloadData::Value(value) => match value.data().expect("decodes") {
                    UiValueData::Text(text) => message.string(text).expect("the text decodes"),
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
    assert_eq!(
        read,
        [
            (happened_at, happened_at, "field", "héllo"),
            (heard_at, happened_at, "form", "héllo"),
        ]
    );
}

/// A sink stages over the stream it was opened on, so what it reads back is
/// that stream as the passes before it left it.
#[test]
fn a_sink_reads_the_stream_it_stages_for() {
    let mut stream = acacia_events::EngineEventQueue::new();
    assert!(push_click(&mut stream, canvas_entity(), 4));
    let sink = crate::action_events::UiActionSink::new(&mut stream);
    let published = sink.queue().current_frame_ui_actions();
    assert_eq!(published.len(), 1, "the click an earlier pass published is there");
    assert_eq!(published[0].node, 4);
}

#[test]
fn canvas_mount_and_unmount_target_body_authored_id_for_html_documents() {
    let mut world = acacia_ecs::World::new();
    crate::canvas::register_canvas_components(&mut world);
    world.insert_resource(acacia_events::EngineEventQueue::new());
    world.insert_resource(crate::UiDocumentStore::new());
    let doc = crate::test_support::document(r#"<html><body acacia-id="point-overlay"><div>hello</div></body></html>"#);
    let doc_id = acacia_core::AssetId::new();
    let mut assets = crate::UiDocumentAssets::new();
    assets.insert(doc_id, doc);
    world.insert_resource(assets);
    let entity = world.spawn();
    world.add_component(
        entity,
        crate::canvas::UICanvas {
            document: acacia_loader::Handle::new(doc_id),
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
    world.resource_mut::<EngineEventQueue>().begin_frame();
    let read_start = world
        .resource::<EngineEventQueue>()
        .read_ui_actions(UiActionCursor::new(0), None)
        .expect("mount start action reads");
    let message_start = UiMessage::parse(&read_start).expect("start batch message");
    let batch_start = message_start.root::<UiActionBatch>().expect("start batch");
    let events_start = message_start.list(batch_start.events).expect("start events");
    assert_eq!(events_start.len(), 1);
    assert_eq!(events_start[0].what(), (UiEventId::Mount, UiEventPhase::Start));
    assert_eq!(
        message_start.string(events_start[0].authored_id).expect("authored id"),
        "point-overlay"
    );

    let cursor = batch_start.next_cursor.get();
    world.despawn(entity);
    crate::systems::ui_canvas_sync_system(&mut world);
    world.resource_mut::<EngineEventQueue>().begin_frame();
    let read_end = world
        .resource::<EngineEventQueue>()
        .read_ui_actions(UiActionCursor::new(cursor), None)
        .expect("mount end action reads");
    let message_end = UiMessage::parse(&read_end).expect("end batch message");
    let batch_end = message_end.root::<UiActionBatch>().expect("end batch");
    let events_end = message_end.list(batch_end.events).expect("end events");
    assert_eq!(events_end.len(), 1);
    assert_eq!(events_end[0].what(), (UiEventId::Mount, UiEventPhase::End));
    assert_eq!(
        message_end.string(events_end[0].authored_id).expect("authored id"),
        "point-overlay"
    );
}
