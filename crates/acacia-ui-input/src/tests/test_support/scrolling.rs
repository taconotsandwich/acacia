/// The boxes this frame published a scroll for, with the pixels each took.
pub fn frame_scrolls(world: &World) -> Vec<(Entity, [f32; 2])> {
    world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.what() == (UIEventId::Scroll, UIEventPhase::Update))
        .map(|record| match record.event.payload.data() {
            Ok(UIActionPayloadData::Scroll(scroll)) => {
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

pub(crate) fn nested_scroll_canvas(inner_css: &str) -> (World, acacia_core::Entity) {
    let doc = format!(
        r#"<!DOCTYPE html><html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }}
div {{ position: absolute; left: 0; }}
#outer {{ top: 0; width: 100px; height: 100px; overflow-y: scroll; }}
#inner {{ top: 0; width: 100px; height: 50px; overflow-y: scroll; {inner_css} }}
#short {{ top: 0; width: 100px; height: 20px; }}
#tall {{ top: 60px; width: 100px; height: 300px; }}
</style></head><body>
  <div id="outer"><div id="inner"><div id="short"></div></div><div id="tall"></div></div>
</body></html>"#
    );
    input_canvas(&doc, 200, 200)
}

pub fn a_box_that_contains_its_overscroll_ends_the_scroll_at_itself() {
    for behavior in ["contain", "none"] {
        let (mut world, entity) = nested_scroll_canvas(&format!("overscroll-behavior-y: {behavior};"));

        wheel_at(&mut world, [20.0, 10.0], [0.0, -20.0]);

        assert_eq!(
            offset_of(&world, entity, "#inner"),
            [0.0, 0.0],
            "`overscroll-behavior-y: {behavior}` still leaves the box nothing to scroll to"
        );
        assert_eq!(
            offset_of(&world, entity, "#outer"),
            [0.0, 0.0],
            "`overscroll-behavior-y: {behavior}` keeps the movement off the box above"
        );
        assert_eq!(
            frame_scrolls(&world),
            vec![],
            "`overscroll-behavior-y: {behavior}` leaves nothing scrolled to publish"
        );
    }
}
