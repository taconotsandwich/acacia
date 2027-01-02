#[test]
fn nested_scroll_offsets_accumulate_independently_on_both_axes() {
    let document = r#"<!DOCTYPE html><html><head><style>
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
        world
            .get_component_mut::<crate::components::UILayoutState>(outer)
            .unwrap()
            .set_scroll_offset([3.0, 5.0]);
        world
            .get_component_mut::<crate::components::UILayoutState>(inner)
            .unwrap()
            .set_scroll_offset([7.0, 11.0]);
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(entity).expect("canvas");
        super::controls::absolute_layout_rect(&world, state, target).expect("target layout")
    };

    assert_eq!([rect.x(), rect.y()], [43.0, 61.0]);
}

#[test]
fn relayout_refreshes_the_scroll_extent() {
    let (mut world, entity) = scroll_canvas(
        "#target { width: 100px; height: 80px; } #target.tall { height: 180px; }",
        "<div id='target'></div>",
    );
    assert_eq!(viewport_scroll_area(&world, entity).limit(), [0.0, 30.0]);
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        let target = state.element_handle(world, "target").unwrap();
        crate::presentation::set_presentation_class(world, state, target, "tall", true).unwrap();
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    assert_eq!(viewport_scroll_area(&world, entity).limit(), [0.0, 130.0]);
}

#[test]
fn changing_descendant_clipping_refreshes_the_scroll_extent() {
    let document = r#"<!DOCTYPE html><html><head><style>
html, body { margin:0; padding:0; width:100%; height:100%; }
#viewport { width:100px; height:50px; overflow:scroll; }
#clip { width:100px; height:20px; overflow:clip; }
#clip.open { overflow:visible; }
#leaf { width:100px; height:200px; }
</style></head><body><div id="viewport"><div id="clip"><div id="leaf"></div></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(document, 200, 200);
    assert_eq!(viewport_scroll_area(&world, entity).limit(), [0.0, 0.0]);
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        let clip = state.element_handle(world, "clip").unwrap();
        crate::presentation::set_presentation_class(world, state, clip, "open", true).unwrap();
    });
    ui_style_resolution_system(&mut world);
    assert_eq!(
        viewport_scroll_area(&world, entity).limit(),
        [0.0, 150.0],
        "clipping changes are visible even before the following layout pass"
    );
}

#[test]
fn tall_document_scrolls_root_viewport_without_height_100_or_overflow_auto() {
    let document = r#"<!DOCTYPE html><html><head><style>
body { margin: 0; }
#tall { width: 100px; height: 420px; }
</style></head><body><div id="tall"></div></body></html>"#;
    let (world, entity) = input_canvas(document, 200, 100);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).expect("canvas");
    let root = state.root();
    let views = UIWorldViews::new(&world);
    assert_eq!(views.tree(state).tag(root), "html");
    let area = crate::systems::scroll::area(state.scroll_view(&views), root).expect("root scroll area");
    assert_eq!(area.viewport, [200.0, 100.0]);
    assert_eq!(area.limit(), [0.0, 320.0]);
    assert_eq!(state.style(&world, root).overflow_y, acacia_ui_style::Overflow::Auto);
}

#[test]
fn viewport_overflow_propagates_from_body_when_html_is_visible() {
    let propagated_hidden = r#"<!DOCTYPE html><html><head><style>
body { margin: 0; overflow: hidden; }
#tall { width: 100px; height: 420px; }
</style></head><body><div id="tall"></div></body></html>"#;
    let (world, entity) = input_canvas(propagated_hidden, 200, 100);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).expect("canvas");
    let root = state.root();
    let body = node_index(&world, entity, "body");
    let views = UIWorldViews::new(&world);
    assert_eq!(state.style(&world, root).overflow_y, acacia_ui_style::Overflow::Hidden);
    assert_eq!(state.style(&world, body).overflow_y, acacia_ui_style::Overflow::Visible);
    assert_eq!(
        crate::systems::scroll::area(state.scroll_view(&views), root).unwrap().limit(),
        [0.0, 0.0]
    );
    assert_eq!(
        crate::systems::scroll::area(state.scroll_view(&views), body).unwrap().limit(),
        [0.0, 0.0]
    );

    let html_blocks_propagation = r#"<!DOCTYPE html><html><head><style>
html { overflow: hidden; }
body { margin: 0; height: 80px; overflow: auto; }
#tall { width: 100px; height: 280px; }
</style></head><body><div id="tall"></div></body></html>"#;
    let (world, entity) = input_canvas(html_blocks_propagation, 200, 100);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).expect("canvas");
    let root = state.root();
    let body = node_index(&world, entity, "body");
    let views = UIWorldViews::new(&world);
    assert_eq!(state.style(&world, root).overflow_y, acacia_ui_style::Overflow::Hidden);
    assert_eq!(state.style(&world, body).overflow_y, acacia_ui_style::Overflow::Auto);
    assert_eq!(
        crate::systems::scroll::area(state.scroll_view(&views), root).unwrap().limit(),
        [0.0, 0.0]
    );
    assert_eq!(
        crate::systems::scroll::area(state.scroll_view(&views), body).unwrap().limit(),
        [0.0, 200.0]
    );
}

