/// The boxes this frame published a scroll for, with the pixels each took.
pub fn frame_scrolls(world: &World) -> Vec<(u32, [f32; 2])> {
    world
        .resource::<UiActionStream>()
        .current_frame_actions()
        .iter()
        .filter(|record| record.event.what() == (UiEventId::Scroll, UiEventPhase::Update))
        .map(|record| match record.event.payload.data() {
            Ok(UiActionPayloadData::Scroll(scroll)) => {
                (record.node, [scroll.delta_x, scroll.delta_y])
            }
            other => panic!("a scroll action must carry a scroll, got {other:?}"),
        })
        .collect()
}

/// Turn the wheel by `delta` over `position` and route the frame on its own.
pub fn wheel_at(world: &mut World, position: [f32; 2], delta: [f32; 2]) {
    drive_window_wheel(world, position, &[], delta);
    route_frame(world);
}
