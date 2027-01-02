


#[test]
fn an_element_rect_is_logical_window_coordinates_whatever_the_display_scale() {
    // The same 32x32 logical canvas twice: once on a 1x window, once on a 2x
    // one. A rect that carried physical pixels would double with the scale.
    for (width, height, scale) in [(200u32, 200u32, 1.0f64), (400, 400, 2.0)] {
        let (world, entity) = input_canvas_scaled(GEOMETRY_DOC, width, height, scale);
        let rect = element_rect(&world, entity, "far").expect("`far` is laid out");
        assert_eq!(rect.window, PRIMARY_WINDOW_ID.value());
        assert_eq!(
            [rect.x, rect.y, rect.width.get(), rect.height.get()],
            [16.0, 16.0, 16.0, 16.0],
            "an element rect is logical, so a {scale}x display does not scale it"
        );
    }
}

#[test]
fn an_identity_this_mount_never_handed_out_is_refused_rather_than_placed() {
    let (world, entity) = input_canvas_scaled(GEOMETRY_DOC, 200, 200, 1.0);
    let state = canvas(&world, entity);
    assert_eq!(
        crate::presentation_element_rect(&world, &state, acacia_core::Entity::PLACEHOLDER),
        Err(acacia_ui_api::UICommandError::UnknownElement),
        "a box is answered for an element of this mount or not at all"
    );
}

#[test]
fn a_hidden_element_has_an_empty_box_and_leaves_the_focus_order() {
    let (mut world, entity) = input_canvas_scaled(
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
input { width: 20px; height: 20px; }
</style></head><body><input id="first" type="text"></input><input id="second" type="text"></input></body></html>"#,
        200,
        200,
        1.0,
    );
    assert!(element_rect(&world, entity, "first").is_ok());

    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        let first = state.element_handle(world, "first").expect("authored id");
        assert_eq!(crate::set_presentation_hidden(world, state, first, true), Ok(true));
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);

    let hidden = element_rect(&world, entity, "first").expect("a hidden element still answers");
    assert_eq!(
        [hidden.x, hidden.y, hidden.width.get(), hidden.height.get()],
        [0.0, 0.0, 0.0, 0.0],
        "an element the runtime gate hid draws nothing, so its box is empty"
    );

    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        let first = state.element_handle(world, "first").expect("authored id");
        let second = state.element_handle(world, "second").expect("authored id");
        assert_eq!(
            crate::try_presentation_focus(world, state, None, entity, first),
            Err(acacia_ui_api::UICommandError::PropertyNotWritable),
            "a hidden element cannot be focused"
        );
        assert_eq!(
            crate::move_presentation_focus(
                world,
                state,
                None,
                entity,
                acacia_ui_api::UIFocusDirection::Next
            ),
            Some(second),
            "sequential movement skips what nothing draws"
        );
    });
}

#[test]
fn a_hit_test_names_the_element_and_measures_from_its_own_box() {
    let (world, entity) = input_canvas_scaled(GEOMETRY_DOC, 400, 400, 2.0);
    let far = node_index(&world, entity, "#far");
    let store = world.resource::<UIDocumentStore>();
    let hit_test = |point| {
        crate::presentation_hit_test_window(&world, &store, PRIMARY_WINDOW_ID, point)
            .expect("the window holds a canvas")
    };

    let hit = hit_test([20.0, 20.0]);
    assert_eq!(hit.window, PRIMARY_WINDOW_ID.value());
    assert_eq!(hit.element, acacia_events::entity_to_u64(far));
    assert_eq!([hit.window_x, hit.window_y], [20.0, 20.0]);
    assert_eq!(
        [hit.local_x, hit.local_y],
        [4.0, 4.0],
        "local coordinates are measured from the hit element's own box"
    );

    // Past the edge of a 200x200 logical canvas, so not even the body is under
    // it: a point inside the document would hit whatever fills it.
    let miss = hit_test([220.0, 220.0]);
    assert_eq!(miss.element, 0);
    assert_eq!([miss.window_x, miss.window_y], [220.0, 220.0]);
    assert_eq!(
        [miss.local_x, miss.local_y],
        [0.0, 0.0],
        "nothing hit means no box to measure from"
    );

    let nowhere = hit_test([f32::NAN, 0.0]);
    assert_eq!(
        nowhere.element,
        0,
        "a point that is not a number hits nothing rather than being tested"
    );
    assert_eq!(
        crate::presentation_hit_test_window(&world, &store, acacia_core::engine::window_id_from_raw(9), [20.0, 20.0]),
        None,
        "a window holding no canvas is not asked"
    );
}