#[test]
fn trailing_padding_extends_scroll_extent_only_when_overflowing() {
    let fitting_doc = r#"<!DOCTYPE html><html><head><style>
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

    let overflowing_doc = r#"<!DOCTYPE html><html><head><style>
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
    use crate::action_events::UIActionQueueExt;

    let auto_doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
#viewport { width: 100px; height: 60px; overflow: auto; }
#grower { height: 20px; }
#grower.tall { height: 50px; }
#anchor { height: 200px; }
</style></head><body>
<div id="viewport"><div id="grower"></div><div id="anchor"></div></div>
</body></html>"#;
    let (mut world, entity) = input_canvas(auto_doc, 200, 200);
    let viewport = node_index(&world, entity, "#viewport");
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        let el = state.element_handle(world, "viewport").unwrap();
        crate::presentation::try_presentation_set_scroll_offset(
            world,
            state,
            None,
            entity,
            el,
            [0.0, 40.0],
        )
        .unwrap();
    });
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    restyle_class(&mut world, entity, "grower", "tall", true);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 70.0]);
    let scroll_updates: Vec<(Entity, UIEventPhase)> = world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.event == UIEventId::Scroll)
        .map(|record| (record.node, record.event.phase))
        .collect();
    assert!(
        scroll_updates.contains(&(viewport, UIEventPhase::Update)),
        "scroll anchoring adjustment must emit Scroll(Update), got {scroll_updates:?}"
    );

    let none_container_doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
#viewport { width: 100px; height: 60px; overflow: auto; overflow-anchor: none; }
#grower { height: 20px; }
#grower.tall { height: 50px; }
#anchor { height: 200px; }
</style></head><body>
<div id="viewport"><div id="grower"></div><div id="anchor"></div></div>
</body></html>"#;
    let (mut world, entity) = input_canvas(none_container_doc, 200, 200);
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        let el = state.element_handle(world, "viewport").unwrap();
        crate::presentation::try_presentation_set_scroll_offset(
            world,
            state,
            None,
            entity,
            el,
            [0.0, 40.0],
        )
        .unwrap();
    });
    restyle_class(&mut world, entity, "grower", "tall", true);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 40.0]);

    let none_child_doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
#viewport { width: 100px; height: 60px; overflow: auto; }
#grower { height: 20px; overflow-anchor: none; }
#grower.tall { height: 50px; }
#anchor { height: 200px; overflow-anchor: none; }
</style></head><body>
<div id="viewport"><div id="grower"></div><div id="anchor"></div></div>
</body></html>"#;
    let (mut world, entity) = input_canvas(none_child_doc, 200, 200);
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        let el = state.element_handle(world, "viewport").unwrap();
        crate::presentation::try_presentation_set_scroll_offset(
            world,
            state,
            None,
            entity,
            el,
            [0.0, 40.0],
        )
        .unwrap();
    });
    restyle_class(&mut world, entity, "grower", "tall", true);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 40.0]);
}

#[test]
fn smooth_programmatic_scroll_animates_across_motion_frames_and_settles() {
    use crate::action_events::UIActionQueueExt;

    let (mut world, entity) = scroll_canvas(
        "scroll-behavior: smooth;",
        "<div id='tall' style='width: 100px; height: 400px;'></div>",
    );
    crate::systems::tests::wheel::install_test_scroll_motion_host(&mut world);
    world.insert_resource(acacia_app::engine::TimeState::new().into_time());
    let demand = acacia_app::FrameDemand::new(
        acacia_app::FrameUpdateMode::OnDemand,
        acacia_app::FrameRenderMode::OnDemand,
    );
    world.insert_resource(demand.clone());
    let viewport = node_index(&world, entity, "#viewport");

    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    ui_frame_context_system(&mut world);
    world
        .resource_scope::<acacia_events::EngineEventQueue, _>(|world, mut queue| {
            crate::test_support::systems::with_canvas_mut(world, entity, |world, state| {
                let mut stream = crate::action_events::UIActionSink::new(&mut queue);
                let el = state.element_handle(world, "viewport").unwrap();
                let started = crate::presentation::try_presentation_set_scroll_offset(
                    world,
                    state,
                    Some(&mut stream),
                    entity,
                    el,
                    [0.0, 100.0],
                );
                assert_eq!(started, Ok(true));
            });
        })
        .expect("EngineEventQueue resource must be installed");
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 0.0]);
    let _ = demand.take_work();
    ui_motion_frame_system(&mut world);
    assert!(demand.has_update_work(), "smooth scroll must request follow-up frames");

    acacia_app::engine::TimeState::of_mut(&mut world
        .resource_mut::<acacia_app::Time>())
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

    acacia_app::engine::TimeState::of_mut(&mut world
        .resource_mut::<acacia_app::Time>())
        .advance_seconds_before_schedule(0.2);
    let _ = demand.take_work();
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    ui_frame_context_system(&mut world);
    ui_motion_frame_system(&mut world);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 100.0]);
    let phases: Vec<UIEventPhase> = world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|r| r.node == viewport && r.event.event == UIEventId::Scroll)
        .map(|r| r.event.phase)
        .collect();
    assert_eq!(phases, vec![UIEventPhase::Update, UIEventPhase::End]);
}

