#[test]
fn native_checked_toggle_paints_a_checkmark() {
    let (mut world, _entity) = input_canvas(TOGGLE_DOC, 200, 200);
    // Baseline paint with the toggle unchecked.
    ui_paint_system(&mut world);
    let unchecked_rects = world.resource::<UIDrawList>().rect_instances.len();

    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    ui_paint_system(&mut world);
    let checked_rects = world.resource::<UIDrawList>().rect_instances.len();
    assert!(
        checked_rects > unchecked_rects,
        "a checked toggle should emit an extra checkmark rect ({unchecked_rects} -> {checked_rects})"
    );
}

#[test]
fn checked_descendant_style_invalidates_cached_paint_geometry() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#t { width: 40px; height: 20px; }
#inner { width: 20px; height: 20px; }
#t:checked + #inner { background-color: red; }
</style></head><body><input id="t" type="checkbox"><span id="inner"></span></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let inner = node_index(&world, entity, "#inner");
    ui_paint_system(&mut world);
    assert_eq!(node_rect_count(&world, entity, inner), 0);

    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    ui_paint_system(&mut world);

    assert!(
        node_rect_count(&world, entity, inner) > 0,
        "a descendant restyled by :checked must invalidate its cached paint geometry"
    );
}
