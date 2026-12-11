#[test]
fn nested_scroll_offsets_accumulate_independently_on_both_axes() {
    let document = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#outer { position: absolute; left: 10px; top: 20px; width: 160px; height: 140px; }
#inner { position: absolute; left: 30px; top: 40px; width: 100px; height: 80px; }
#target { position: absolute; left: 13px; top: 17px; width: 10px; height: 10px; }
</style></head><body><div id="outer"><div id="inner"><div id="target"></div></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(document, 240, 220);
    let outer = node_index(&world, entity, "#outer");
    let inner = node_index(&world, entity, "#inner");
    let target = node_index(&world, entity, "#target");

    let rect = {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).expect("canvas");
        state.live_node_mut(outer).unwrap().state_mut().scroll_offset = [3.0, 5.0];
        state.live_node_mut(inner).unwrap().state_mut().scroll_offset = [7.0, 11.0];
        super::controls::absolute_layout_rect(state, target).expect("target layout")
    };

    assert_eq!([rect.x, rect.y], [43.0, 61.0]);
}

#[test]
fn relayout_refreshes_the_scroll_extent() {
    let (mut world, entity) = scroll_canvas(
        "",
        "<div id='target' style='width:100px;height:80px'></div>",
    );
    assert_eq!(viewport_scroll_area(&world, entity).limit(), [0.0, 30.0]);
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let target = state.element_handle("target").unwrap();
        crate::presentation::set_presentation_style(
            state,
            target,
            acacia_ui_style::longhand_id("height").unwrap(),
            &crate::test_support::px_value(180.0),
            &[],
        )
        .unwrap();
    }
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    assert_eq!(viewport_scroll_area(&world, entity).limit(), [0.0, 130.0]);
}

#[test]
fn changing_descendant_clipping_refreshes_the_scroll_extent() {
    let document = r#"<html><head><style>
html, body { margin:0; padding:0; width:100%; height:100%; }
#viewport { width:100px; height:50px; overflow:scroll; }
#clip { width:100px; height:20px; overflow:clip; }
#clip.open { overflow:visible; }
#leaf { width:100px; height:200px; }
</style></head><body><div id="viewport"><div id="clip"><div id="leaf"></div></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(document, 200, 200);
    assert_eq!(viewport_scroll_area(&world, entity).limit(), [0.0, 0.0]);
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let clip = state.element_handle("clip").unwrap();
        crate::presentation::set_presentation_class(state, clip, "open", true).unwrap();
    }
    ui_style_resolution_system(&mut world);
    assert_eq!(
        viewport_scroll_area(&world, entity).limit(),
        [0.0, 150.0],
        "clipping changes are visible even before the following layout pass"
    );
}

#[test]
fn tall_document_scrolls_root_viewport_without_height_100_or_overflow_auto() {
    let document = r#"<html><head><style>
body { margin: 0; }
#tall { width: 100px; height: 420px; }
</style></head><body><div id="tall"></div></body></html>"#;
    let (world, entity) = input_canvas(document, 200, 100);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).expect("canvas");
    let root = state.root();
    assert_eq!(state.dom().node(root).tag, "html");
    let area = crate::systems::scroll::area(state.scroll_view(), root).expect("root scroll area");
    assert_eq!(area.viewport, [200.0, 100.0]);
    assert_eq!(area.limit(), [0.0, 320.0]);
    assert_eq!(state.view().style(root).overflow_y, acacia_ui_style::Overflow::Auto);
}

#[test]
fn viewport_overflow_propagates_from_body_when_html_is_visible() {
    let propagated_hidden = r#"<html><head><style>
body { margin: 0; overflow: hidden; }
#tall { width: 100px; height: 420px; }
</style></head><body><div id="tall"></div></body></html>"#;
    let (world, entity) = input_canvas(propagated_hidden, 200, 100);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).expect("canvas");
    let root = state.root();
    let body = node_index(&world, entity, "body");
    assert_eq!(state.view().style(root).overflow_y, acacia_ui_style::Overflow::Hidden);
    assert_eq!(state.view().style(body).overflow_y, acacia_ui_style::Overflow::Visible);
    assert_eq!(
        crate::systems::scroll::area(state.scroll_view(), root).unwrap().limit(),
        [0.0, 0.0]
    );
    assert_eq!(
        crate::systems::scroll::area(state.scroll_view(), body).unwrap().limit(),
        [0.0, 0.0]
    );

    let html_blocks_propagation = r#"<html><head><style>
