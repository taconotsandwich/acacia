/// A radial fill switched from a script via authored CSS classes: each class
/// change moves the filled sector round with it, the frame after it lands.
#[test]
fn writing_the_start_angle_turns_the_filled_sector() {
    let html = quarter_fill_doc("0deg").replace(
        "</style>",
        concat!(
            "#outer.from-180 { mask-image: conic-gradient(from 180deg, black 25%, transparent 25%); }",
            "#outer.from-90 { mask-image: conic-gradient(from 90deg, black 25%, transparent 25%); }",
            "</style>",
        ),
    );
    let (mut world, entity) = layered_canvas(&html, &[]);
    assert_eq!(filled_quarters(&world.resource::<UIDrawList>()), ["top right"]);

    for (class, filled) in [("from-180", "bottom left"), ("from-90", "bottom right")] {
        set_quarter_fill_class(&mut world, entity, class);
        ui_frame_context_system(&mut world);
        ui_style_resolution_system(&mut world);
        ui_layout_system(&mut world);
        ui_text_shaping_system(&mut world);
        ui_paint_system(&mut world);
        assert_eq!(
            filled_quarters(&world.resource::<UIDrawList>()),
            [filled],
            "class {class}"
        );
    }
}

/// Toggle an authored gradient-mask class on `#outer` through the DOM API.
fn set_quarter_fill_class(world: &mut World, canvas: acacia_core::Entity, class_name: &str) {
    let doc = acacia_ui_mount::engine::document_from_world(world, canvas);
    let outer = doc
        .get_element_by_id("outer")
        .expect("the document authors `#outer`");
    assert_eq!(
        outer.class_list().add(class_name),
        Ok(true),
        "the class write is taken"
    );
}