/// A scrolled page holding a transformed box, a sticky one, one taken out of
/// the flow, a box without a principal box of its own and an open popup.
const PLACED_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#page { width: 200px; height: 100px; overflow: auto; position: relative; }
#turned { width: 40px; height: 20px; transform: translate(12px, 6px) scale(2); }
#stuck { position: sticky; top: 4px; width: 40px; height: 10px; }
#out { position: absolute; left: 90px; top: 30px; width: 10px; height: 10px; }
#through { display: contents; }
#gone { display: none; }
#menu { width: 50px; height: 30px; }
#tall { height: 400px; }
</style></head><body><div id="page"><div id="turned"><span id="inner">in</span></div>
<div id="stuck"></div><div id="out"></div><div id="through"><b id="child">text</b></div>
<div id="gone"><i>nothing</i></div><div id="tall"></div></div>
<div id="menu" popover><span>Item</span></div></body></html>"#;

fn placed_canvas() -> (World, acacia_core::Entity) {
    let (mut world, entity) = input_canvas_scaled(PLACED_DOC, 800, 600, 2.0);
    let menu = node_index(&world, entity, "#menu");
    crate::dom::ops::show_popover(&mut world, entity, menu, None).expect("the popover opens");
    scroll_page(&mut world, entity, 25.0);
    settled(&mut world);
    (world, entity)
}

fn scroll_page(world: &mut World, entity: acacia_core::Entity, down: f32) {
    let page = node_index(world, entity, "#page");
    crate::test_support::systems::with_canvas_mut(world, entity, |world, state| {
        crate::presentation::try_presentation_set_scroll_offset(world, state, None, entity, page, [0.0, down])
            .expect("the page scrolls");
    });
}

fn settled(world: &mut World) {
    crate::systems::popup::ui_popup_state_system(world);
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
    crate::systems::popup::ui_popup_placement_system(world);
    crate::systems::semantics::ui_semantics_system(world);
}

#[test]
fn every_placement_is_what_the_element_answers_for_itself() {
    let (world, entity) = placed_canvas();
    let state = canvas(&world, entity);
    let placements = crate::presentation::presentation_placements(&world, &state);
    let nodes = crate::ecs_dom::collect_pre_order(&world, state.root());
    assert_eq!(placements.len(), nodes.len(), "every live node is placed once");
    for node in nodes {
        assert_eq!(
            placements[&node].rect,
            crate::dom::ops::get_bounding_client_rect(&world, &state, node).ok(),
            "the box of {:?}",
            world.get_component::<crate::components::UIElement>(node),
        );
        assert_eq!(
            Ok(placements[&node].scroll_offset),
            crate::dom::ops::scroll_offset(&world, &state, node)
        );
    }
    let placement = |id| placements[&state.element_handle(&world, id).expect("authored id")];
    assert_eq!(placement("page").scroll_offset, [0.0, 25.0]);
    assert_rect(
        placement("turned").rect.map(|rect| [rect.x, rect.y, rect.width, rect.height]).expect("laid out"),
        [-8.0, -29.0, 80.0, 40.0],
    );
}

#[test]
fn the_placement_mark_changes_with_a_placement_and_stays_while_nothing_moves() {
    let (mut world, entity) = placed_canvas();
    let mark = |world: &World| crate::presentation::presentation_placement_mark(world, &canvas(world, entity));
    let still = mark(&world);
    settled(&mut world);
    assert_eq!(mark(&world), still, "a frame that moves nothing keeps the mark");

    let turned = node_index(&world, entity, "#turned");
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        crate::dom::style::set_inline_style_property(world, state, turned, "transform", "translate(40px, 0)")
            .expect("the style is set");
    });
    settled(&mut world);
    let moved = mark(&world);
    assert_ne!(moved, still, "a transform moves the box it is on");

    scroll_page(&mut world, entity, 40.0);
    assert_ne!(mark(&world), moved, "a scroll counts before the next layout");
}