html { overflow: hidden; }
body { margin: 0; height: 80px; overflow: auto; }
#tall { width: 100px; height: 280px; }
</style></head><body><div id="tall"></div></body></html>"#;
    let (world, entity) = input_canvas(html_blocks_propagation, 200, 100);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).expect("canvas");
    let root = state.root();
    let body = node_index(&world, entity, "body");
    assert_eq!(state.view().style(root).overflow_y, acacia_ui_style::Overflow::Hidden);
    assert_eq!(state.view().style(body).overflow_y, acacia_ui_style::Overflow::Auto);
    assert_eq!(
        crate::systems::scroll::area(state.scroll_view(), root).unwrap().limit(),
        [0.0, 0.0]
    );
    assert_eq!(
        crate::systems::scroll::area(state.scroll_view(), body).unwrap().limit(),
        [0.0, 200.0]
    );
}

#[test]
fn trailing_padding_extends_scroll_extent_only_when_overflowing() {
    let fitting_doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; }
#viewport {
  box-sizing: border-box;
  width: 120px;
  height: 100px;
  padding: 10px 20px 30px 10px;
  overflow: auto;
}
#child { width: 90px; height: 60px; }
</style></head><body><div id="viewport"><div id="child"></div></div></body></html>"#;
    let (world, entity) = input_canvas(fitting_doc, 200, 200);
    assert_eq!(viewport_scroll_area(&world, entity).limit(), [0.0, 0.0]);

    let overflowing_doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; }
#viewport {
  box-sizing: border-box;
  width: 120px;
  height: 100px;
  padding: 10px 20px 30px 10px;
  overflow: auto;
}
#child { width: 150px; height: 120px; }
</style></head><body><div id="viewport"><div id="child"></div></div></body></html>"#;
    let (world, entity) = input_canvas(overflowing_doc, 200, 200);
    assert_eq!(viewport_scroll_area(&world, entity).limit(), [60.0, 60.0]);
}

#[test]
fn overflow_anchor_none_disables_anchoring_and_anchor_adjustment_emits_scroll_event() {
    use crate::action_events::UiActionQueueExt;

    let auto_doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; }
#viewport { width: 100px; height: 60px; overflow: auto; }
#grower { height: 20px; }
#anchor { height: 200px; }
</style></head><body>
<div id="viewport"><div id="grower"></div><div id="anchor"></div></div>
</body></html>"#;
    let (mut world, entity) = input_canvas(auto_doc, 200, 200);
    let viewport = node_index(&world, entity, "#viewport");
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let el = state.element_handle("viewport").unwrap();
        crate::presentation::try_presentation_set_scroll_offset(
            state,
            None,
            entity,
            el,
            [0.0, 40.0],
        )
        .unwrap();
    }
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    restyle(&mut world, entity, "grower", "height", &crate::test_support::px_value(50.0));
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 70.0]);
    let scroll_updates: Vec<(u32, UiEventPhase)> = world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.event == UiEventId::Scroll)
        .map(|record| (record.node, record.event.phase))
        .collect();
    assert!(
        scroll_updates.contains(&(viewport, UiEventPhase::Update)),
        "scroll anchoring adjustment must emit Scroll(Update), got {scroll_updates:?}"
    );

    let none_container_doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; }
#viewport { width: 100px; height: 60px; overflow: auto; overflow-anchor: none; }
#grower { height: 20px; }
#anchor { height: 200px; }
</style></head><body>
<div id="viewport"><div id="grower"></div><div id="anchor"></div></div>
</body></html>"#;
    let (mut world, entity) = input_canvas(none_container_doc, 200, 200);
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let el = state.element_handle("viewport").unwrap();
        crate::presentation::try_presentation_set_scroll_offset(
            state,
            None,
            entity,
            el,
            [0.0, 40.0],
        )
        .unwrap();
    }
    restyle(&mut world, entity, "grower", "height", &crate::test_support::px_value(50.0));
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 40.0]);

    let none_child_doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; }
#viewport { width: 100px; height: 60px; overflow: auto; }
#grower { height: 20px; overflow-anchor: none; }
#anchor { height: 200px; overflow-anchor: none; }
</style></head><body>
<div id="viewport"><div id="grower"></div><div id="anchor"></div></div>
</body></html>"#;
    let (mut world, entity) = input_canvas(none_child_doc, 200, 200);
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let el = state.element_handle("viewport").unwrap();
        crate::presentation::try_presentation_set_scroll_offset(
            state,
            None,
            entity,
            el,
            [0.0, 40.0],
        )
        .unwrap();
    }
    restyle(&mut world, entity, "grower", "height", &crate::test_support::px_value(50.0));
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 40.0]);
}

