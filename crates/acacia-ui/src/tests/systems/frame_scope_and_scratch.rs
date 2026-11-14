use acacia_ui_api::{UiActionScroll, UiElementId};

use crate::action_stream::UI_RETAINED_ACTION_FRAMES;

// -----------------------------------------------------------------------
// Per-frame scoping and reused per-pass scratch
// -----------------------------------------------------------------------

#[test]
fn canvas_sync_reuses_entity_scratch_capacity() {
    let (mut world, _) = world_with_text_in_container(100.0, "scratch");
    let mut scratch = UiCanvasSyncScratch::default();
    scratch.active_entities.reserve(64);
    scratch.stale_entities.reserve(64);
    let active_capacity = scratch.active_entities.capacity();
    let stale_capacity = scratch.stale_entities.capacity();
    world.insert_resource(scratch);

    ui_canvas_sync_system(&mut world);

    let scratch = world
        .get_resource::<UiCanvasSyncScratch>()
        .expect("canvas sync scratch should be restored after the sync pass");
    assert!(scratch.active_entities.is_empty());
    assert!(scratch.stale_entities.is_empty());
    assert!(scratch.active_entities.capacity() >= active_capacity);
    assert!(scratch.stale_entities.capacity() >= stale_capacity);
}

#[test]
fn action_stream_begin_frame_scopes_the_frame_and_bounds_retention() {
    let mut world = World::new();
    world.insert_resource(UiActionStream::new());
    let canvas = world.spawn();

    for _ in 0..(UI_RETAINED_ACTION_FRAMES + 3) {
        ui_action_stream_begin_frame_system(&mut world);
        let stream = world.resource_mut::<UiActionStream>();
        assert!(stream.push(
            canvas,
            crate::UiActionSource {
                node: 0,
                element: UiElementId::NONE,
                ..Default::default()
            },
            0,
            UiEventId::Scroll.at(UiEventPhase::Update),
            UiActionModifiers::EMPTY,
            UiActionPayload::new(UiActionPayloadData::Scroll(UiActionScroll {
                delta_x: 0.0,
                delta_y: 1.0,
            })),
        ));
        assert_eq!(
            stream.current_frame_actions().len(),
            1,
            "the open frame holds only what was published into it"
        );
        assert!(
            stream.iter().count() <= UI_RETAINED_ACTION_FRAMES,
            "retention is bounded by the retained frame window"
        );
    }

    let stream = world.resource::<UiActionStream>();
    assert_eq!(
        stream.iter().count(),
        UI_RETAINED_ACTION_FRAMES,
        "the window fills and then retires its oldest frame"
    );
    assert!(
        stream.oldest_cursor() > 0,
        "retiring a frame moves the oldest cursor the stream can still serve"
    );
}

#[test]
fn paint_reuses_overlay_draw_entry_capacity() {
    let (mut world, _) = world_with_text_in_container(100.0, "paint");
    let mut overlay = UiOverlayDrawList::new();
    overlay.entries.reserve(16);
    let capacity = overlay.entries.capacity();
    world.insert_resource(overlay);

    ui_paint_system(&mut world);

    let overlay = world
        .get_resource::<UiOverlayDrawList>()
        .expect("overlay draw list should be restored after paint");
    assert_eq!(overlay.entries.len(), 1);
    assert!(overlay.entries.capacity() >= capacity);
    assert!(world.get_resource::<UiScreenCameraDrawList>().is_none());
    assert!(world.get_resource::<UiWorldSpaceDrawList>().is_none());
}

#[test]
fn paint_does_not_create_missing_draw_entry_lists() {
    let (mut world, _) = world_with_text_in_container(100.0, "paint");

    ui_paint_system(&mut world);

    assert!(world.get_resource::<UiOverlayDrawList>().is_none());
    assert!(world.get_resource::<UiScreenCameraDrawList>().is_none());
    assert!(world.get_resource::<UiWorldSpaceDrawList>().is_none());
}