#[test]
fn scroll_snap_align_captures_mandatory_and_proximity_targets() {
    let mandatory_doc = r#"<!DOCTYPE html><html><head><style>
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
        crate::test_support::systems::with_canvas_mut(world, entity, |world, state| {
            let el = state.element_handle(world, "viewport").unwrap();
            let _ = crate::presentation::try_presentation_set_scroll_offset(
                world,
                state,
                None,
                entity,
                el,
                [0.0, y],
            );
        });
        offset_of(world, entity, "#viewport")[1]
    };
    // #b spans y=80..200; center in 100px viewport sits at 80 + (120 - 100)/2 = 90.
    assert_eq!(set_y(&mut world, 60.0), 90.0);
    // #c spans y=200..280; end in 100px viewport sits at 280 - 100 = 180.
    assert_eq!(set_y(&mut world, 170.0), 180.0);
    // #d spans y=280..430; start sits at 280.
    assert_eq!(set_y(&mut world, 260.0), 280.0);

    let proximity_doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
#viewport { width: 100px; height: 100px; overflow-y: scroll; scroll-snap-type: y proximity; }
#s0 { width: 80px; height: 100px; scroll-snap-align: start; }
#s1 { width: 80px; height: 200px; scroll-snap-align: start; }
</style></head><body>
<div id="viewport"><div id="s0"></div><div id="s1"></div></div>
</body></html>"#;
    let (mut world, entity) = input_canvas(proximity_doc, 200, 200);
    let set_y = |world: &mut World, y: f32| -> f32 {
        crate::test_support::systems::with_canvas_mut(world, entity, |world, state| {
            let el = state.element_handle(world, "viewport").unwrap();
            let _ = crate::presentation::try_presentation_set_scroll_offset(
                world,
                state,
                None,
                entity,
                el,
                [0.0, y],
            );
        });
        offset_of(world, entity, "#viewport")[1]
    };
    // 100px viewport gives 25px proximity threshold: 50 stays un-snapped, 85 snaps to 100.
    assert_eq!(set_y(&mut world, 50.0), 50.0);
    assert_eq!(set_y(&mut world, 85.0), 100.0);
}

#[test]
fn scroll_padding_and_scroll_margin_shift_snap_targets_and_into_view() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
#viewport {
    width: 100px; height: 100px; overflow-y: scroll;
    scroll-snap-type: y mandatory;
    scroll-padding-top: 20%;
    scroll-padding-bottom: 10px;
}
#s0 { width: 80px; height: 100px; scroll-snap-align: start; }
#s1 { width: 80px; height: 100px; scroll-snap-align: start; scroll-margin-top: 15px; }
#s2 { width: 80px; height: 100px; scroll-snap-align: end; scroll-margin-bottom: -10px; }
#s3 { width: 80px; height: 200px; }
</style></head><body><div id="viewport">
<div id="s0"></div><div id="s1"></div><div id="s2"></div><div id="s3"></div>
</div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let set_y = |world: &mut World, y: f32| -> f32 {
        crate::test_support::systems::with_canvas_mut(world, entity, |world, state| {
            let el = state.element_handle(world, "viewport").unwrap();
            let _ = crate::presentation::try_presentation_set_scroll_offset(
                world,
                state,
                None,
                entity,
                el,
                [0.0, y],
            );
        });
        offset_of(world, entity, "#viewport")[1]
    };
    // #s1 border-top = 100, scroll-margin-top = 15 -> snap_area.y = 85.
    // snapport.y = 20% of 100 = 20 -> start target = 85 - 20 = 65.
    assert_eq!(set_y(&mut world, 60.0), 65.0);
    // #s2 border-bottom = 300, scroll-margin-bottom = -10 -> snap_area bottom = 290.
    // snapport bottom = 100 - 10 = 90 -> end target = 290 - 90 = 200.
    assert_eq!(set_y(&mut world, 195.0), 200.0);

    // scroll_into_view honours scroll-padding and scroll-margin without snap interference.
    let iv_doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
