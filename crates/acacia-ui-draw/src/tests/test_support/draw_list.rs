use super::*;
use acacia_ui_api::UIDrawKind;
use acacia_ui_mount::test_support::systems::draw_list::{DOC, LIME, RED, WHITE, item, replace};
use acacia_ui_mount::{UIDrawItem, presentation_draw_list};

/// Shapes paint in the order the script handed them over, from the element's
/// own top left, and text is set in the atlas and painted over them.
pub fn a_draw_list_paints_its_shapes_in_order_and_its_text_over_them() {
    let (mut world, entity) = input_canvas(DOC, 200, 200);
    let items = vec![
        UIDrawItem {
            stroke_width: 2.0,
            ..item(UIDrawKind::Rect, [5.0, 5.0, 20.0, 20.0], LIME, "")
        },
        item(UIDrawKind::Path, [40.0, 0.0, 0.0, 0.0], RED, "M 0 0 H 10 V 10 Z"),
        item(UIDrawKind::Text, [0.0, 60.0, 0.0, 0.0], WHITE, "Hi"),
    ];
    assert_eq!(replace(&mut world, entity, "draw", items), Ok(true));
    ui_paint_system(&mut world);
    let list = world.resource::<UIDrawList>();
    let rgba = |c: acacia_core::Color| [c.r(), c.g(), c.b(), c.a()];
    let colors: Vec<[f32; 4]> = list.path_vertices.iter().map(|v| v.color).collect();
    let first_red = colors.iter().position(|c| *c == rgba(RED)).unwrap();
    let rect = &colors[..first_red];
    assert!(rect.contains(&rgba(LIME)), "the rectangle fills first");
    assert!(colors[first_red..].iter().all(|c| *c == rgba(RED)));
    assert!(
        list.path_vertices[..first_red].iter().any(|v| v.center == [15.0, 25.0]),
        "the rectangle starts at its bounds inside the element"
    );
    assert!(
        list.path_vertices
            .iter()
            .any(|v| v.center == [60.0, 30.0] && v.color == rgba(RED)),
        "the path is offset by its origin"
    );
    assert!(!list.text_instances.is_empty(), "the text item paints glyphs");
    for glyph in &list.text_instances {
        assert_eq!(glyph.color, rgba(WHITE));
        assert!(glyph.position[0] >= 10.0 && glyph.position[1] >= 80.0);
        assert!(glyph.uv_max[0] > glyph.uv_min[0] && glyph.uv_max[1] > glyph.uv_min[1]);
    }
}

/// A draw list holds no font of its own, so its text is set again when the
/// element's font changes.
pub fn draw_list_text_follows_the_element_font() {
    let (mut world, entity) = input_canvas(DOC, 200, 200);
    let items = vec![item(UIDrawKind::Text, [0.0; 4], WHITE, "Hi")];
    assert_eq!(replace(&mut world, entity, "draw", items), Ok(true));
    ui_paint_system(&mut world);
    let weight = |world: &acacia_ecs::World| {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(entity).unwrap();
        let node = state.query_selector(world, "#draw").unwrap();
        let views = UIWorldViews::new(world);
        let list = views
            .tree(state)
            .layout_component(node)
            .unwrap()
            .draw_list
            .as_deref()
            .unwrap();
        list.shapes.as_ref().unwrap().font.1
    };
    assert_eq!(weight(&world), 400);
    with_canvas_mut(&mut world, entity, |world, state| {
        let element = state.element_handle(world, "draw").unwrap();
        assert_eq!(
            acacia_ui_mount::set_presentation_class(world, state, element, "bold", true),
            Ok(true)
        );
    });
    ui_style_resolution_system(&mut world);
    ui_paint_system(&mut world);
    assert_eq!(weight(&world), 700);
    assert!(!world.resource::<UIDrawList>().text_instances.is_empty());
}

/// An empty list draws nothing, and handing over the list the element already
/// holds changes nothing.
pub fn an_empty_list_clears_what_the_element_drew() {
    let (mut world, entity) = input_canvas(DOC, 200, 200);
    let items = vec![item(UIDrawKind::Rect, [0.0, 0.0, 10.0, 10.0], LIME, "")];
    assert_eq!(replace(&mut world, entity, "draw", items.clone()), Ok(true));
    assert_eq!(replace(&mut world, entity, "draw", items), Ok(false));
    ui_paint_system(&mut world);
    assert!(!world.resource::<UIDrawList>().path_vertices.is_empty());
    assert_eq!(replace(&mut world, entity, "draw", Vec::new()), Ok(true));
    ui_paint_system(&mut world);
    assert!(world.resource::<UIDrawList>().path_vertices.is_empty());
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let element = state.element_handle(&world, "draw").unwrap();
    assert_eq!(presentation_draw_list(&world, state, element), Ok(Vec::new()));
}

/// Text items with a positive bounds width wrap across lines at that width.
pub fn draw_list_text_wraps_within_positive_bounds_width() {
    let (mut world, entity) = input_canvas(DOC, 200, 200);
    let items = vec![item(UIDrawKind::Text, [0.0, 0.0, 24.0, 0.0], WHITE, "alpha beta gamma")];
    assert_eq!(replace(&mut world, entity, "draw", items), Ok(true));
    ui_paint_system(&mut world);

    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let node = state.query_selector(&world, "#draw").unwrap();
    let views = UIWorldViews::new(&world);
    let list = views
        .tree(state)
        .layout_component(node)
        .unwrap()
        .draw_list
        .as_deref()
        .unwrap();
    let shaped = list.shapes.as_ref().unwrap().text[0].as_ref().unwrap();
    assert!(
        shaped.lines.len() > 1,
        "a positive bounds width should wrap draw-list text across multiple lines, got {} line(s)",
        shaped.lines.len()
    );
}

/// A `<canvas>` draw-list text item snaps `line-height: normal` to the window's
/// device pixels and re-shapes when the window scale changes.
pub fn draw_list_text_snaps_normal_line_height_to_device_pixels() {
    let (mut world, entity) = input_canvas(DOC, 200, 200);
    let mut text = item(UIDrawKind::Text, [0.0, 0.0, 0.0, 0.0], WHITE, "A\nB");
    text.font_size = 16.0;
    assert_eq!(replace(&mut world, entity, "draw", vec![text]), Ok(true));

    let line_height_at = |world: &mut acacia_ecs::World, scale: f64| {
        {
            let mut window = world.resource_mut::<acacia_window::WindowState>();
            window.scale_factor = scale;
        }
        ui_frame_context_system(world);
        ui_layout_system(world);
        ui_paint_system(world);
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(entity).unwrap();
        let node = state.query_selector(world, "#draw").unwrap();
        let views = UIWorldViews::new(world);
        let list = views
            .tree(state)
            .layout_component(node)
            .unwrap()
            .draw_list
            .as_deref()
            .unwrap();
        let shapes = list.shapes.as_ref().unwrap();
        assert_eq!(shapes.device_ratio, scale as f32);
        shapes.text[0].as_ref().unwrap().lines[0].line_height
    };

    let at_1x = line_height_at(&mut world, 1.0);
    let at_2x = line_height_at(&mut world, 2.0);
    assert_eq!(at_1x, at_1x.round(), "1x line height snaps to whole pixels: {at_1x}");
    assert_eq!(
        at_2x * 2.0,
        (at_2x * 2.0).round(),
        "2x line height snaps to half-pixel device grid: {at_2x}"
    );
}