#[test]
fn smooth_programmatic_scroll_animates_across_motion_frames_and_settles() {
    use crate::action_events::UiActionQueueExt;

    let (mut world, entity) = scroll_canvas(
        "scroll-behavior: smooth;",
        "<div id='tall' style='width: 100px; height: 400px;'></div>",
    );
    world.insert_resource(acacia_app::Time::new());
    let demand = acacia_app::FrameDemand::new(
        acacia_app::FrameUpdateMode::OnDemand,
        acacia_app::FrameRenderMode::OnDemand,
    );
    world.insert_resource(demand.clone());
    let viewport = node_index(&world, entity, "#viewport");

    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    ui_frame_context_system(&mut world);
    {
        let resources = world.resources();
        let mut queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
        let mut stream = queue.as_deref_mut().map(crate::action_events::UiActionSink::new);
        let mut store = resources.borrow_mut::<UiDocumentStore>().unwrap();
        let state = store.get_mut(entity).unwrap();
        let el = state.element_handle("viewport").unwrap();
        let started = crate::presentation::try_presentation_set_scroll_offset(
            state,
            stream.as_mut(),
            entity,
            el,
            [0.0, 100.0],
        );
        assert_eq!(started, Ok(true));
    }
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 0.0]);
    let _ = demand.take_work();
    ui_motion_frame_system(&mut world);
    assert!(demand.has_update_work(), "smooth scroll must request follow-up frames");

    world
        .resource_mut::<acacia_app::Time>()
        .advance_seconds_before_schedule(0.125);
    let _ = demand.take_work();
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    ui_frame_context_system(&mut world);
    ui_motion_frame_system(&mut world);
    let mid = offset_of(&world, entity, "#viewport")[1];
    assert!(
        mid > 10.0 && mid < 95.0,
        "midpoint smooth scroll should interpolate toward target, got {mid}"
    );
    assert!(demand.has_update_work());

    world
        .resource_mut::<acacia_app::Time>()
        .advance_seconds_before_schedule(0.2);
    let _ = demand.take_work();
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    ui_frame_context_system(&mut world);
    ui_motion_frame_system(&mut world);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 100.0]);
    let phases: Vec<UiEventPhase> = world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|r| r.node == viewport && r.event.event == UiEventId::Scroll)
        .map(|r| r.event.phase)
        .collect();
    assert_eq!(phases, vec![UiEventPhase::Update, UiEventPhase::End]);
}

#[test]
fn scroll_snap_align_captures_mandatory_and_proximity_targets() {
    let mandatory_doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; }
#viewport { width: 100px; height: 100px; overflow-y: scroll; scroll-snap-type: y mandatory; }
#a { width: 80px; height: 80px; }
#b { width: 80px; height: 120px; scroll-snap-align: center; }
#c { width: 80px; height: 80px; scroll-snap-align: end; }
#d { width: 80px; height: 150px; scroll-snap-align: start; }
</style></head><body><div id="viewport">
<div id="a"></div><div id="b"></div><div id="c"></div><div id="d"></div>
</div></body></html>"#;
    let (mut world, entity) = input_canvas(mandatory_doc, 200, 200);
    let set_y = |world: &mut World, y: f32| -> f32 {
        {
            let store = world.resource_mut::<UiDocumentStore>();
            let state = store.get_mut(entity).unwrap();
            let el = state.element_handle("viewport").unwrap();
            let _ = crate::presentation::try_presentation_set_scroll_offset(
                state,
                None,
                entity,
                el,
                [0.0, y],
            );
        }
        offset_of(world, entity, "#viewport")[1]
    };
    // #b spans y=80..200; center in 100px viewport sits at 80 + (120 - 100)/2 = 90.
    assert_eq!(set_y(&mut world, 60.0), 90.0);
    // #c spans y=200..280; end in 100px viewport sits at 280 - 100 = 180.
    assert_eq!(set_y(&mut world, 170.0), 180.0);
    // #d spans y=280..430; start sits at 280.
    assert_eq!(set_y(&mut world, 260.0), 280.0);

    let proximity_doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; }
#viewport { width: 100px; height: 100px; overflow-y: scroll; scroll-snap-type: y proximity; }
#s0 { width: 80px; height: 100px; scroll-snap-align: start; }
#s1 { width: 80px; height: 200px; scroll-snap-align: start; }
</style></head><body>
<div id="viewport"><div id="s0"></div><div id="s1"></div></div>
</body></html>"#;
    let (mut world, entity) = input_canvas(proximity_doc, 200, 200);
    let set_y = |world: &mut World, y: f32| -> f32 {
        {
            let store = world.resource_mut::<UiDocumentStore>();
            let state = store.get_mut(entity).unwrap();
            let el = state.element_handle("viewport").unwrap();
            let _ = crate::presentation::try_presentation_set_scroll_offset(
                state,
                None,
                entity,
                el,
                [0.0, y],
            );
        }
        offset_of(world, entity, "#viewport")[1]
    };
    // 100px viewport gives 25px proximity threshold: 50 stays un-snapped, 85 snaps to 100.
    assert_eq!(set_y(&mut world, 50.0), 50.0);
    assert_eq!(set_y(&mut world, 85.0), 100.0);
}