#viewport {
    width: 100px; height: 100px; overflow-y: scroll;
    scroll-padding-top: 20px; scroll-padding-bottom: 10px;
}
#pad { width: 80px; height: 120px; }
#target { width: 80px; height: 40px; scroll-margin-top: 10px; scroll-margin-bottom: 5px; }
#tail { width: 80px; height: 200px; }
</style></head><body><div id="viewport">
<div id="pad"></div><div id="target"></div><div id="tail"></div>
</div></body></html>"#;
    let (mut world, entity) = input_canvas(iv_doc, 200, 200);
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        let target = state.element_handle(world, "target").unwrap();
        let _ = crate::presentation::try_presentation_scroll_into_view(
            world,
            state,
            None,
            entity,
            target,
            acacia_ui_api::UIScrollAlignment::Start,
            acacia_ui_api::UIScrollAlignment::Nearest,
        );
    });
    // #target y=120, scroll-margin-top=10 -> snap_area.y=110; scroll-padding-top=20 -> offset 90.
    assert_eq!(offset_of(&world, entity, "#viewport")[1], 90.0);
}

#[test]
fn scroll_snap_stop_always_blocks_directional_scroll_from_skipping_target() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
#viewport { width: 100px; height: 100px; overflow-y: scroll; scroll-snap-type: y mandatory; }
.card { width: 80px; height: 100px; scroll-snap-align: start; }
#c1 { scroll-snap-stop: always; }
</style></head><body><div id="viewport">
<div id="c0" class="card"></div>
<div id="c1" class="card"></div>
<div id="c2" class="card"></div>
<div id="c3" class="card"></div>
</div></body></html>"#;
    let (world, entity) = input_canvas(doc, 200, 200);
    let viewport = node_index(&world, entity, "#viewport");
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let area = crate::systems::scroll::area(state.scroll_view(&views), viewport).unwrap();

    // Directional scroll from 0 wanting 250 must stop at #c1 (100) because #c1 has scroll-snap-stop: always.
    let forward = crate::systems::scroll::snap::snap_offset(
        state.scroll_view(&views),
        viewport,
        &area,
        [0.0, 250.0],
        crate::systems::scroll::snap::SnapIntent::Directional { origin: [0.0, 0.0] },
    );
    assert_eq!(forward[1], 100.0);

    // Reverse directional scroll from 300 wanting 0 must also stop at #c1 (100).
    let reverse = crate::systems::scroll::snap::snap_offset(
        state.scroll_view(&views),
        viewport,
        &area,
        [0.0, 0.0],
        crate::systems::scroll::snap::SnapIntent::Directional { origin: [0.0, 300.0] },
    );
    assert_eq!(reverse[1], 100.0);

    // ReSnap (programmatic jump) is not blocked by #c1 and lands on nearest target #c2 (200) or #c3 (300).
    let resnap = crate::systems::scroll::snap::snap_offset(
        state.scroll_view(&views),
        viewport,
        &area,
        [0.0, 280.0],
        crate::systems::scroll::snap::SnapIntent::ReSnap,
    );
    assert_eq!(resnap[1], 300.0);
}

#[test]
fn a_page_key_stops_at_a_snap_stop_always_position_but_end_passes_it() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
#viewport { width: 100px; height: 100px; overflow-y: scroll; scroll-snap-type: y mandatory; }
.card { width: 80px; height: 30px; scroll-snap-align: start; }
#c1 { scroll-snap-stop: always; }
</style></head><body><div id="viewport">
<div class="card"></div><div id="c1" class="card"></div><div class="card"></div><div class="card"></div>
<div class="card"></div><div class="card"></div><div class="card"></div><div class="card"></div>
</div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let viewport = node_index(&world, entity, "#viewport");
    let step = |world: &mut World, op: acacia_ui_controls::StepOp| {
        crate::test_support::systems::with_canvas_mut(world, entity, |world, state| {
            let _ = crate::systems::scroll::step(world, state, viewport, op);
        });
    };
    // A page is the viewport less one line: 80px. Without the stop it would
    // land on 90, the nearest position; it may not pass #c1 at 30.
    step(&mut world, acacia_ui_controls::StepOp::PageDecrement);
    assert_eq!(offset_of(&world, entity, "#viewport")[1], 30.0);
    // End scrolls to a position, not in a direction, so #c1 does not hold it.
    step(&mut world, acacia_ui_controls::StepOp::Home);
    step(&mut world, acacia_ui_controls::StepOp::End);
    assert_eq!(offset_of(&world, entity, "#viewport")[1], 140.0);
}
