use acacia_core::engine::EntityBits;
use crate::action_events::UIActionQueueExt;
use acacia_ui_api::UIActionScroll;

use crate::action_events::UI_RETAINED_ACTION_FRAMES;

// -----------------------------------------------------------------------
// Per-frame scoping and reused per-pass scratch
// -----------------------------------------------------------------------

#[test]
fn canvas_sync_reuses_entity_scratch_capacity() {
    let (mut world, _) = world_with_text_in_container(100.0, "scratch");
    let mut scratch = UICanvasSyncScratch::default();
    scratch.active_entities.reserve(64);
    scratch.stale_entities.reserve(64);
    let active_capacity = scratch.active_entities.capacity();
    let stale_capacity = scratch.stale_entities.capacity();
    world.insert_resource(scratch);

    ui_canvas_sync_system(&mut world);

    let scratch = world
        .get_resource::<UICanvasSyncScratch>()
        .expect("canvas sync scratch should be restored after the sync pass");
    assert!(scratch.active_entities.is_empty());
    assert!(scratch.stale_entities.is_empty());
    assert!(scratch.active_entities.capacity() >= active_capacity);
    assert!(scratch.stale_entities.capacity() >= stale_capacity);
}

#[test]
fn action_stream_begin_frame_scopes_the_frame_and_bounds_retention() {
    let mut world = World::new();
    world.insert_resource(acacia_events::EngineEventQueue::new());
    let canvas = world.spawn();

    for _ in 0..(UI_RETAINED_ACTION_FRAMES + 3) {
        world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    ui_selection_actions_flush_system(&mut world);
        let mut stream = world.resource_mut::<acacia_events::EngineEventQueue>();
        assert!(stream.push_ui_action(
            canvas,
            crate::UIActionSource {
                node: Entity::PLACEHOLDER,
                ..Default::default()
            },
            acacia_core::WindowId::PRIMARY,
            UIEventId::Scroll.at(UIEventPhase::Update),
            UIActionModifiers::NONE,
            UIActionPayload::new(UIActionPayloadData::Scroll(UIActionScroll {
                delta_x: 0.0,
                delta_y: 1.0,
            })),
        ));
        assert_eq!(
            stream.current_frame_ui_actions().len(),
            1,
            "the open frame holds only what was published into it"
        );
        assert!(
            stream.ui_actions().len() <= UI_RETAINED_ACTION_FRAMES,
            "retention is bounded by the retained frame window"
        );
    }

    let stream = world.resource::<acacia_events::EngineEventQueue>();
    assert_eq!(
        stream.ui_actions().len(),
        UI_RETAINED_ACTION_FRAMES,
        "the window fills and then retires its oldest frame"
    );
    assert!(
        stream.oldest_cursor() > 0,
        "retiring a frame moves the oldest cursor the stream can still serve"
    );
}
